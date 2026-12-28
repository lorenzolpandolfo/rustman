use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Global;
use serde::Serialize;

use crate::models::collection::{Collection, SavedRequest};
use crate::models::history::{HistoryEntry, HistorySummary};
use crate::models::settings::AppSettings;
use crate::models::variable::Variable;

pub fn write_pretty_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StorageError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| StorageError(format!("Failed to create directory: {err}")))?;
    }
    let raw = serde_json::to_string_pretty(value)
        .map_err(|err| StorageError(format!("Failed to serialize JSON: {err}")))?;
    std::fs::write(path, raw)
        .map_err(|err| StorageError(format!("Failed to write '{}': {err}", path.display())))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageError(pub String);

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for StorageError {}

pub trait StorageBackend: Send + Sync {
    fn load_collections(&self) -> Result<Vec<Collection>, StorageError>;
    fn save_collection(&self, collection: &Collection) -> Result<(), StorageError>;
    fn delete_collection(&self, collection_id: &str) -> Result<(), StorageError>;
    fn load_root_requests(&self) -> Result<Vec<SavedRequest>, StorageError> {
        Ok(Vec::new())
    }
    fn save_root_requests(&self, _requests: &[SavedRequest]) -> Result<(), StorageError> {
        Ok(())
    }
    fn load_settings(&self) -> Result<AppSettings, StorageError> {
        Ok(AppSettings::default())
    }
    fn save_settings(&self, _settings: &AppSettings) -> Result<(), StorageError> {
        Ok(())
    }
    fn load_globals(&self) -> Result<Vec<Variable>, StorageError>;
    fn save_globals(&self, vars: &[Variable]) -> Result<(), StorageError>;
    fn load_history_index(&self) -> Result<Vec<HistorySummary>, StorageError>;
    fn load_history_entry(&self, entry_id: &str) -> Result<Option<HistoryEntry>, StorageError>;
    fn save_history_entry(
        &self,
        entry: &HistoryEntry,
        max_entries: usize,
    ) -> Result<Vec<HistorySummary>, StorageError>;
    fn delete_history_entry(&self, entry_id: &str) -> Result<Vec<HistorySummary>, StorageError>;
    fn clear_history(&self) -> Result<(), StorageError>;
}

pub struct JsonFileStorage {
    base_dir: PathBuf,
}

impl JsonFileStorage {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    pub fn default_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("rustman")
    }

    fn collections_dir(&self) -> PathBuf {
        self.base_dir.join("collections")
    }

    fn collection_path(&self, collection_id: &str) -> PathBuf {
        self.collections_dir().join(format!("{collection_id}.json"))
    }

    fn globals_path(&self) -> PathBuf {
        self.base_dir.join("globals.json")
    }

    fn root_requests_path(&self) -> PathBuf {
        self.base_dir.join("root_requests.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.base_dir.join("settings.json")
    }

    fn history_dir(&self) -> PathBuf {
        self.base_dir.join("history")
    }

    fn history_index_path(&self) -> PathBuf {
        self.history_dir().join("index.json")
    }

    fn history_entries_dir(&self) -> PathBuf {
        self.history_dir().join("entries")
    }

    fn history_entry_path(&self, entry_id: &str) -> PathBuf {
        self.history_entries_dir().join(format!("{entry_id}.json"))
    }

    fn save_history_index(&self, index: &[HistorySummary]) -> Result<(), StorageError> {
        let dir = self.history_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| StorageError(format!("Failed to create history dir: {err}")))?;
        let target = self.history_index_path();
        let temp = dir.join(format!("index.{}.json.tmp", uuid::Uuid::new_v4()));
        let raw = serde_json::to_string_pretty(index)
            .map_err(|err| StorageError(format!("Failed to serialize history index: {err}")))?;
        std::fs::write(&temp, raw)
            .map_err(|err| StorageError(format!("Failed to write temp history index: {err}")))?;
        if let Err(err) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(StorageError(format!("Failed to persist history index: {err}")));
        }
        Ok(())
    }
}

