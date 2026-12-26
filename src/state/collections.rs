use std::path::PathBuf;

use gpui::{Context, Entity};

use crate::models::auth::AuthConfig;
use crate::models::collection::{Collection, CollectionNode, FolderItem, SavedRequest};
use crate::models::script::ScriptConfig;
use crate::models::variable::Variable;
use crate::services::scripting;
use crate::services::storage::{self, StorageService};
use crate::services::transfer;
use crate::state::request::RequestState;

pub struct CollectionsState {
    collections: Vec<Collection>,
    is_loading: bool,
    error: Option<String>,
}

impl Default for CollectionsState {
    fn default() -> Self {
        Self::new()
    }
}

impl CollectionsState {
    pub fn new() -> Self {
        Self {
            collections: Vec::new(),
            is_loading: false,
            error: None,
        }
    }

    pub fn collections(&self) -> &[Collection] {
        &self.collections
    }

    pub fn collection(&self, collection_id: &str) -> Option<&Collection> {
        self.collections.iter().find(|c| c.id == collection_id)
    }

    pub fn collection_variables(&self, collection_id: &str) -> Vec<Variable> {
        self.collection(collection_id)
            .map(|c| c.variables.clone())
            .unwrap_or_default()
    }

    pub fn ancestor_auths_for_request(
        &self,
        collection_id: &str,
        request_id: &str,
    ) -> Vec<(String, AuthConfig)> {
        self.collection(collection_id)
            .map(|c| c.ancestor_auths_for_request(request_id))
            .unwrap_or_default()
    }

    pub fn ancestor_scripts_for_request(
        &self,
        collection_id: &str,
        request_id: &str,
    ) -> Vec<ScriptConfig> {
        self.collection(collection_id)
            .map(|c| c.ancestor_scripts_for_request(request_id))
            .unwrap_or_default()
    }

    pub fn request_breadcrumb(&self, collection_id: &str, request_id: &str) -> Vec<String> {
        self.collection(collection_id)
            .map(|c| c.request_breadcrumb(request_id))
            .unwrap_or_default()
    }

    pub fn set_collection_scripts(
        &mut self,
        collection_id: &str,
        scripts: ScriptConfig,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.scripts == scripts {
            return;
        }
        collection.scripts = scripts;
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
    }

