use std::collections::VecDeque;

use gpui::Context;

use crate::models::history::{HistoryEntry, HistorySummary, MAX_HISTORY_ENTRIES};
use crate::services::storage::StorageService;

pub struct HistoryState {
    entries: Vec<HistorySummary>,
    selected_id: Option<String>,
    selected_entry: Option<HistoryEntry>,
    is_loading_entry: bool,
    error: Option<String>,
    persist_in_flight: bool,
    pending_saves: VecDeque<HistoryEntry>,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryState {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            selected_id: None,
            selected_entry: None,
            is_loading_entry: false,
            error: None,
            persist_in_flight: false,
            pending_saves: VecDeque::new(),
        }
    }

    pub fn entries(&self) -> &[HistorySummary] {
        &self.entries
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected_id.as_deref()
    }

    pub fn selected_entry(&self) -> Option<&HistoryEntry> {
        self.selected_entry.as_ref()
    }

    pub fn is_loading_entry(&self) -> bool {
        self.is_loading_entry
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.error.take().is_some() {
            cx.notify();
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.load_history_index() })
                .await;
            this.update(cx, |state, cx| {
                match result {
                    Ok(entries) => {
                        state.entries = entries;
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

    pub fn record_execution(&mut self, entry: HistoryEntry, cx: &mut Context<Self>) {
        self.entries.retain(|item| item.id != entry.summary.id);
        self.entries.insert(0, entry.summary.clone());
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            self.entries.truncate(MAX_HISTORY_ENTRIES);
        }
        self.pending_saves.push_back(entry);
        self.flush_pending_saves(cx);
        cx.notify();
    }

    fn flush_pending_saves(&mut self, cx: &mut Context<Self>) {
        if self.persist_in_flight {
            return;
        }
        let Some(entry) = self.pending_saves.pop_front() else {
            return;
        };
        self.persist_in_flight = true;
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.save_history_entry(&entry, MAX_HISTORY_ENTRIES) })
                .await;
            this.update(cx, |state, cx| {
                state.persist_in_flight = false;
                match result {
                    Ok(index) => {
                        state.entries = index;
                        state.error = None;
                    }
                    Err(err) => {
                        state.error = Some(err.to_string());
                    }
                }
                state.flush_pending_saves(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn select_entry(&mut self, entry_id: String, cx: &mut Context<Self>) {
        self.selected_id = Some(entry_id.clone());
        self.selected_entry = None;
        self.is_loading_entry = true;
        self.error = None;
        let storage = cx.global::<StorageService>().clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let id_for_bg = entry_id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { storage.load_history_entry(&id_for_bg) })
                .await;
            this.update(cx, |state, cx| {
                if state.selected_id.as_deref() != Some(entry_id.as_str()) {
                    return;
                }
                state.is_loading_entry = false;
                match result {
                    Ok(entry) => {
                        state.selected_entry = entry;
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

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected_id.is_some() || self.selected_entry.is_some() || self.is_loading_entry {
            self.selected_id = None;
            self.selected_entry = None;
            self.is_loading_entry = false;
            cx.notify();
        }
    }

    pub fn delete_entry(&mut self, entry_id: &str, cx: &mut Context<Self>) {
        self.entries.retain(|item| item.id != entry_id);
        if self.selected_id.as_deref() == Some(entry_id) {
            self.selected_id = None;
            self.selected_entry = None;
            self.is_loading_entry = false;
        }
        let id = entry_id.to_string();
        let storage = cx.global::<StorageService>().clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.delete_history_entry(&id) })
                .await;
            this.update(cx, |state, cx| {
                match result {
                    Ok(index) => {
                        state.entries = index;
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

    pub fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        self.pending_saves.clear();
        self.selected_id = None;
        self.selected_entry = None;
        self.is_loading_entry = false;
        self.error = None;
        let storage = cx.global::<StorageService>().clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.clear_history() })
                .await;
            if let Err(err) = result {
                this.update(cx, |state, cx| {
                    state.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::collection::{Collection, RequestDefinition};
    use crate::models::http::{HttpMethod, HttpRequestData, RequestBody};
    use crate::models::variable::Variable;
    use crate::services::storage::{StorageBackend, StorageError};

    #[derive(Clone, Default)]
    struct FakeHistoryStorage {
        index: Arc<Mutex<Vec<HistorySummary>>>,
        entries: Arc<Mutex<HashMap<String, HistoryEntry>>>,
    }

    impl StorageBackend for FakeHistoryStorage {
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
            Ok(Vec::new())
        }
        fn save_globals(&self, _: &[Variable]) -> Result<(), StorageError> {
            Ok(())
        }
        fn load_history_index(&self) -> Result<Vec<HistorySummary>, StorageError> {
            Ok(self.index.lock().unwrap().clone())
        }
        fn load_history_entry(&self, entry_id: &str) -> Result<Option<HistoryEntry>, StorageError> {
            Ok(self.entries.lock().unwrap().get(entry_id).cloned())
        }
        fn save_history_entry(
            &self,
            entry: &HistoryEntry,
            max_entries: usize,
        ) -> Result<Vec<HistorySummary>, StorageError> {
            self.entries
                .lock()
                .unwrap()
                .insert(entry.summary.id.clone(), entry.clone());
            let mut idx = self.index.lock().unwrap();
            idx.retain(|i| i.id != entry.summary.id);
            idx.insert(0, entry.summary.clone());
            idx.truncate(max_entries);
            Ok(idx.clone())
        }
        fn delete_history_entry(&self, entry_id: &str) -> Result<Vec<HistorySummary>, StorageError> {
            self.entries.lock().unwrap().remove(entry_id);
            let mut idx = self.index.lock().unwrap();
            idx.retain(|i| i.id != entry_id);
            Ok(idx.clone())
        }
        fn clear_history(&self) -> Result<(), StorageError> {
            self.entries.lock().unwrap().clear();
            self.index.lock().unwrap().clear();
            Ok(())
        }
    }

    fn sample_entry(name: &str) -> HistoryEntry {
        HistoryEntry::from_execution(
            name.to_string(),
            RequestDefinition::default(),
            HttpRequestData {
                method: HttpMethod::Get,
                url: format!("https://example.com/{name}"),
                headers: Vec::new(),
                body: RequestBody::None,
            },
            None,
            None,
        )
    }

    #[gpui::test]
    async fn history_state_records_selects_deletes_and_clears(cx: &mut TestAppContext) {
        let storage = FakeHistoryStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));

        let history = cx.new(|_| HistoryState::new());
        let e1 = sample_entry("first");
        let e2 = sample_entry("second");
        let e1_id = e1.summary.id.clone();
        let e2_id = e2.summary.id.clone();

        history.update(cx, |h, cx| {
            h.record_execution(e1, cx);
            h.record_execution(e2, cx);
        });
        cx.run_until_parked();

        history.read_with(cx, |h, _| {
            assert_eq!(h.entries().len(), 2);
            assert_eq!(h.entries()[0].id, e2_id);
        });

        history.update(cx, |h, cx| {
            h.select_entry(e1_id.clone(), cx);
        });
        cx.run_until_parked();

        history.read_with(cx, |h, _| {
            assert_eq!(h.selected_entry().unwrap().summary.id, e1_id);
            assert!(!h.is_loading_entry());
        });

        history.update(cx, |h, cx| {
            h.delete_entry(&e1_id, cx);
        });
        cx.run_until_parked();

        history.read_with(cx, |h, _| {
            assert_eq!(h.entries().len(), 1);
            assert!(h.selected_entry().is_none());
        });

        history.update(cx, |h, cx| {
            h.clear_all(cx);
        });
        cx.run_until_parked();

        assert!(storage.load_history_index().unwrap().is_empty());
        history.read_with(cx, |h, _| assert!(h.entries().is_empty()));
    }
}
