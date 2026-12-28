use gpui::Context;

use crate::models::settings::{AppSettings, RequestLayoutMode};
use crate::services::storage::StorageService;

pub struct SettingsState {
    settings: AppSettings,
    loaded_modified: bool,
    persisting: bool,
    dirty_persist: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsState {
    pub fn new() -> Self {
        Self {
            settings: AppSettings::default(),
            loaded_modified: false,
            persisting: false,
            dirty_persist: false,
        }
    }

    pub fn layout_mode(&self) -> RequestLayoutMode {
        self.settings.layout_mode
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.load_settings() })
                .await;
            if let Ok(loaded) = result {
                this.update(cx, |state, cx| {
                    if !state.loaded_modified {
                        state.settings = loaded;
                        cx.notify();
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn set_layout_mode(&mut self, mode: RequestLayoutMode, cx: &mut Context<Self>) {
        if self.settings.layout_mode == mode {
            return;
        }
        self.loaded_modified = true;
        self.settings.layout_mode = mode;
        self.persist(cx);
        cx.notify();
    }

    pub fn toggle_layout_mode(&mut self, cx: &mut Context<Self>) {
        let next = match self.settings.layout_mode {
            RequestLayoutMode::SideBySide => RequestLayoutMode::Stacked,
            RequestLayoutMode::Stacked => RequestLayoutMode::SideBySide,
        };
        self.set_layout_mode(next, cx);
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        if self.persisting {
            self.dirty_persist = true;
            return;
        }
        self.persisting = true;
        let snapshot = self.settings.clone();
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { storage.save_settings(&snapshot) })
                .await;
            this.update(cx, |state, cx| {
                state.persisting = false;
                if state.dirty_persist {
                    state.dirty_persist = false;
                    state.persist(cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::collection::Collection;
    use crate::models::history::{HistoryEntry, HistorySummary};
    use crate::models::variable::Variable;
    use crate::services::storage::{StorageBackend, StorageError};

    #[derive(Clone, Default)]
    struct FakeStorage {
        settings: Arc<Mutex<AppSettings>>,
    }

    impl StorageBackend for FakeStorage {
        fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
            Ok(Vec::new())
        }
        fn save_collection(&self, _: &Collection) -> Result<(), StorageError> {
            Ok(())
        }
        fn delete_collection(&self, _: &str) -> Result<(), StorageError> {
            Ok(())
        }
        fn load_settings(&self) -> Result<AppSettings, StorageError> {
            Ok(self.settings.lock().unwrap().clone())
        }
        fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
            *self.settings.lock().unwrap() = settings.clone();
            Ok(())
        }
        fn load_globals(&self) -> Result<Vec<Variable>, StorageError> {
            Ok(Vec::new())
        }
        fn save_globals(&self, _: &[Variable]) -> Result<(), StorageError> {
            Ok(())
        }
        fn load_history_index(&self) -> Result<Vec<HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn load_history_entry(&self, _: &str) -> Result<Option<HistoryEntry>, StorageError> {
            Ok(None)
        }
        fn save_history_entry(
            &self,
            _: &HistoryEntry,
            _: usize,
        ) -> Result<Vec<HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn delete_history_entry(&self, _: &str) -> Result<Vec<HistorySummary>, StorageError> {
            Ok(Vec::new())
        }
        fn clear_history(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    #[gpui::test]
    fn settings_state_persists_and_reloads_layout_mode(cx: &mut TestAppContext) {
        let storage = FakeStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));

        let state = cx.new(|_| SettingsState::new());
        state.update(cx, |s, cx| s.load(cx));
        cx.run_until_parked();
        assert_eq!(
            state.read_with(cx, |s, _| s.layout_mode()),
            RequestLayoutMode::SideBySide
        );

        state.update(cx, |s, cx| s.toggle_layout_mode(cx));
        cx.run_until_parked();
        assert_eq!(
            state.read_with(cx, |s, _| s.layout_mode()),
            RequestLayoutMode::Stacked
        );
        assert_eq!(
            storage.load_settings().unwrap().layout_mode,
            RequestLayoutMode::Stacked
        );

        let reloaded = cx.new(|_| SettingsState::new());
        reloaded.update(cx, |s, cx| s.load(cx));
        cx.run_until_parked();
        assert_eq!(
            reloaded.read_with(cx, |s, _| s.layout_mode()),
            RequestLayoutMode::Stacked
        );
    }
}