    pub fn apply_collection_variable_mutations(
        &mut self,
        collection_id: &str,
        sets: &[(String, String)],
        unsets: &[String],
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if scripting::apply_variable_mutations_to_vec(&mut collection.variables, sets, unsets) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn set_collection_auth(
        &mut self,
        collection_id: &str,
        auth: AuthConfig,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.auth == auth {
            return;
        }
        collection.auth = auth;
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
    }

    pub fn add_collection_variable(
        &mut self,
        collection_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let collection = self.collections.iter_mut().find(|c| c.id == collection_id)?;
        let var = Variable::new("", "");
        let id = var.id.clone();
        collection.variables.push(var);
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
        Some(id)
    }

    pub fn update_collection_variable_key(
        &mut self,
        collection_id: &str,
        var_id: &str,
        key: String,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if let Some(var) = collection.variables.iter_mut().find(|v| v.id == var_id)
            && var.key != key
        {
            var.key = key;
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn update_collection_variable_value(
        &mut self,
        collection_id: &str,
        var_id: &str,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if let Some(var) = collection.variables.iter_mut().find(|v| v.id == var_id)
            && var.value != value
        {
            var.value = value;
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn toggle_collection_variable(
        &mut self,
        collection_id: &str,
        var_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if let Some(var) = collection.variables.iter_mut().find(|v| v.id == var_id) {
            var.enabled = !var.enabled;
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn remove_collection_variable(
        &mut self,
        collection_id: &str,
        var_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        let before = collection.variables.len();
        collection.variables.retain(|v| v.id != var_id);
        if collection.variables.len() != before {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.is_loading = true;
        self.error = None;
        let storage = cx.global::<StorageService>().clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.load_collections() })
                .await;

            this.update(cx, |state, cx| {
                state.is_loading = false;
                match result {
                    Ok(collections) => {
                        state.collections = collections;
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

    fn persist_collection(&self, collection: Collection, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.save_collection(&collection) })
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

    fn persist_delete_collection(&self, collection_id: String, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage.delete_collection(&collection_id) })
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

    pub fn create_collection(&mut self, name: String, cx: &mut Context<Self>) -> String {
        let final_name = if name.trim().is_empty() {
            "New Collection".to_string()
        } else {
            name.trim().to_string()
        };
        let collection = Collection::new(final_name);
        let id = collection.id.clone();
        self.collections.push(collection.clone());
        self.persist_collection(collection, cx);
        cx.notify();
        id
    }

    pub fn rename_collection(
        &mut self,
        collection_id: &str,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.name == trimmed {
            return;
        }
        collection.name = trimmed.to_string();
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
    }

    pub fn update_collection_description(
        &mut self,
        collection_id: &str,
        description: String,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.description == description {
            return;
        }
        collection.description = description;
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
    }

    pub fn reorder_node_before(
        &mut self,
        collection_id: &str,
        source_id: &str,
        target_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.reorder_node_before(source_id, target_id) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn move_node_into_folder(
        &mut self,
        collection_id: &str,
        source_id: &str,
        folder_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.move_node_into_folder(source_id, folder_id) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn move_node_to_root(
        &mut self,
        collection_id: &str,
        source_id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.move_node_to_root(source_id) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn move_node_between_collections_to_root(
        &mut self,
        source_col_id: &str,
        node_id: &str,
        target_col_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        if source_col_id == target_col_id {
            return Vec::new();
        }
        let Some(src_idx) = self.collections.iter().position(|c| c.id == source_col_id) else {
            return Vec::new();
        };
        let Some(dst_idx) = self.collections.iter().position(|c| c.id == target_col_id) else {
            return Vec::new();
        };
        let Some(node) = self.collections[src_idx].take_node(node_id) else {
            return Vec::new();
        };
        let moved_ids = crate::models::collection::collect_request_ids(&node);
        self.collections[dst_idx].insert_node_at_root(node);
        let src_snap = self.collections[src_idx].clone();
        let dst_snap = self.collections[dst_idx].clone();
        self.persist_collection(src_snap, cx);
        self.persist_collection(dst_snap, cx);
        cx.notify();
        moved_ids
    }

    pub fn move_node_between_collections_into_folder(
        &mut self,
        source_col_id: &str,
        node_id: &str,
        target_col_id: &str,
        target_folder_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        if source_col_id == target_col_id {
            return Vec::new();
        }
        let Some(src_idx) = self.collections.iter().position(|c| c.id == source_col_id) else {
            return Vec::new();
        };
        let Some(dst_idx) = self.collections.iter().position(|c| c.id == target_col_id) else {
            return Vec::new();
        };
        if !self.collections[dst_idx].contains_node(target_folder_id) {
            return Vec::new();
        }
        let Some(node) = self.collections[src_idx].take_node(node_id) else {
            return Vec::new();
        };
        let moved_ids = crate::models::collection::collect_request_ids(&node);
        if !self.collections[dst_idx].insert_node_into_folder(target_folder_id, node.clone()) {
            self.collections[src_idx].insert_node_at_root(node);
            return Vec::new();
        }
        let src_snap = self.collections[src_idx].clone();
        let dst_snap = self.collections[dst_idx].clone();
        self.persist_collection(src_snap, cx);
        self.persist_collection(dst_snap, cx);
        cx.notify();
        moved_ids
    }

    pub fn move_node_between_collections_before(
        &mut self,
        source_col_id: &str,
        node_id: &str,
        target_col_id: &str,
        target_node_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        if source_col_id == target_col_id {
            return Vec::new();
        }
        let Some(src_idx) = self.collections.iter().position(|c| c.id == source_col_id) else {
            return Vec::new();
        };
        let Some(dst_idx) = self.collections.iter().position(|c| c.id == target_col_id) else {
            return Vec::new();
        };
        if !self.collections[dst_idx].contains_node(target_node_id) {
            return Vec::new();
        }
        let Some(node) = self.collections[src_idx].take_node(node_id) else {
            return Vec::new();
        };
        let moved_ids = crate::models::collection::collect_request_ids(&node);
        if !self.collections[dst_idx].insert_node_before(target_node_id, node.clone()) {
            self.collections[src_idx].insert_node_at_root(node);
            return Vec::new();
        }
        let src_snap = self.collections[src_idx].clone();
        let dst_snap = self.collections[dst_idx].clone();
        self.persist_collection(src_snap, cx);
        self.persist_collection(dst_snap, cx);
        cx.notify();
        moved_ids
    }

    pub fn export_collection_to_path(
        &self,
        collection_id: &str,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(snapshot) = self.collection(collection_id).cloned() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage::write_pretty_json(&path, &snapshot) })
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

    pub fn export_request_to_path(
        &self,
        collection_id: &str,
        request_id: &str,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(snapshot) = self
            .collection(collection_id)
            .and_then(|c| c.find_request(request_id))
            .cloned()
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { storage::write_pretty_json(&path, &snapshot) })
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

    pub fn import_collection_from_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let storage = cx.global::<StorageService>().clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let collection = transfer::import_collection_from_path(&path)
                        .map_err(|err| err.to_string())?;
                    storage
                        .save_collection(&collection)
                        .map_err(|err| err.to_string())?;
                    Ok::<Collection, String>(collection)
                })
                .await;
            this.update(cx, |state, cx| {
                match result {
                    Ok(collection) => {
                        state.collections.push(collection);
                        state.error = None;
                    }
                    Err(err) => {
                        state.error = Some(err);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn import_collection_from_json(
        &mut self,
        raw: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let collection = transfer::parse_import_json(raw).map_err(|err| err.to_string())?;
        let id = collection.id.clone();
        self.collections.push(collection.clone());
        self.persist_collection(collection, cx);
        cx.notify();
        Ok(id)
    }

    pub fn delete_collection(&mut self, collection_id: &str, cx: &mut Context<Self>) {
        let before = self.collections.len();
        self.collections.retain(|c| c.id != collection_id);
        if self.collections.len() != before {
            self.persist_delete_collection(collection_id.to_string(), cx);
            cx.notify();
        }
    }

    pub fn create_folder(
        &mut self,
        collection_id: &str,
        parent_folder_id: Option<&str>,
        name: String,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let final_name = if name.trim().is_empty() {
            "New Folder".to_string()
        } else {
            name.trim().to_string()
        };
        let collection = self.collections.iter_mut().find(|c| c.id == collection_id)?;
        let folder = FolderItem::new(final_name);
        let folder_id = folder.id.clone();
        if !collection.add_node(parent_folder_id, CollectionNode::Folder(folder)) {
            return None;
        }
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
        Some(folder_id)
    }

    pub fn create_request(
        &mut self,
        collection_id: &str,
        parent_folder_id: Option<&str>,
        name: String,
        cx: &mut Context<Self>,
    ) -> Option<SavedRequest> {
        let final_name = if name.trim().is_empty() {
            "New Request".to_string()
        } else {
            name.trim().to_string()
        };
        let collection = self.collections.iter_mut().find(|c| c.id == collection_id)?;
        let req = SavedRequest::new(final_name);
        if !collection.add_node(parent_folder_id, CollectionNode::Request(req.clone())) {
            return None;
        }
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
        Some(req)
    }

    pub fn rename_node(
        &mut self,
        collection_id: &str,
        node_id: &str,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.rename_node(node_id, trimmed.to_string()) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn delete_node(&mut self, collection_id: &str, node_id: &str, cx: &mut Context<Self>) {
        let Some(collection) = self.collections.iter_mut().find(|c| c.id == collection_id) else {
            return;
        };
        if collection.delete_node(node_id) {
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            cx.notify();
        }
    }

    pub fn duplicate_request(
        &mut self,
        collection_id: &str,
        request_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<SavedRequest> {
        let collection = self.collections.iter_mut().find(|c| c.id == collection_id)?;
        let copy = collection.duplicate_request(request_id)?;
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        cx.notify();
        Some(copy)
    }

    pub fn collection_contains_request(&self, collection_id: &str, request_id: &str) -> bool {
        self.collections
            .iter()
            .find(|c| c.id == collection_id)
            .is_some_and(|c| c.contains_request(request_id))
    }

    pub fn node_contains_request(
        &self,
        collection_id: &str,
        node_id: &str,
        request_id: &str,
    ) -> bool {
        self.collections
            .iter()
            .find(|c| c.id == collection_id)
            .is_some_and(|c| c.node_contains_request(node_id, request_id))
    }

    pub fn save_current_request(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        let (active_col, active_req, raw_name, definition) = {
            let state = request_state.read(cx);
            (
                state.active_collection_id().map(ToOwned::to_owned),
                state.active_request_id().map(ToOwned::to_owned),
                state.request_name().to_string(),
                state.to_definition(),
            )
        };
        let final_name = if raw_name.trim().is_empty() {
            "Untitled Request".to_string()
        } else {
            raw_name.trim().to_string()
        };

        if let (Some(col_id), Some(req_id)) = (active_col, active_req)
            && let Some(collection) = self.collections.iter_mut().find(|c| c.id == col_id)
            && let Some(saved) = collection.find_request_mut(&req_id)
        {
            saved.name = final_name.clone();
            saved.request = definition;
            let snapshot = collection.clone();
            self.persist_collection(snapshot, cx);
            request_state.update(cx, |r, cx| r.mark_saved(col_id, req_id, final_name, cx));
            cx.notify();
            return;
        }

        if self.collections.is_empty() {
            self.collections.push(Collection::new("My Collection"));
        }
        let collection = &mut self.collections[0];
        let col_id = collection.id.clone();
        let saved = SavedRequest {
            id: uuid::Uuid::new_v4().to_string(),
            name: final_name.clone(),
            request: definition,
        };
        let req_id = saved.id.clone();
        collection.items.push(CollectionNode::Request(saved));
        let snapshot = collection.clone();
        self.persist_collection(snapshot, cx);
        request_state.update(cx, |r, cx| r.mark_saved(col_id, req_id, final_name, cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::http::HttpMethod;
    use crate::services::storage::{StorageBackend, StorageError};

    #[derive(Clone, Default)]
    struct InMemoryStorage {
        data: Arc<Mutex<HashMap<String, Collection>>>,
    }

    impl StorageBackend for InMemoryStorage {
        fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
            let mut list: Vec<Collection> = self.data.lock().unwrap().values().cloned().collect();
            list.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(list)
        }

        fn save_collection(&self, collection: &Collection) -> Result<(), StorageError> {
            self.data
                .lock()
                .unwrap()
                .insert(collection.id.clone(), collection.clone());
            Ok(())
        }

        fn delete_collection(&self, collection_id: &str) -> Result<(), StorageError> {
            self.data.lock().unwrap().remove(collection_id);
            Ok(())
        }

        fn load_globals(&self) -> Result<Vec<Variable>, StorageError> {
            Ok(Vec::new())
        }

        fn save_globals(&self, _: &[Variable]) -> Result<(), StorageError> {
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
    async fn crud_and_save_current_request_persist_to_storage(cx: &mut TestAppContext) {
        let storage = InMemoryStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));

        let collections = cx.new(|_| CollectionsState::new());
        let request = cx.new(|_| RequestState::new());

        request.update(cx, |r, cx| {
            r.set_request_name("Healthcheck".to_string(), cx);
            r.set_method(HttpMethod::Post, cx);
            r.set_url("https://api.example.com/health".to_string(), cx);
            assert!(r.is_dirty());
        });

        collections.update(cx, |c, cx| {
            c.save_current_request(&request, cx);
        });
        cx.run_until_parked();

        let (col_id, req_id) = request.read_with(cx, |r, _| {
            assert!(!r.is_dirty());
            (
                r.active_collection_id().unwrap().to_string(),
                r.active_request_id().unwrap().to_string(),
            )
        });

        collections.update(cx, |c, cx| {
            let folder_id = c
                .create_folder(&col_id, None, "Auth".to_string(), cx)
                .unwrap();
            let req2 = c
                .create_request(&col_id, Some(&folder_id), "Login".to_string(), cx)
                .unwrap();
            c.rename_node(&col_id, &req2.id, "Sign In".to_string(), cx);
            c.reorder_node_before(&col_id, &folder_id, &req_id, cx);
            let dup = c.duplicate_request(&col_id, &req_id, cx).unwrap();
            assert_eq!(dup.name, "Healthcheck Copy");
        });
        cx.run_until_parked();

        let stored = storage.load_collections().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].items[0].name(), "Auth");
        let auth_folder = match &stored[0].items[0] {
            CollectionNode::Folder(f) => f,
            _ => panic!("expected folder"),
        };
        assert_eq!(auth_folder.items[0].name(), "Sign In");
    }

    #[gpui::test]
    async fn load_populates_collections_from_storage(cx: &mut TestAppContext) {
        let storage = InMemoryStorage::default();
        storage
            .save_collection(&Collection::new("Preloaded"))
            .unwrap();
        cx.set_global(StorageService::new(Arc::new(storage)));

        let collections = cx.new(|_| CollectionsState::new());
        collections.update(cx, |c, cx| c.load(cx));
        cx.run_until_parked();

        collections.read_with(cx, |c, _| {
            assert!(!c.is_loading());
            assert_eq!(c.collections().len(), 1);
            assert_eq!(c.collections()[0].name, "Preloaded");
        });
    }

    #[gpui::test]
    async fn updates_description_and_exports_collection_and_request(cx: &mut TestAppContext) {
        let storage = InMemoryStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage)));
        let dir = tempfile::TempDir::new().unwrap();
        let col_path = dir.path().join("col.json");
        let req_path = dir.path().join("req.json");

        let collections = cx.new(|_| CollectionsState::new());
        let (col_id, req_id) = collections.update(cx, |c, cx| {
            let col_id = c.create_collection("Docs".to_string(), cx);
            c.update_collection_description(&col_id, "# Hello\nWorld".to_string(), cx);
            let req = c
                .create_request(&col_id, None, "Ping".to_string(), cx)
                .unwrap();
            c.export_collection_to_path(&col_id, col_path.clone(), cx);
            c.export_request_to_path(&col_id, &req.id, req_path.clone(), cx);
            (col_id, req.id)
        });
        cx.run_until_parked();

        let exported_col: Collection =
            serde_json::from_str(&std::fs::read_to_string(&col_path).unwrap()).unwrap();
        assert_eq!(exported_col.id, col_id);
        assert_eq!(exported_col.description, "# Hello\nWorld");

        let exported_req: SavedRequest =
            serde_json::from_str(&std::fs::read_to_string(&req_path).unwrap()).unwrap();
        assert_eq!(exported_req.id, req_id);
        assert_eq!(exported_req.name, "Ping");
    }

    #[gpui::test]
    async fn imports_postman_collection_and_persists_to_storage(cx: &mut TestAppContext) {
        let storage = InMemoryStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));

        let collections = cx.new(|_| CollectionsState::new());
        let raw_postman = r#"{
            "info": { "name": "Postman Imported" },
            "item": [{
                "name": "Status",
                "request": { "method": "GET", "url": "https://example.com/status" }
            }]
        }"#;
        let imported_id = collections
            .update(cx, |c, cx| c.import_collection_from_json(raw_postman, cx))
            .unwrap();
        cx.run_until_parked();

        let saved = storage.load_collections().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, imported_id);
        assert_eq!(saved[0].name, "Postman Imported");
    }
}
