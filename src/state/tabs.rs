use gpui::{Context, Entity};
use uuid::Uuid;

use crate::models::collection::{RequestDefinition, SavedRequest};
use crate::models::history::HistoryEntry;
use crate::models::http::HttpMethod;
use crate::state::request::RequestState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind {
    Request,
    Collection { collection_id: String },
    History { entry_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTab {
    pub tab_id: String,
    pub kind: TabKind,
    pub collection_id: Option<String>,
    pub request_id: Option<String>,
    pub name: String,
    pub definition: RequestDefinition,
    pub is_dirty: bool,
    pub is_preview: bool,
}

impl OpenTab {
    pub fn from_saved(collection_id: Option<String>, saved: &SavedRequest) -> Self {
        Self {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::Request,
            collection_id,
            request_id: Some(saved.id.clone()),
            name: saved.name.clone(),
            definition: saved.request.clone(),
            is_dirty: false,
            is_preview: true,
        }
    }

    pub fn from_collection(collection_id: String, name: String) -> Self {
        Self {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::Collection {
                collection_id: collection_id.clone(),
            },
            collection_id: Some(collection_id),
            request_id: None,
            name,
            definition: RequestDefinition::default(),
            is_dirty: false,
            is_preview: true,
        }
    }

    pub fn from_history(entry_id: String, method: HttpMethod, name: String) -> Self {
        Self {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::History { entry_id },
            collection_id: None,
            request_id: None,
            name,
            definition: RequestDefinition {
                method,
                ..RequestDefinition::default()
            },
            is_dirty: false,
            is_preview: true,
        }
    }

    pub fn new_blank_in_collection(collection_id: Option<String>) -> Self {
        Self {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::Request,
            collection_id,
            request_id: None,
            name: "Untitled Request".to_string(),
            definition: RequestDefinition::default(),
            is_dirty: false,
            is_preview: false,
        }
    }
}

pub struct TabsState {
    tabs: Vec<OpenTab>,
    active_tab_id: Option<String>,
}

impl Default for TabsState {
    fn default() -> Self {
        Self::new()
    }
}

impl TabsState {
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_tab_id: None,
        }
    }

    pub fn tabs(&self) -> &[OpenTab] {
        &self.tabs
    }

    pub fn active_tab_id(&self) -> Option<&str> {
        self.active_tab_id.as_deref()
    }

    pub fn active_tab(&self) -> Option<&OpenTab> {
        let active_id = self.active_tab_id.as_deref()?;
        self.tabs.iter().find(|t| t.tab_id == active_id)
    }

    fn snapshot_active(&mut self, request_state: &Entity<RequestState>, cx: &Context<Self>) {
        let Some(active_id) = self.active_tab_id.clone() else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == active_id) else {
            return;
        };
        if tab.kind != TabKind::Request {
            return;
        }
        let req = request_state.read(cx);
        tab.collection_id = req.active_collection_id().map(ToOwned::to_owned);
        tab.request_id = req.active_request_id().map(ToOwned::to_owned);
        tab.name = req.request_name().to_string();
        tab.definition = req.to_definition();
        tab.is_dirty = req.is_dirty();
        if tab.is_dirty {
            tab.is_preview = false;
        }
    }

    fn replace_or_push_preview(&mut self, tab: OpenTab) {
        if let Some(pos) = self.tabs.iter().position(|t| t.is_preview) {
            self.tabs[pos] = tab;
        } else {
            self.tabs.push(tab);
        }
    }

    pub fn sync_from_request_state(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab_id.is_none() {
            return;
        }
        self.snapshot_active(request_state, cx);
        cx.notify();
    }

    pub fn open_saved_request(
        &mut self,
        collection_id: Option<String>,
        saved: &SavedRequest,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| {
                t.kind == TabKind::Request
                    && t.request_id.as_deref() == Some(saved.id.as_str())
            })
            .cloned()
        {
            self.active_tab_id = Some(existing.tab_id.clone());
            request_state.update(cx, |req, cx| req.load_tab_state(&existing, cx));
            cx.notify();
            return;
        }
        let tab = OpenTab::from_saved(collection_id.clone(), saved);
        self.active_tab_id = Some(tab.tab_id.clone());
        self.replace_or_push_preview(tab);
        request_state.update(cx, |req, cx| req.load_saved_request(collection_id, saved, cx));
        cx.notify();
    }

    pub fn open_collection_tab(
        &mut self,
        collection_id: String,
        name: String,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        if let Some(existing) = self.tabs.iter().find(|t| {
            matches!(&t.kind, TabKind::Collection { collection_id: cid } if cid == &collection_id)
        }) {
            self.active_tab_id = Some(existing.tab_id.clone());
            cx.notify();
            return;
        }
        let tab = OpenTab::from_collection(collection_id, name);
        self.active_tab_id = Some(tab.tab_id.clone());
        self.replace_or_push_preview(tab);
        cx.notify();
    }

    pub fn open_history_tab(
        &mut self,
        entry_id: String,
        method: HttpMethod,
        name: String,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        if let Some(existing) = self.tabs.iter().find(|t| {
            matches!(&t.kind, TabKind::History { entry_id: eid } if eid == &entry_id)
        }) {
            self.active_tab_id = Some(existing.tab_id.clone());
            cx.notify();
            return;
        }
        let tab = OpenTab::from_history(entry_id, method, name);
        self.active_tab_id = Some(tab.tab_id.clone());
        self.replace_or_push_preview(tab);
        cx.notify();
    }

    pub fn open_new_tab_in_collection(
        &mut self,
        collection_id: Option<String>,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        let tab = OpenTab::new_blank_in_collection(collection_id.clone());
        self.active_tab_id = Some(tab.tab_id.clone());
        self.tabs.push(tab);
        request_state.update(cx, |req, cx| req.reset_blank_in_collection(collection_id, cx));
        cx.notify();
    }

    #[cfg(test)]
    pub fn open_new_tab(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.open_new_tab_in_collection(None, request_state, cx);
    }

    pub fn ensure_tab_for_current_request(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if let Some(active) = self.active_tab()
            && active.kind == TabKind::Request
        {
            self.snapshot_active(request_state, cx);
            cx.notify();
            return;
        }
        let req = request_state.read(cx);
        let tab = OpenTab {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::Request,
            collection_id: req.active_collection_id().map(ToOwned::to_owned),
            request_id: req.active_request_id().map(ToOwned::to_owned),
            name: req.request_name().to_string(),
            definition: req.to_definition(),
            is_dirty: req.is_dirty(),
            is_preview: false,
        };
        self.active_tab_id = Some(tab.tab_id.clone());
        self.tabs.push(tab);
        cx.notify();
    }

    pub fn open_history_entry(
        &mut self,
        entry: &HistoryEntry,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        let tab = OpenTab {
            tab_id: Uuid::new_v4().to_string(),
            kind: TabKind::Request,
            collection_id: None,
            request_id: None,
            name: entry.summary.request_name.clone(),
            definition: entry.request_definition.clone(),
            is_dirty: true,
            is_preview: false,
        };
        self.active_tab_id = Some(tab.tab_id.clone());
        self.tabs.push(tab);
        request_state.update(cx, |req, cx| req.load_history_entry(entry, cx));
        cx.notify();
    }

    pub fn pin_tab(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id)
            && tab.is_preview
        {
            tab.is_preview = false;
            cx.notify();
        }
    }

    pub fn pin_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(active_id) = self.active_tab_id.clone() {
            self.pin_tab(&active_id, cx);
        }
    }

    pub fn pin_collection_tab(&mut self, collection_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| {
            matches!(&t.kind, TabKind::Collection { collection_id: cid } if cid == collection_id)
        }) && tab.is_preview
        {
            tab.is_preview = false;
            cx.notify();
        }
    }

    pub fn reorder_tab(
        &mut self,
        dragged_tab_id: &str,
        target_tab_id: &str,
        cx: &mut Context<Self>,
    ) {
        if dragged_tab_id == target_tab_id {
            return;
        }
        let Some(from) = self.tabs.iter().position(|t| t.tab_id == dragged_tab_id) else {
            return;
        };
        let Some(to) = self.tabs.iter().position(|t| t.tab_id == target_tab_id) else {
            return;
        };
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        cx.notify();
    }

    pub fn select_tab(
        &mut self,
        tab_id: &str,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab_id.as_deref() == Some(tab_id) {
            return;
        }
        self.snapshot_active(request_state, cx);
        let Some(target) = self.tabs.iter().find(|t| t.tab_id == tab_id).cloned() else {
            return;
        };
        self.active_tab_id = Some(target.tab_id.clone());
        if target.kind == TabKind::Request {
            request_state.update(cx, |req, cx| req.load_tab_state(&target, cx));
        }
        cx.notify();
    }

    pub fn close_tab(
        &mut self,
        tab_id: &str,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self.tabs.iter().position(|t| t.tab_id == tab_id) else {
            return;
        };
        let was_active = self.active_tab_id.as_deref() == Some(tab_id);
        self.tabs.remove(pos);

        if was_active {
            if self.tabs.is_empty() {
                self.active_tab_id = None;
                request_state.update(cx, |req, cx| req.reset_blank(cx));
            } else {
                let next_idx = pos.min(self.tabs.len() - 1);
                let next = self.tabs[next_idx].clone();
                self.active_tab_id = Some(next.tab_id.clone());
                if next.kind == TabKind::Request {
                    request_state.update(cx, |req, cx| req.load_tab_state(&next, cx));
                }
            }
        }
        cx.notify();
    }

    pub fn close_other_tabs(
        &mut self,
        keep_tab_id: &str,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_active(request_state, cx);
        let Some(keep) = self.tabs.iter().find(|t| t.tab_id == keep_tab_id).cloned() else {
            return;
        };
        self.tabs = vec![keep.clone()];
        self.active_tab_id = Some(keep.tab_id.clone());
        if keep.kind == TabKind::Request {
            request_state.update(cx, |req, cx| req.load_tab_state(&keep, cx));
        }
        cx.notify();
    }

    pub fn close_all_tabs(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        self.tabs.clear();
        self.active_tab_id = None;
        request_state.update(cx, |req, cx| req.reset_blank(cx));
        cx.notify();
    }

    pub fn close_active_tab(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if let Some(active_id) = self.active_tab_id.clone() {
            self.close_tab(&active_id, request_state, cx);
        }
    }

    pub fn select_next_tab(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.is_empty() {
            return;
        }
        let current_pos = self
            .active_tab_id
            .as_deref()
            .and_then(|id| self.tabs.iter().position(|t| t.tab_id == id));
        if self.tabs.len() == 1 && current_pos.is_some() {
            return;
        }
        let next_idx = current_pos
            .map(|i| (i + 1) % self.tabs.len())
            .unwrap_or(0);
        let next_id = self.tabs[next_idx].tab_id.clone();
        self.select_tab(&next_id, request_state, cx);
    }

    pub fn select_prev_tab(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.is_empty() {
            return;
        }
        let current_pos = self
            .active_tab_id
            .as_deref()
            .and_then(|id| self.tabs.iter().position(|t| t.tab_id == id));
        if self.tabs.len() == 1 && current_pos.is_some() {
            return;
        }
        let prev_idx = current_pos
            .map(|i| if i == 0 { self.tabs.len() - 1 } else { i - 1 })
            .unwrap_or(0);
        let prev_id = self.tabs[prev_idx].tab_id.clone();
        self.select_tab(&prev_id, request_state, cx);
    }

    pub fn sync_renamed_request(&mut self, request_id: &str, new_name: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.kind == TabKind::Request && t.request_id.as_deref() == Some(request_id))
        {
            tab.name = new_name.to_string();
            cx.notify();
        }
    }

    pub fn sync_renamed_collection(
        &mut self,
        collection_id: &str,
        new_name: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| {
            matches!(&t.kind, TabKind::Collection { collection_id: cid } if cid == collection_id)
        }) {
            tab.name = new_name.to_string();
            cx.notify();
        }
    }

    pub fn detach_deleted_request(&mut self, request_id: &str, cx: &mut Context<Self>) {
        let mut changed = false;
        for tab in &mut self.tabs {
            if tab.kind == TabKind::Request && tab.request_id.as_deref() == Some(request_id) {
                tab.collection_id = None;
                tab.request_id = None;
                tab.is_dirty = true;
                tab.is_preview = false;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub fn sync_moved_requests(
        &mut self,
        request_ids: &[String],
        new_collection_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for tab in &mut self.tabs {
            if tab.kind == TabKind::Request
                && tab
                    .request_id
                    .as_deref()
                    .is_some_and(|rid| request_ids.iter().any(|id| id == rid))
            {
                tab.collection_id = new_collection_id.map(ToOwned::to_owned);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub fn close_deleted_collection(
        &mut self,
        collection_id: &str,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        let target_id = self
            .tabs
            .iter()
            .find(|t| {
                matches!(&t.kind, TabKind::Collection { collection_id: cid } if cid == collection_id)
            })
            .map(|t| t.tab_id.clone());
        if let Some(tab_id) = target_id {
            self.close_tab(&tab_id, request_state, cx);
        }
    }

    pub fn close_deleted_history(
        &mut self,
        entry_id: &str,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        let target_id = self
            .tabs
            .iter()
            .find(|t| matches!(&t.kind, TabKind::History { entry_id: eid } if eid == entry_id))
            .map(|t| t.tab_id.clone());
        if let Some(tab_id) = target_id {
            self.close_tab(&tab_id, request_state, cx);
        }
    }

    #[cfg(test)]
    pub fn close_all_history_tabs(
        &mut self,
        request_state: &Entity<RequestState>,
        cx: &mut Context<Self>,
    ) {
        let active_was_history = self
            .active_tab()
            .is_some_and(|t| matches!(t.kind, TabKind::History { .. }));
        let before = self.tabs.len();
        self.tabs
            .retain(|t| !matches!(t.kind, TabKind::History { .. }));
        if self.tabs.len() == before {
            return;
        }
        if active_was_history {
            if let Some(first) = self.tabs.first().cloned() {
                self.active_tab_id = Some(first.tab_id.clone());
                if first.kind == TabKind::Request {
                    request_state.update(cx, |req, cx| req.load_tab_state(&first, cx));
                }
            } else {
                self.active_tab_id = None;
                request_state.update(cx, |req, cx| req.reset_blank(cx));
            }
        }
        cx.notify();
    }

    pub fn reconcile_request_collections(
        &mut self,
        lookup: impl Fn(&str) -> Option<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for tab in &mut self.tabs {
            if tab.kind == TabKind::Request
                && let Some(rid) = tab.request_id.as_deref()
                && let Some(new_cid) = lookup(rid)
                && tab.collection_id != new_cid
            {
                tab.collection_id = new_cid;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::http::HttpMethod;

    #[gpui::test]
    fn history_tabs_open_deduplicate_and_close(cx: &mut TestAppContext) {
        let tabs = cx.new(|_| TabsState::new());
        let req = cx.new(|_| RequestState::new());

        tabs.update(cx, |t, cx| {
            t.open_history_tab("h1".to_string(), HttpMethod::Get, "Users".to_string(), &req, cx);
            assert_eq!(t.tabs().len(), 1);
            assert_eq!(t.active_tab().unwrap().kind, TabKind::History { entry_id: "h1".to_string() });

            t.open_history_tab("h1".to_string(), HttpMethod::Get, "Users".to_string(), &req, cx);
            assert_eq!(t.tabs().len(), 1);

            t.pin_active_tab(cx);
            t.open_history_tab("h2".to_string(), HttpMethod::Post, "Login".to_string(), &req, cx);
            assert_eq!(t.tabs().len(), 2);

            t.close_deleted_history("h2", &req, cx);
            assert_eq!(t.tabs().len(), 1);

            t.close_all_history_tabs(&req, cx);
            assert!(t.tabs().is_empty());
        });
    }

    #[gpui::test]
    fn tabs_preserve_unsaved_drafts_and_close_all(cx: &mut TestAppContext) {
        let tabs = cx.new(|_| TabsState::new());
        let req = cx.new(|_| RequestState::new());

        let r1 = SavedRequest::new("First");
        let r2 = SavedRequest::new("Second");

        tabs.update(cx, |t, cx| {
            t.open_saved_request(Some("col".to_string()), &r1, &req, cx);
        });
        req.update(cx, |r, cx| {
            r.set_method(HttpMethod::Post, cx);
        });
        tabs.update(cx, |t, cx| {
            t.sync_from_request_state(&req, cx);
            assert!(t.tabs()[0].is_dirty);
            assert!(!t.tabs()[0].is_preview);
            t.open_saved_request(Some("col".to_string()), &r2, &req, cx);
            assert_eq!(t.tabs().len(), 2);
            let first_id = t.tabs()[0].tab_id.clone();
            t.select_tab(&first_id, &req, cx);
        });

        req.read_with(cx, |r, _| {
            assert_eq!(r.method(), HttpMethod::Post);
            assert!(r.is_dirty());
        });

        tabs.update(cx, |t, cx| {
            t.close_all_tabs(&req, cx);
            assert!(t.tabs().is_empty());
            assert!(t.active_tab_id().is_none());
        });
    }

    #[gpui::test]
    fn reorder_tab_moves_tabs_and_preserves_active(cx: &mut TestAppContext) {
        let tabs = cx.new(|_| TabsState::new());
        let req = cx.new(|_| RequestState::new());
        let r1 = SavedRequest::new("One");
        let r2 = SavedRequest::new("Two");
        let r3 = SavedRequest::new("Three");

        let (id1, id2, id3) = tabs.update(cx, |t, cx| {
            t.open_saved_request(Some("c".to_string()), &r1, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(Some("c".to_string()), &r2, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(Some("c".to_string()), &r3, &req, cx);
            t.pin_active_tab(cx);
            (
                t.tabs()[0].tab_id.clone(),
                t.tabs()[1].tab_id.clone(),
                t.tabs()[2].tab_id.clone(),
            )
        });

        tabs.update(cx, |t, cx| {
            t.reorder_tab(&id3, &id1, cx);
            let names: Vec<&str> = t.tabs().iter().map(|tab| tab.name.as_str()).collect();
            assert_eq!(names, vec!["Three", "One", "Two"]);
            assert_eq!(t.active_tab_id(), Some(id3.as_str()));

            t.reorder_tab(&id3, &id2, cx);
            let names: Vec<&str> = t.tabs().iter().map(|tab| tab.name.as_str()).collect();
            assert_eq!(names, vec!["One", "Two", "Three"]);
            assert_eq!(t.active_tab_id(), Some(id3.as_str()));
        });
    }

    #[gpui::test]
    fn cycles_and_closes_active_tab(cx: &mut TestAppContext) {
        let tabs = cx.new(|_| TabsState::new());
        let req = cx.new(|_| RequestState::new());
        let r1 = SavedRequest::new("First");
        let r2 = SavedRequest::new("Second");
        let r3 = SavedRequest::new("Third");

        let (id1, id2, id3) = tabs.update(cx, |t, cx| {
            t.open_saved_request(Some("c".to_string()), &r1, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(Some("c".to_string()), &r2, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(Some("c".to_string()), &r3, &req, cx);
            t.pin_active_tab(cx);
            (
                t.tabs()[0].tab_id.clone(),
                t.tabs()[1].tab_id.clone(),
                t.tabs()[2].tab_id.clone(),
            )
        });

        tabs.update(cx, |t, cx| {
            assert_eq!(t.active_tab_id(), Some(id3.as_str()));
            t.select_next_tab(&req, cx);
            assert_eq!(t.active_tab_id(), Some(id1.as_str()));
            t.select_prev_tab(&req, cx);
            assert_eq!(t.active_tab_id(), Some(id3.as_str()));
            t.select_prev_tab(&req, cx);
            assert_eq!(t.active_tab_id(), Some(id2.as_str()));
            t.close_active_tab(&req, cx);
            assert_eq!(t.tabs().len(), 2);
            assert_eq!(t.active_tab_id(), Some(id3.as_str()));
        });
    }

    #[gpui::test]
    fn preview_tabs_auto_close_until_modified_or_pinned(cx: &mut TestAppContext) {
        let tabs = cx.new(|_| TabsState::new());
        let req = cx.new(|_| RequestState::new());
        let r1 = SavedRequest::new("Alpha");
        let r2 = SavedRequest::new("Beta");

        tabs.update(cx, |t, cx| {
            t.open_saved_request(Some("c1".to_string()), &r1, &req, cx);
            assert_eq!(t.tabs().len(), 1);
            assert!(t.tabs()[0].is_preview);

            t.open_saved_request(Some("c1".to_string()), &r2, &req, cx);
            assert_eq!(t.tabs().len(), 1);
            assert_eq!(t.tabs()[0].name, "Beta");
            assert!(t.tabs()[0].is_preview);

            t.open_collection_tab("c1".to_string(), "Core API".to_string(), &req, cx);
            assert_eq!(t.tabs().len(), 1);
            assert_eq!(t.tabs()[0].name, "Core API");
            assert!(t.tabs()[0].is_preview);

            t.pin_collection_tab("c1", cx);
            assert!(!t.tabs()[0].is_preview);

            t.open_saved_request(Some("c1".to_string()), &r1, &req, cx);
            assert_eq!(t.tabs().len(), 2);
            assert!(!t.tabs()[0].is_preview);
            assert!(t.tabs()[1].is_preview);
        });
    }
}