impl StorageBackend for JsonFileStorage {
    fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
        let dir = self.collections_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let entries = std::fs::read_dir(&dir)
            .map_err(|err| StorageError(format!("Failed to read collections dir: {err}")))?;
        let mut collections = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|err| StorageError(format!("Failed to read dir entry: {err}")))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let raw = std::fs::read_to_string(&path).map_err(|err| {
                StorageError(format!("Failed to read '{}': {err}", path.display()))
            })?;
            let collection: Collection = serde_json::from_str(&raw).map_err(|err| {
                StorageError(format!("Failed to parse '{}': {err}", path.display()))
            })?;
            collections.push(collection);
        }
        collections.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(collections)
    }

    fn save_collection(&self, collection: &Collection) -> Result<(), StorageError> {
        let dir = self.collections_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| StorageError(format!("Failed to create collections dir: {err}")))?;
        let target = self.collection_path(&collection.id);
        let temp = dir.join(format!("{}.{}.json.tmp", collection.id, uuid::Uuid::new_v4()));
        let raw = serde_json::to_string_pretty(collection)
            .map_err(|err| StorageError(format!("Failed to serialize collection: {err}")))?;
        std::fs::write(&temp, raw)
            .map_err(|err| StorageError(format!("Failed to write temp file: {err}")))?;
        if let Err(err) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(StorageError(format!("Failed to persist collection: {err}")));
        }
        Ok(())
    }

    fn delete_collection(&self, collection_id: &str) -> Result<(), StorageError> {
        let target = self.collection_path(collection_id);
        match std::fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            Err(err) => Err(StorageError(format!(
                "Failed to delete collection '{}': {err}",
                collection_id
            ))),
        }
    }

    fn load_root_requests(&self) -> Result<Vec<SavedRequest>, StorageError> {
        let path = self.root_requests_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|err| StorageError(format!("Failed to read root_requests.json: {err}")))?;
        serde_json::from_str(&raw)
            .map_err(|err| StorageError(format!("Failed to parse root_requests.json: {err}")))
    }

    fn save_root_requests(&self, requests: &[SavedRequest]) -> Result<(), StorageError> {
        std::fs::create_dir_all(&self.base_dir)
            .map_err(|err| StorageError(format!("Failed to create data dir: {err}")))?;
        let target = self.root_requests_path();
        let temp = self
            .base_dir
            .join(format!("root_requests.{}.json.tmp", uuid::Uuid::new_v4()));
        let raw = serde_json::to_string_pretty(requests)
            .map_err(|err| StorageError(format!("Failed to serialize root requests: {err}")))?;
        std::fs::write(&temp, raw)
            .map_err(|err| StorageError(format!("Failed to write temp root requests: {err}")))?;
        if let Err(err) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(StorageError(format!(
                "Failed to persist root requests: {err}"
            )));
        }
        Ok(())
    }

    fn load_settings(&self) -> Result<AppSettings, StorageError> {
        let path = self.settings_path();
        if !path.exists() {
            return Ok(AppSettings::default());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|err| StorageError(format!("Failed to read settings.json: {err}")))?;
        serde_json::from_str(&raw)
            .map_err(|err| StorageError(format!("Failed to parse settings.json: {err}")))
    }

    fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        std::fs::create_dir_all(&self.base_dir)
            .map_err(|err| StorageError(format!("Failed to create data dir: {err}")))?;
        let target = self.settings_path();
        let temp = self
            .base_dir
            .join(format!("settings.{}.json.tmp", uuid::Uuid::new_v4()));
        let raw = serde_json::to_string_pretty(settings)
            .map_err(|err| StorageError(format!("Failed to serialize settings: {err}")))?;
        std::fs::write(&temp, raw)
            .map_err(|err| StorageError(format!("Failed to write temp settings: {err}")))?;
        if let Err(err) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(StorageError(format!("Failed to persist settings: {err}")));
        }
        Ok(())
    }

    fn load_globals(&self) -> Result<Vec<Variable>, StorageError> {
        let path = self.globals_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|err| StorageError(format!("Failed to read globals.json: {err}")))?;
        serde_json::from_str(&raw)
            .map_err(|err| StorageError(format!("Failed to parse globals.json: {err}")))
    }

    fn save_globals(&self, vars: &[Variable]) -> Result<(), StorageError> {
        write_pretty_json(&self.globals_path(), &vars)
    }

    fn load_history_index(&self) -> Result<Vec<HistorySummary>, StorageError> {
        let path = self.history_index_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|err| StorageError(format!("Failed to read history index: {err}")))?;
        serde_json::from_str(&raw)
            .map_err(|err| StorageError(format!("Failed to parse history index: {err}")))
    }

    fn load_history_entry(&self, entry_id: &str) -> Result<Option<HistoryEntry>, StorageError> {
        let path = self.history_entry_path(entry_id);
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&path).map_err(|err| {
            StorageError(format!("Failed to read history entry '{}': {err}", entry_id))
        })?;
        let entry: HistoryEntry = serde_json::from_str(&raw).map_err(|err| {
            StorageError(format!("Failed to parse history entry '{}': {err}", entry_id))
        })?;
        Ok(Some(entry))
    }

    fn save_history_entry(
        &self,
        entry: &HistoryEntry,
        max_entries: usize,
    ) -> Result<Vec<HistorySummary>, StorageError> {
        write_pretty_json(&self.history_entry_path(&entry.summary.id), entry)?;
        let mut index = self.load_history_index()?;
        index.retain(|item| item.id != entry.summary.id);
        index.insert(0, entry.summary.clone());
        if index.len() > max_entries {
            let removed: Vec<HistorySummary> = index.drain(max_entries..).collect();
            for old in removed {
                let path = self.history_entry_path(&old.id);
                let _ = std::fs::remove_file(path);
            }
        }
        self.save_history_index(&index)?;
        Ok(index)
    }

    fn delete_history_entry(&self, entry_id: &str) -> Result<Vec<HistorySummary>, StorageError> {
        match std::fs::remove_file(self.history_entry_path(entry_id)) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                return Err(StorageError(format!(
                    "Failed to delete history entry '{}': {err}",
                    entry_id
                )));
            }
        }
        let mut index = self.load_history_index()?;
        index.retain(|item| item.id != entry_id);
        self.save_history_index(&index)?;
        Ok(index)
    }

    fn clear_history(&self) -> Result<(), StorageError> {
        match std::fs::remove_file(self.history_index_path()) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                return Err(StorageError(format!(
                    "Failed to remove history index: {err}"
                )));
            }
        }
        let entries_dir = self.history_entries_dir();
        if entries_dir.exists() {
            let entries = std::fs::read_dir(&entries_dir)
                .map_err(|err| StorageError(format!("Failed to read history entries dir: {err}")))?;
            for entry in entries {
                let entry = entry
                    .map_err(|err| StorageError(format!("Failed to read history entry dir: {err}")))?;
                match std::fs::remove_file(entry.path()) {
                    Ok(()) => {}
                    Err(err) if err.kind() == ErrorKind::NotFound => {}
                    Err(err) => {
                        return Err(StorageError(format!(
                            "Failed to delete history file: {err}"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct StorageService {
    backend: Arc<dyn StorageBackend>,
}

impl Global for StorageService {}

impl StorageService {
    pub fn new(backend: Arc<dyn StorageBackend>) -> Self {
        Self { backend }
    }

    pub fn default_json() -> Self {
        Self::new(Arc::new(JsonFileStorage::new(
            JsonFileStorage::default_data_dir(),
        )))
    }

    pub fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
        self.backend.load_collections()
    }

    pub fn save_collection(&self, collection: &Collection) -> Result<(), StorageError> {
        self.backend.save_collection(collection)
    }

    pub fn delete_collection(&self, collection_id: &str) -> Result<(), StorageError> {
        self.backend.delete_collection(collection_id)
    }

    pub fn load_root_requests(&self) -> Result<Vec<SavedRequest>, StorageError> {
        self.backend.load_root_requests()
    }

    pub fn save_root_requests(&self, requests: &[SavedRequest]) -> Result<(), StorageError> {
        self.backend.save_root_requests(requests)
    }

    pub fn load_settings(&self) -> Result<AppSettings, StorageError> {
        self.backend.load_settings()
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        self.backend.save_settings(settings)
    }

    pub fn load_globals(&self) -> Result<Vec<Variable>, StorageError> {
        self.backend.load_globals()
    }

    pub fn save_globals(&self, vars: &[Variable]) -> Result<(), StorageError> {
        self.backend.save_globals(vars)
    }

    pub fn load_history_index(&self) -> Result<Vec<HistorySummary>, StorageError> {
        self.backend.load_history_index()
    }

    pub fn load_history_entry(&self, entry_id: &str) -> Result<Option<HistoryEntry>, StorageError> {
        self.backend.load_history_entry(entry_id)
    }

    pub fn save_history_entry(
        &self,
        entry: &HistoryEntry,
        max_entries: usize,
    ) -> Result<Vec<HistorySummary>, StorageError> {
        self.backend.save_history_entry(entry, max_entries)
    }

    pub fn delete_history_entry(&self, entry_id: &str) -> Result<Vec<HistorySummary>, StorageError> {
        self.backend.delete_history_entry(entry_id)
    }

    pub fn clear_history(&self) -> Result<(), StorageError> {
        self.backend.clear_history()
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::models::collection::{CollectionNode, SavedRequest};

    #[test]
    fn json_file_storage_saves_sorts_overwrites_and_deletes() {
        let dir = TempDir::new().unwrap();
        let storage = JsonFileStorage::new(dir.path().to_path_buf());

        assert!(storage.load_collections().unwrap().is_empty());

        let mut zeta = Collection::new("Zeta");
        zeta.add_node(None, CollectionNode::Request(SavedRequest::new("Ping")));
        let alpha = Collection::new("Alpha");
        storage.save_collection(&zeta).unwrap();
        storage.save_collection(&alpha).unwrap();

        let loaded = storage.load_collections().unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, "Alpha");
        assert_eq!(loaded[1].name, "Zeta");

        zeta.name = "Beta".to_string();
        storage.save_collection(&zeta).unwrap();
        let reloaded = storage.load_collections().unwrap();
        assert_eq!(reloaded[1].name, "Beta");

        storage.delete_collection(&alpha.id).unwrap();
        storage.delete_collection(&alpha.id).unwrap();
        assert_eq!(storage.load_collections().unwrap().len(), 1);
    }

    #[test]
    fn json_file_storage_persists_globals() {
        let dir = TempDir::new().unwrap();
        let storage = JsonFileStorage::new(dir.path().to_path_buf());
        assert!(storage.load_globals().unwrap().is_empty());

        let vars = vec![Variable::new("base_url", "https://api.example.com")];
        storage.save_globals(&vars).unwrap();
        let loaded = storage.load_globals().unwrap();
        assert_eq!(loaded, vars);
    }

    #[test]
    fn json_file_storage_manages_history_and_retention() {
        use crate::models::collection::RequestDefinition;
        use crate::models::http::{HttpMethod, HttpRequestData, RequestBody};

        let dir = TempDir::new().unwrap();
        let storage = JsonFileStorage::new(dir.path().to_path_buf());
        assert!(storage.load_history_index().unwrap().is_empty());

        let make_entry = |name: &str| {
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
                Some("timeout".to_string()),
            )
        };

        let e1 = make_entry("one");
        let e2 = make_entry("two");
        let e3 = make_entry("three");

        storage.save_history_entry(&e1, 2).unwrap();
        storage.save_history_entry(&e2, 2).unwrap();
        let idx = storage.save_history_entry(&e3, 2).unwrap();
        assert_eq!(idx.len(), 2);
        assert_eq!(idx[0].id, e3.summary.id);
        assert_eq!(idx[1].id, e2.summary.id);
        assert!(storage.load_history_entry(&e1.summary.id).unwrap().is_none());
        assert_eq!(
            storage.load_history_entry(&e3.summary.id).unwrap().unwrap(),
            e3
        );

        let after_del = storage.delete_history_entry(&e2.summary.id).unwrap();
        assert_eq!(after_del.len(), 1);
        assert!(storage.load_history_entry(&e2.summary.id).unwrap().is_none());

        storage.clear_history().unwrap();
        assert!(storage.load_history_index().unwrap().is_empty());
        assert!(storage.load_history_entry(&e3.summary.id).unwrap().is_none());
    }

    #[test]
    fn json_file_storage_handles_concurrent_collection_saves() {
        let dir = TempDir::new().unwrap();
        let storage = Arc::new(JsonFileStorage::new(dir.path().to_path_buf()));
        let base = Collection::new("Concurrent");

        let mut handles = Vec::new();
        for idx in 0..8 {
            let store = storage.clone();
            let mut col = base.clone();
            handles.push(std::thread::spawn(move || {
                for step in 0..10 {
                    col.description = format!("thread-{idx}-step-{step}");
                    store.save_collection(&col).unwrap();
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        let loaded = storage.load_collections().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, base.id);
    }

    #[test]
    fn json_file_storage_persists_settings() {
        use crate::models::settings::RequestLayoutMode;

        let dir = TempDir::new().unwrap();
        let storage = JsonFileStorage::new(dir.path().to_path_buf());
        assert_eq!(
            storage.load_settings().unwrap().layout_mode,
            RequestLayoutMode::SideBySide
        );

        let stacked = AppSettings {
            layout_mode: RequestLayoutMode::Stacked,
        };
        storage.save_settings(&stacked).unwrap();
        assert_eq!(storage.load_settings().unwrap(), stacked);

        let side_by_side = AppSettings {
            layout_mode: RequestLayoutMode::SideBySide,
        };
        storage.save_settings(&side_by_side).unwrap();
        assert_eq!(storage.load_settings().unwrap(), side_by_side);
    }
}
