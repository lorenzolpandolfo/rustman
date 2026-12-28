use gpui::Context;

use crate::models::variable::Variable;
use crate::services::scripting;
use crate::services::storage::StorageService;

pub struct VariablesState {
    globals: Vec<Variable>,
    error: Option<String>,
    persist_in_flight: bool,
    persist_dirty: bool,
}

impl Default for VariablesState {
    fn default() -> Self {
        Self::new()
    }
}

impl VariablesState {
    pub fn new() -> Self {
        Self {
            globals: Vec::new(),
            error: None,
            persist_in_flight: false,
            persist_dirty: false,
        }
    }

    pub fn globals(&self) -> &[Variable] {
        &self.globals
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.load_globals() })
                .await;
            this.update(cx, |state, cx| {
                match result {
                    Ok(vars) => {
                        state.globals = vars;
                        state.error = None;
                    }
                    Err(err) => {
                        state.error = Some(err.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        if self.persist_in_flight {
            self.persist_dirty = true;
            return;
        }
        self.persist_in_flight = true;
        self.persist_dirty = false;
        let storage = cx.global::<StorageService>().clone();
        let snapshot = self.globals.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.save_globals(&snapshot) })
                .await;
            this.update(cx, |state, cx| {
                state.persist_in_flight = false;
                match result {
                    Ok(()) => state.error = None,
                    Err(err) => state.error = Some(err.to_string()),
                }
                if state.persist_dirty {
                    state.persist(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn add_global(&mut self, cx: &mut Context<Self>) -> String {
        let var = Variable::new("", "");
        let id = var.id.clone();
        self.globals.push(var);
        self.persist(cx);
        cx.notify();
        id
    }

    pub fn update_global_key(&mut self, id: &str, key: String, cx: &mut Context<Self>) {
        if let Some(var) = self.globals.iter_mut().find(|v| v.id == id)
            && var.key != key
        {
            var.key = key;
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn update_global_value(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(var) = self.globals.iter_mut().find(|v| v.id == id)
            && var.value != value
        {
            var.value = value;
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn toggle_global(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(var) = self.globals.iter_mut().find(|v| v.id == id) {
            var.enabled = !var.enabled;
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn remove_global(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.globals.len();
        self.globals.retain(|v| v.id != id);
        if self.globals.len() != before {
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn reorder_global(&mut self, source_id: &str, target_id: &str, cx: &mut Context<Self>) {
        if source_id == target_id {
            return;
        }
        let Some(from) = self.globals.iter().position(|v| v.id == source_id) else {
            return;
        };
        let Some(to) = self.globals.iter().position(|v| v.id == target_id) else {
            return;
        };
        let var = self.globals.remove(from);
        self.globals.insert(to, var);
        self.persist(cx);
        cx.notify();
    }

    pub fn apply_mutations(
        &mut self,
        sets: &[(String, String)],
        unsets: &[String],
        cx: &mut Context<Self>,
    ) {
        if scripting::apply_variable_mutations_to_vec(&mut self.globals, sets, unsets) {
            self.persist(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::collection::Collection;
    use crate::services::storage::{StorageBackend, StorageError};

    #[derive(Clone, Default)]
    struct FakeGlobalStorage {
        globals: Arc<Mutex<Vec<Variable>>>,
    }

    impl StorageBackend for FakeGlobalStorage {
        fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
            Ok(Vec::new())
        }
        fn save_collection(&self, _: &Collection) -> Result<(), StorageError> {
            Ok(())
        }
        fn delete_collection(&self, _: &str) -> Result<(), StorageError> {
            Ok(())
        }
        fn load_globals(&self) -> Result<Vec<Variable>, StorageError> {
            Ok(self.globals.lock().unwrap().clone())
        }
        fn save_globals(&self, vars: &[Variable]) -> Result<(), StorageError> {
            *self.globals.lock().unwrap() = vars.to_vec();
            Ok(())
        }
        fn load_history_index(
            &self,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn load_history_entry(
            &self,
            _: &str,
        ) -> Result<Option<crate::models::history::HistoryEntry>, StorageError> {
            Ok(None)
        }
        fn save_history_entry(
            &self,
            _: &crate::models::history::HistoryEntry,
            _: usize,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn delete_history_entry(
            &self,
            _: &str,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn clear_history(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    #[gpui::test]
    async fn manages_and_persists_global_variables(cx: &mut TestAppContext) {
        let storage = FakeGlobalStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));

        let state = cx.new(|_| VariablesState::new());
        state.update(cx, |s, cx| {
            let id = s.add_global(cx);
            s.update_global_key(&id, "api_url".to_string(), cx);
            s.update_global_value(&id, "https://example.com".to_string(), cx);
        });
        cx.run_until_parked();

        assert_eq!(storage.load_globals().unwrap().len(), 1);
        assert_eq!(storage.load_globals().unwrap()[0].key, "api_url");

        state.update(cx, |s, cx| {
            let id = s.globals()[0].id.clone();
            s.toggle_global(&id, cx);
            assert!(!s.globals()[0].enabled);
            s.remove_global(&id, cx);
            assert!(s.globals().is_empty());
        });
        cx.run_until_parked();
        assert!(storage.load_globals().unwrap().is_empty());

        let (id1, id2, id3) = state.update(cx, |s, cx| {
            let a = s.add_global(cx);
            let b = s.add_global(cx);
            let c = s.add_global(cx);
            (a, b, c)
        });
        state.update(cx, |s, cx| {
            s.reorder_global(&id3, &id1, cx);
            let order: Vec<&str> = s.globals().iter().map(|v| v.id.as_str()).collect();
            assert_eq!(order, vec![id3.as_str(), id1.as_str(), id2.as_str()]);
        });
        cx.run_until_parked();
        let stored_order: Vec<String> = storage
            .load_globals()
            .unwrap()
            .into_iter()
            .map(|v| v.id)
            .collect();
        assert_eq!(stored_order, vec![id3, id1, id2]);
    }
}
