use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::auth::AuthConfig;
use crate::models::http::{HttpMethod, KeyValueItem, RequestBody};
use crate::models::script::ScriptConfig;
use crate::models::variable::Variable;

pub const COLLECTION_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    COLLECTION_SCHEMA_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequestDefinition {
    pub method: HttpMethod,
    pub url: String,
    #[serde(default)]
    pub query_params: Vec<KeyValueItem>,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub body: RequestBody,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub scripts: ScriptConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRequest {
    pub id: String,
    pub name: String,
    pub request: RequestDefinition,
}

impl SavedRequest {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            request: RequestDefinition::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub scripts: ScriptConfig,
    #[serde(default)]
    pub items: Vec<CollectionNode>,
}

impl FolderItem {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            auth: AuthConfig::Inherit,
            scripts: ScriptConfig::default(),
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollectionNode {
    Folder(FolderItem),
    Request(SavedRequest),
}

impl CollectionNode {
    pub fn id(&self) -> &str {
        match self {
            Self::Folder(folder) => &folder.id,
            Self::Request(req) => &req.id,
        }
    }

    #[cfg(test)]
    pub fn name(&self) -> &str {
        match self {
            Self::Folder(folder) => &folder.name,
            Self::Request(req) => &req.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnableRequest {
    pub collection_id: String,
    pub collection_name: String,
    pub request: SavedRequest,
    pub folder_path: Vec<String>,
    pub ancestor_auths: Vec<(String, AuthConfig)>,
    pub ancestor_scripts: Vec<ScriptConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub scripts: ScriptConfig,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub items: Vec<CollectionNode>,
}

impl Collection {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            schema_version: COLLECTION_SCHEMA_VERSION,
            name: name.into(),
            description: String::new(),
            auth: AuthConfig::None,
            scripts: ScriptConfig::default(),
            variables: Vec::new(),
            items: Vec::new(),
        }
    }

    pub fn find_folder(&self, folder_id: &str) -> Option<&FolderItem> {
        find_folder_in(&self.items, folder_id)
    }

    pub fn collect_folder_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_folder_ids_in(&self.items, &mut out);
        out
    }

    pub fn collect_runnable_requests(&self, folder_id: Option<&str>) -> Vec<RunnableRequest> {
        let mut out = Vec::new();
        let initial_auths = vec![(format!("Collection: {}", self.name), self.auth.clone())];
        let initial_scripts = vec![self.scripts.clone()];
        match folder_id {
            None => {
                collect_runnable_in_nodes(
                    &self.id,
                    &self.name,
                    &self.items,
                    &mut Vec::new(),
                    &mut initial_auths.clone(),
                    &mut initial_scripts.clone(),
                    &mut out,
                );
            }
            Some(target_id) => {
                let mut path = Vec::new();
                let mut auths = initial_auths;
                let mut scripts = initial_scripts;
                collect_runnable_for_folder(
                    &self.id,
                    &self.name,
                    &self.items,
                    target_id,
                    &mut path,
                    &mut auths,
                    &mut scripts,
                    &mut out,
                );
            }
        }
        out
    }

    pub fn ancestor_auths_for_request(&self, request_id: &str) -> Vec<(String, AuthConfig)> {
        let mut chain = vec![(format!("Collection: {}", self.name), self.auth.clone())];
        if collect_ancestor_auths(&self.items, request_id, &mut chain) {
            chain
        } else {
            Vec::new()
        }
    }

    pub fn ancestor_scripts_for_request(&self, request_id: &str) -> Vec<ScriptConfig> {
        let mut chain = vec![self.scripts.clone()];
        if collect_ancestor_scripts(&self.items, request_id, &mut chain) {
            chain
        } else {
            Vec::new()
        }
    }

    pub fn request_breadcrumb(&self, request_id: &str) -> Vec<String> {
        let mut path = vec![self.name.clone()];
        if collect_request_breadcrumb(&self.items, request_id, &mut path) {
            path
        } else {
            Vec::new()
        }
    }

    pub fn find_request(&self, request_id: &str) -> Option<&SavedRequest> {
        find_request_in(&self.items, request_id)
    }

    pub fn find_request_mut(&mut self, request_id: &str) -> Option<&mut SavedRequest> {
        find_request_mut_in(&mut self.items, request_id)
    }

    pub fn find_folder_mut(&mut self, folder_id: &str) -> Option<&mut FolderItem> {
        find_folder_mut_in(&mut self.items, folder_id)
    }

    pub fn contains_request(&self, request_id: &str) -> bool {
        self.find_request(request_id).is_some()
    }

    pub fn node_contains_request(&self, node_id: &str, request_id: &str) -> bool {
        node_contains_request_in(&self.items, node_id, request_id)
    }

    pub fn add_node(&mut self, parent_folder_id: Option<&str>, node: CollectionNode) -> bool {
        match parent_folder_id {
            None => {
                self.items.push(node);
                true
            }
            Some(folder_id) => {
                if let Some(folder) = self.find_folder_mut(folder_id) {
                    folder.items.push(node);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn rename_node(&mut self, node_id: &str, new_name: String) -> bool {
        rename_node_in(&mut self.items, node_id, new_name)
    }

    pub fn delete_node(&mut self, node_id: &str) -> bool {
        delete_node_in(&mut self.items, node_id)
    }

    pub fn duplicate_request(&mut self, request_id: &str) -> Option<SavedRequest> {
        duplicate_request_in(&mut self.items, request_id)
    }

    pub fn reorder_node_before(&mut self, source_id: &str, target_id: &str) -> bool {
        if source_id == target_id {
            return false;
        }
        if node_contains_id_in(&self.items, source_id, target_id) {
            return false;
        }
        let same_parent_before = same_parent_order(&self.items, source_id, target_id);
        let Some(node) = take_node_in(&mut self.items, source_id) else {
            return false;
        };
        let mut pending = Some(node);
        if insert_node_relative(&mut self.items, target_id, &mut pending, same_parent_before) {
            true
        } else {
            if let Some(leftover) = pending {
                self.items.push(leftover);
            }
            false
        }
    }

    pub fn reorder_node_after(&mut self, source_id: &str, target_id: &str) -> bool {
        if source_id == target_id {
            return false;
        }
        if node_contains_id_in(&self.items, source_id, target_id) {
            return false;
        }
        let Some(node) = take_node_in(&mut self.items, source_id) else {
            return false;
        };
        let mut pending = Some(node);
        if insert_node_relative(&mut self.items, target_id, &mut pending, true) {
            true
        } else {
            if let Some(leftover) = pending {
                self.items.push(leftover);
            }
            false
        }
    }

    pub fn move_node_into_folder(&mut self, source_id: &str, folder_id: &str) -> bool {
        if source_id == folder_id {
            return false;
        }
        if node_contains_id_in(&self.items, source_id, folder_id) {
            return false;
        }
        let Some(node) = take_node_in(&mut self.items, source_id) else {
            return false;
        };
        if let Some(folder) = self.find_folder_mut(folder_id) {
            folder.items.push(node);
            true
        } else {
            self.items.push(node);
            false
        }
    }

    pub fn move_node_to_root(&mut self, source_id: &str) -> bool {
        if self.items.iter().any(|n| n.id() == source_id) {
            return false;
        }
        let Some(node) = take_node_in(&mut self.items, source_id) else {
            return false;
        };
        self.items.push(node);
        true
    }

    pub fn take_node(&mut self, node_id: &str) -> Option<CollectionNode> {
        take_node_in(&mut self.items, node_id)
    }

    pub fn insert_node_at_root(&mut self, node: CollectionNode) {
        self.items.push(node);
    }

    pub fn insert_node_into_folder(&mut self, folder_id: &str, node: CollectionNode) -> bool {
        if let Some(folder) = self.find_folder_mut(folder_id) {
            folder.items.push(node);
            true
        } else {
            false
        }
    }

    pub fn insert_node_before(&mut self, target_id: &str, node: CollectionNode) -> bool {
        let mut pending = Some(node);
        insert_node_relative(&mut self.items, target_id, &mut pending, false)
    }

    pub fn insert_node_after(&mut self, target_id: &str, node: CollectionNode) -> bool {
        let mut pending = Some(node);
        insert_node_relative(&mut self.items, target_id, &mut pending, true)
    }

    pub fn contains_node(&self, node_id: &str) -> bool {
        tree_contains_id(&self.items, node_id)
    }
}

pub fn collect_request_ids(node: &CollectionNode) -> Vec<String> {
    let mut out = Vec::new();
    match node {
        CollectionNode::Request(req) => out.push(req.id.clone()),
        CollectionNode::Folder(folder) => {
            for child in &folder.items {
                out.extend(collect_request_ids(child));
            }
        }
    }
    out
}

fn tree_contains_id(nodes: &[CollectionNode], id: &str) -> bool {
    for node in nodes {
        if node.id() == id {
            return true;
        }
        if let CollectionNode::Folder(folder) = node
            && tree_contains_id(&folder.items, id)
        {
            return true;
        }
    }
    false
}

fn node_contains_id_in(nodes: &[CollectionNode], ancestor_id: &str, target_id: &str) -> bool {
    for node in nodes {
        if node.id() == ancestor_id {
            return match node {
                CollectionNode::Folder(folder) => tree_contains_id(&folder.items, target_id),
                CollectionNode::Request(_) => false,
            };
        }
        if let CollectionNode::Folder(folder) = node
            && node_contains_id_in(&folder.items, ancestor_id, target_id)
        {
            return true;
        }
    }
    false
}

fn same_parent_order(nodes: &[CollectionNode], source_id: &str, target_id: &str) -> bool {
    let s_pos = nodes.iter().position(|n| n.id() == source_id);
    let t_pos = nodes.iter().position(|n| n.id() == target_id);
    if let (Some(s), Some(t)) = (s_pos, t_pos) {
        return s < t;
    }
    for node in nodes {
        if let CollectionNode::Folder(folder) = node
            && same_parent_order(&folder.items, source_id, target_id)
        {
            return true;
        }
    }
    false
}

fn take_node_in(nodes: &mut Vec<CollectionNode>, id: &str) -> Option<CollectionNode> {
    if let Some(pos) = nodes.iter().position(|n| n.id() == id) {
        return Some(nodes.remove(pos));
    }
    for node in nodes {
        if let CollectionNode::Folder(folder) = node
            && let Some(found) = take_node_in(&mut folder.items, id)
        {
            return Some(found);
        }
    }
    None
}

fn insert_node_relative(
    nodes: &mut Vec<CollectionNode>,
    target_id: &str,
    pending: &mut Option<CollectionNode>,
    insert_after: bool,
) -> bool {
    if let Some(pos) = nodes.iter().position(|n| n.id() == target_id) {
        if let Some(item) = pending.take() {
            let idx = if insert_after { pos + 1 } else { pos };
            nodes.insert(idx, item);
            return true;
        }
        return false;
    }
    for node in nodes {
        if let CollectionNode::Folder(folder) = node
            && insert_node_relative(&mut folder.items, target_id, pending, insert_after)
        {
            return true;
        }
    }
    false
}

fn collect_ancestor_auths(
    nodes: &[CollectionNode],
    request_id: &str,
    chain: &mut Vec<(String, AuthConfig)>,
) -> bool {
    for node in nodes {
        match node {
            CollectionNode::Request(req) if req.id == request_id => return true,
            CollectionNode::Folder(folder) => {
                chain.push((format!("Folder: {}", folder.name), folder.auth.clone()));
                if collect_ancestor_auths(&folder.items, request_id, chain) {
                    return true;
                }
                chain.pop();
            }
            CollectionNode::Request(_) => {}
        }
    }
    false
}

fn find_request_in<'a>(nodes: &'a [CollectionNode], request_id: &str) -> Option<&'a SavedRequest> {
    for node in nodes {
        match node {
            CollectionNode::Request(req) if req.id == request_id => return Some(req),
            CollectionNode::Folder(folder) => {
                if let Some(found) = find_request_in(&folder.items, request_id) {
                    return Some(found);
                }
            }
            CollectionNode::Request(_) => {}
        }
    }
    None
}

fn find_request_mut_in<'a>(
    nodes: &'a mut [CollectionNode],
    request_id: &str,
) -> Option<&'a mut SavedRequest> {
    for node in nodes {
        match node {
            CollectionNode::Request(req) if req.id == request_id => return Some(req),
            CollectionNode::Folder(folder) => {
                if let Some(found) = find_request_mut_in(&mut folder.items, request_id) {
                    return Some(found);
                }
            }
            CollectionNode::Request(_) => {}
        }
    }
    None
}

fn collect_request_breadcrumb(
    nodes: &[CollectionNode],
    request_id: &str,
    path: &mut Vec<String>,
) -> bool {
    for node in nodes {
        match node {
            CollectionNode::Request(req) if req.id == request_id => {
                path.push(req.name.clone());
                return true;
            }
            CollectionNode::Folder(folder) => {
                path.push(folder.name.clone());
                if collect_request_breadcrumb(&folder.items, request_id, path) {
                    return true;
                }
                path.pop();
            }
            CollectionNode::Request(_) => {}
        }
    }
    false
}

fn collect_folder_ids_in(nodes: &[CollectionNode], out: &mut Vec<String>) {
    for node in nodes {
        if let CollectionNode::Folder(folder) = node {
            out.push(folder.id.clone());
            collect_folder_ids_in(&folder.items, out);
        }
    }
}

fn find_folder_in<'a>(nodes: &'a [CollectionNode], folder_id: &str) -> Option<&'a FolderItem> {
    for node in nodes {
        if let CollectionNode::Folder(folder) = node {
            if folder.id == folder_id {
                return Some(folder);
            }
            if let Some(found) = find_folder_in(&folder.items, folder_id) {
                return Some(found);
            }
        }
    }
    None
}

fn collect_runnable_in_nodes(
    collection_id: &str,
    collection_name: &str,
    nodes: &[CollectionNode],
    folder_path: &mut Vec<String>,
    ancestor_auths: &mut Vec<(String, AuthConfig)>,
    ancestor_scripts: &mut Vec<ScriptConfig>,
    out: &mut Vec<RunnableRequest>,
) {
    for node in nodes {
        match node {
            CollectionNode::Request(req) => {
                out.push(RunnableRequest {
                    collection_id: collection_id.to_string(),
                    collection_name: collection_name.to_string(),
                    request: req.clone(),
                    folder_path: folder_path.clone(),
                    ancestor_auths: ancestor_auths.clone(),
                    ancestor_scripts: ancestor_scripts.clone(),
                });
            }
            CollectionNode::Folder(folder) => {
                folder_path.push(folder.name.clone());
                ancestor_auths.push((format!("Folder: {}", folder.name), folder.auth.clone()));
                ancestor_scripts.push(folder.scripts.clone());
                collect_runnable_in_nodes(
                    collection_id,
                    collection_name,
                    &folder.items,
                    folder_path,
                    ancestor_auths,
                    ancestor_scripts,
                    out,
                );
                ancestor_scripts.pop();
                ancestor_auths.pop();
                folder_path.pop();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_runnable_for_folder(
    collection_id: &str,
    collection_name: &str,
    nodes: &[CollectionNode],
    target_folder_id: &str,
    folder_path: &mut Vec<String>,
    ancestor_auths: &mut Vec<(String, AuthConfig)>,
    ancestor_scripts: &mut Vec<ScriptConfig>,
    out: &mut Vec<RunnableRequest>,
) -> bool {
    for node in nodes {
        if let CollectionNode::Folder(folder) = node {
            folder_path.push(folder.name.clone());
            ancestor_auths.push((format!("Folder: {}", folder.name), folder.auth.clone()));
            ancestor_scripts.push(folder.scripts.clone());
            if folder.id == target_folder_id {
                collect_runnable_in_nodes(
                    collection_id,
                    collection_name,
                    &folder.items,
                    folder_path,
                    ancestor_auths,
                    ancestor_scripts,
                    out,
                );
                ancestor_scripts.pop();
                ancestor_auths.pop();
                folder_path.pop();
                return true;
            }
            if collect_runnable_for_folder(
                collection_id,
                collection_name,
                &folder.items,
                target_folder_id,
                folder_path,
                ancestor_auths,
                ancestor_scripts,
                out,
            ) {
                ancestor_scripts.pop();
                ancestor_auths.pop();
                folder_path.pop();
                return true;
            }
            ancestor_scripts.pop();
            ancestor_auths.pop();
            folder_path.pop();
        }
    }
    false
}

fn collect_ancestor_scripts(
    nodes: &[CollectionNode],
    request_id: &str,
    chain: &mut Vec<ScriptConfig>,
) -> bool {
    for node in nodes {
        match node {
            CollectionNode::Request(req) if req.id == request_id => return true,
            CollectionNode::Folder(folder) => {
                chain.push(folder.scripts.clone());
                if collect_ancestor_scripts(&folder.items, request_id, chain) {
                    return true;
                }
                chain.pop();
            }
            CollectionNode::Request(_) => {}
        }
    }
    false
}

fn find_folder_mut_in<'a>(
    nodes: &'a mut [CollectionNode],
    folder_id: &str,
) -> Option<&'a mut FolderItem> {
    for node in nodes {
        if let CollectionNode::Folder(folder) = node {
            if folder.id == folder_id {
                return Some(folder);
            }
            if let Some(found) = find_folder_mut_in(&mut folder.items, folder_id) {
                return Some(found);
            }
        }
    }
    None
}

fn node_contains_request_in(nodes: &[CollectionNode], node_id: &str, request_id: &str) -> bool {
    for node in nodes {
        if node.id() == node_id {
            return match node {
                CollectionNode::Request(req) => req.id == request_id,
                CollectionNode::Folder(folder) => {
                    find_request_in(&folder.items, request_id).is_some()
                }
            };
        }
        if let CollectionNode::Folder(folder) = node
            && node_contains_request_in(&folder.items, node_id, request_id)
        {
            return true;
        }
    }
    false
}

fn rename_node_in(nodes: &mut [CollectionNode], node_id: &str, new_name: String) -> bool {
    for node in nodes {
        match node {
            CollectionNode::Folder(folder) if folder.id == node_id => {
                folder.name = new_name;
                return true;
            }
            CollectionNode::Request(req) if req.id == node_id => {
                req.name = new_name;
                return true;
            }
            CollectionNode::Folder(folder) => {
                if rename_node_in(&mut folder.items, node_id, new_name.clone()) {
                    return true;
                }
            }
            CollectionNode::Request(_) => {}
        }
    }
    false
}

fn delete_node_in(nodes: &mut Vec<CollectionNode>, node_id: &str) -> bool {
    if let Some(pos) = nodes.iter().position(|node| node.id() == node_id) {
        nodes.remove(pos);
        return true;
    }
    for node in nodes {
        if let CollectionNode::Folder(folder) = node
            && delete_node_in(&mut folder.items, node_id)
        {
            return true;
        }
    }
    false
}

fn duplicate_request_in(
    nodes: &mut Vec<CollectionNode>,
    request_id: &str,
) -> Option<SavedRequest> {
    if let Some(pos) = nodes
        .iter()
        .position(|node| matches!(node, CollectionNode::Request(req) if req.id == request_id))
    {
        if let CollectionNode::Request(original) = &nodes[pos] {
            let copy = SavedRequest {
                id: Uuid::new_v4().to_string(),
                name: format!("{} Copy", original.name),
                request: original.request.clone(),
            };
            nodes.insert(pos + 1, CollectionNode::Request(copy.clone()));
            return Some(copy);
        }
    }
    for node in nodes {
        if let CollectionNode::Folder(folder) = node
            && let Some(copy) = duplicate_request_in(&mut folder.items, request_id)
        {
            return Some(copy);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_tree_operations_work_recursively() {
        let mut col = Collection::new("API");
        let folder = FolderItem::new("Users");
        let folder_id = folder.id.clone();
        assert!(col.add_node(None, CollectionNode::Folder(folder)));

        let mut req1 = SavedRequest::new("List Users");
        req1.request.url = "https://example.com/users".to_string();
        let req1_id = req1.id.clone();
        assert!(col.add_node(Some(&folder_id), CollectionNode::Request(req1)));

        let req2 = SavedRequest::new("Create User");
        let req2_id = req2.id.clone();
        assert!(col.add_node(Some(&folder_id), CollectionNode::Request(req2)));

        assert!(col.node_contains_request(&folder_id, &req1_id));
        assert!(col.rename_node(&req1_id, "Get All Users".to_string()));
        assert_eq!(col.find_request(&req1_id).unwrap().name, "Get All Users");

        let dup = col.duplicate_request(&req1_id).unwrap();
        assert_ne!(dup.id, req1_id);
        assert_eq!(dup.name, "Get All Users Copy");

        assert!(col.delete_node(&req2_id));
        assert!(!col.contains_request(&req2_id));
    }

    #[test]
    fn collection_json_round_trip_preserves_structure() {
        let mut col = Collection::new("Demo");
        col.description = "# Overview\n\nSome docs".to_string();
        let req = SavedRequest::new("Health");
        col.add_node(None, CollectionNode::Request(req));

        let json = serde_json::to_string_pretty(&col).unwrap();
        let decoded: Collection = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, col);
    }

    #[test]
    fn drag_and_drop_reorder_and_relocation_work_safely() {
        let mut col = Collection::new("DnD");
        let r1 = SavedRequest::new("One");
        let r2 = SavedRequest::new("Two");
        let r3 = SavedRequest::new("Three");
        let folder = FolderItem::new("Group");
        let (r1_id, r2_id, r3_id, f_id) = (
            r1.id.clone(),
            r2.id.clone(),
            r3.id.clone(),
            folder.id.clone(),
        );
        col.add_node(None, CollectionNode::Request(r1));
        col.add_node(None, CollectionNode::Request(r2));
        col.add_node(None, CollectionNode::Request(r3));
        col.add_node(None, CollectionNode::Folder(folder));

        assert!(col.reorder_node_before(&r1_id, &r3_id));
        assert_eq!(col.items[0].id(), r2_id);
        assert_eq!(col.items[1].id(), r3_id);
        assert_eq!(col.items[2].id(), r1_id);

        assert!(col.reorder_node_before(&r1_id, &r2_id));
        assert_eq!(col.items[0].id(), r1_id);

        assert!(col.move_node_into_folder(&r1_id, &f_id));
        assert!(col.node_contains_request(&f_id, &r1_id));
        assert!(!col.move_node_into_folder(&f_id, &f_id));

        assert!(col.move_node_to_root(&r1_id));
        assert_eq!(col.items.last().unwrap().id(), r1_id);

        assert!(col.reorder_node_after(&r1_id, &f_id));
        let f_pos = col.items.iter().position(|n| n.id() == f_id).unwrap();
        assert_eq!(col.items[f_pos + 1].id(), r1_id);
        assert!(!col.node_contains_request(&f_id, &r1_id));
    }

    #[test]
    fn ancestor_auths_collects_collection_and_folder_chain() {
        let mut col = Collection::new("API");
        col.auth = AuthConfig::Bearer {
            token: "{{col_token}}".to_string(),
        };
        let mut folder = FolderItem::new("Admin");
        folder.auth = AuthConfig::Bearer {
            token: "admin-tok".to_string(),
        };
        let req = SavedRequest::new("Delete User");
        let req_id = req.id.clone();
        folder.items.push(CollectionNode::Request(req));
        col.items.push(CollectionNode::Folder(folder));

        let chain = col.ancestor_auths_for_request(&req_id);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0].0, "Collection: API");
        assert_eq!(chain[1].0, "Folder: Admin");
        assert_eq!(
            chain[1].1,
            AuthConfig::Bearer {
                token: "admin-tok".to_string()
            }
        );
    }

    #[test]
    fn collect_runnable_requests_preserves_order_and_auths() {
        let mut col = Collection::new("Shop");
        col.auth = AuthConfig::Bearer {
            token: "col-tok".to_string(),
        };
        let r_root = SavedRequest::new("Root Ping");
        let mut f_auth = FolderItem::new("Auth");
        f_auth.auth = AuthConfig::Bearer {
            token: "auth-tok".to_string(),
        };
        let f_auth_id = f_auth.id.clone();
        let r_login = SavedRequest::new("Login");
        let mut f_sub = FolderItem::new("Profile");
        let r_me = SavedRequest::new("Me");
        f_sub.items.push(CollectionNode::Request(r_me));
        f_auth.items.push(CollectionNode::Request(r_login));
        f_auth.items.push(CollectionNode::Folder(f_sub));
        col.items.push(CollectionNode::Request(r_root));
        col.items.push(CollectionNode::Folder(f_auth));

        let all = col.collect_runnable_requests(None);
        let all_names: Vec<&str> = all.iter().map(|r| r.request.name.as_str()).collect();
        assert_eq!(all_names, vec!["Root Ping", "Login", "Me"]);
        assert!(all[0].folder_path.is_empty());
        assert_eq!(all[2].folder_path, vec!["Auth", "Profile"]);
        assert_eq!(all[2].ancestor_auths.len(), 3);

        let folder_only = col.collect_runnable_requests(Some(&f_auth_id));
        let folder_names: Vec<&str> = folder_only.iter().map(|r| r.request.name.as_str()).collect();
        assert_eq!(folder_names, vec!["Login", "Me"]);
        assert_eq!(folder_only[0].folder_path, vec!["Auth"]);
        assert_eq!(folder_only[1].ancestor_auths.len(), 3);
    }

    #[test]
    fn request_breadcrumb_returns_collection_folder_and_request_names() {
        let mut col = Collection::new("Shop");
        let root_req = SavedRequest::new("Ping");
        let root_id = root_req.id.clone();
        let mut f_auth = FolderItem::new("Auth");
        let mut f_sub = FolderItem::new("Tokens");
        let nested_req = SavedRequest::new("Refresh");
        let nested_id = nested_req.id.clone();
        f_sub.items.push(CollectionNode::Request(nested_req));
        f_auth.items.push(CollectionNode::Folder(f_sub));
        col.items.push(CollectionNode::Request(root_req));
        col.items.push(CollectionNode::Folder(f_auth));

        assert_eq!(col.request_breadcrumb(&root_id), vec!["Shop", "Ping"]);
        assert_eq!(
            col.request_breadcrumb(&nested_id),
            vec!["Shop", "Auth", "Tokens", "Refresh"]
        );
        assert!(col.request_breadcrumb("missing-id").is_empty());
    }

    #[test]
    fn moves_node_between_collections() {
        let mut src = Collection::new("Source");
        let mut dst = Collection::new("Dest");
        let mut f_dst = FolderItem::new("TargetFolder");
        let f_dst_id = f_dst.id.clone();
        let r_dst = SavedRequest::new("Existing");
        let r_dst_id = r_dst.id.clone();
        f_dst.items.push(CollectionNode::Request(r_dst));
        dst.items.push(CollectionNode::Folder(f_dst));

        let r1 = SavedRequest::new("MoveRoot");
        let r1_id = r1.id.clone();
        let r2 = SavedRequest::new("MoveFolder");
        let r2_id = r2.id.clone();
        let r3 = SavedRequest::new("MoveBefore");
        let r3_id = r3.id.clone();
        src.items.push(CollectionNode::Request(r1));
        src.items.push(CollectionNode::Request(r2));
        src.items.push(CollectionNode::Request(r3));

        let n1 = src.take_node(&r1_id).unwrap();
        assert_eq!(collect_request_ids(&n1), vec![r1_id.clone()]);
        dst.insert_node_at_root(n1);
        assert!(dst.contains_request(&r1_id));
        assert!(!src.contains_request(&r1_id));

        let n2 = src.take_node(&r2_id).unwrap();
        assert!(dst.insert_node_into_folder(&f_dst_id, n2));
        assert_eq!(
            dst.request_breadcrumb(&r2_id),
            vec!["Dest", "TargetFolder", "MoveFolder"]
        );

        let n3 = src.take_node(&r3_id).unwrap();
        assert!(dst.insert_node_before(&r_dst_id, n3));
        assert!(dst.contains_request(&r3_id));
        assert!(src.items.is_empty());
    }
}
