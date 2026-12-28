use std::collections::HashSet;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, Focusable, MouseButton,
    MouseDownEvent, Pixels, Point, Render, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::method_badge::MethodBadge;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::collection::{Collection, CollectionNode, FolderItem, SavedRequest};
use crate::models::history::{HistorySummary, format_timestamp_utc};
use crate::models::http::HttpMethod;
use crate::state::collections::CollectionsState;
use crate::state::history::HistoryState;
use crate::state::request::RequestState;
use crate::views::text_input::{TextInputEvent, TextInputView};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarSection {
    Collections,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarContextTarget {
    Collection {
        collection_id: String,
        name: String,
    },
    Folder {
        collection_id: String,
        folder_id: String,
        name: String,
    },
    Request {
        collection_id: Option<String>,
        request_id: String,
        name: String,
    },
    HistoryEntry {
        id: String,
    },
}

#[derive(Debug, Clone)]
pub enum SidebarEvent {
    OpenCollectionOverview(String),
    OpenSavedRequest {
        collection_id: Option<String>,
        request: SavedRequest,
        pin: bool,
        focus_url: bool,
    },
    SelectHistoryEntry(String),
    PromptImportCollection,
    RenamedRequest {
        request_id: String,
        new_name: String,
    },
    RenamedCollection {
        collection_id: String,
        new_name: String,
    },
    DeletedRequest {
        request_id: String,
    },
    DeletedCollection {
        collection_id: String,
    },
    MovedRequestsToCollection {
        request_ids: Vec<String>,
        new_collection_id: Option<String>,
    },
    OpenContextMenu {
        position: Point<Pixels>,
        target: SidebarContextTarget,
    },
}

fn history_matches_query(item: &HistorySummary, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    item.url.to_lowercase().contains(query_lower)
        || item.request_name.to_lowercase().contains(query_lower)
        || item.method.as_str().to_lowercase().contains(query_lower)
        || item
            .status
            .is_some_and(|code| code.to_string().contains(query_lower))
}

fn node_matches_query(node: &CollectionNode, query_lower: &str) -> bool {
    match node {
        CollectionNode::Request(req) => req.name.to_lowercase().contains(query_lower),
        CollectionNode::Folder(folder) => folder
            .items
            .iter()
            .any(|child| node_matches_query(child, query_lower)),
    }
}

fn collection_matches_query(col: &Collection, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    col.items
        .iter()
        .any(|node| node_matches_query(node, query_lower))
}

fn collect_matching_requests_in_nodes(
    nodes: &[CollectionNode],
    query_lower: &str,
    out: &mut Vec<SavedRequest>,
) {
    for node in nodes {
        match node {
            CollectionNode::Request(req) => {
                if query_lower.is_empty() || req.name.to_lowercase().contains(query_lower) {
                    out.push(req.clone());
                }
            }
            CollectionNode::Folder(folder) => {
                collect_matching_requests_in_nodes(&folder.items, query_lower, out);
            }
        }
    }
}

fn matching_requests(
    collections: &[Collection],
    root_requests: &[SavedRequest],
    query_lower: &str,
) -> Vec<(Option<String>, SavedRequest)> {
    let mut out = Vec::new();
    for req in root_requests {
        if query_lower.is_empty() || req.name.to_lowercase().contains(query_lower) {
            out.push((None, req.clone()));
        }
    }
    for col in collections {
        let mut items = Vec::new();
        collect_matching_requests_in_nodes(&col.items, query_lower, &mut items);
        for req in items {
            out.push((Some(col.id.clone()), req));
        }
    }
    out
}

fn matching_history_ids(entries: &[HistorySummary], query_lower: &str) -> Vec<String> {
    entries
        .iter()
        .filter(|item| history_matches_query(item, query_lower))
        .map(|item| item.id.clone())
        .collect()
}

#[derive(Clone)]
struct DraggedTreeNode {
    collection_id: Option<String>,
    node_id: String,
    label: SharedString,
    method: Option<HttpMethod>,
    position: Point<Pixels>,
}

impl DraggedTreeNode {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedTreeNode {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut chip = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .bg(theme::bg_elevated())
            .border_1()
            .border_color(theme::accent_postman())
            .shadow_md()
            .text_xs()
            .text_color(theme::text_primary());
        if let Some(method) = self.method {
            chip = chip.child(MethodBadge::new(method).compact());
        }
        chip = chip.child(self.label.clone());

        div()
            .pl(self.position.x + px(8.0))
            .pt(self.position.y + px(8.0))
            .child(chip)
    }
}

#[derive(Clone)]
struct DraggedCollection {
    collection_id: String,
    name: SharedString,
    position: Point<Pixels>,
}

impl DraggedCollection {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedCollection {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.position.x + px(8.0))
            .pt(self.position.y + px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::accent_postman())
                    .shadow_md()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_primary())
                    .child(self.name.clone()),
            )
    }
}

struct RenameTarget {
    collection_id: Option<String>,
    node_id: Option<String>,
    input: Entity<TextInputView>,
    _sub: Subscription,
}

pub struct SidebarView {
    collections_state: Entity<CollectionsState>,
    history_state: Entity<HistoryState>,
    request_state: Entity<RequestState>,
    section: SidebarSection,
    search_input: Entity<TextInputView>,
    search_query: String,
    search_selected_index: usize,
    collapsed_ids: HashSet<String>,
    clear_history_hovered: bool,
    renaming: Option<RenameTarget>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SidebarEvent> for SidebarView {}

impl SidebarView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        history_state: Entity<HistoryState>,
        request_state: Entity<RequestState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Search (Ctrl+F)", cx);
            input.enable_navigation_events(cx);
            input
        });
        let col_obs = cx.observe(&collections_state, |_, _, cx| cx.notify());
        let hist_obs = cx.observe(&history_state, |_, _, cx| cx.notify());
        let req_obs = cx.observe(&request_state, |_, _, cx| cx.notify());
        let search_obs = cx.observe(&search_input, |_, _, cx| cx.notify());
        let search_sub = cx.subscribe(&search_input, |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                this.search_query = value.clone();
                this.search_selected_index = 0;
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                this.open_selected_search_match(cx);
            }
            TextInputEvent::NavigateNext => {
                this.step_search_selection(1, cx);
            }
            TextInputEvent::NavigatePrev => {
                this.step_search_selection(-1, cx);
            }
            _ => {}
        });
        Self {
            collections_state,
            history_state,
            request_state,
            section: SidebarSection::Collections,
            search_input,
            search_query: String::new(),
            search_selected_index: 0,
            collapsed_ids: HashSet::new(),
            clear_history_hovered: false,
            renaming: None,
            _subscriptions: vec![col_obs, hist_obs, req_obs, search_obs, search_sub],
        }
    }

    pub fn step_search_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let query_lower = self.search_query.trim().to_lowercase();
        let count = match self.section {
            SidebarSection::Collections => {
                let cols = self.collections_state.read(cx);
                matching_requests(cols.collections(), cols.root_requests(), &query_lower).len()
            }
            SidebarSection::History => {
                matching_history_ids(self.history_state.read(cx).entries(), &query_lower).len()
            }
        };
        if count == 0 {
            return;
        }
        let current = self.search_selected_index % count;
        self.search_selected_index = if delta > 0 {
            (current + 1) % count
        } else if current == 0 {
            count - 1
        } else {
            current - 1
        };
        cx.notify();
    }

    pub fn open_selected_search_match(&mut self, cx: &mut Context<Self>) {
        let query_lower = self.search_query.trim().to_lowercase();
        match self.section {
            SidebarSection::Collections => {
                let matches = {
                    let cols = self.collections_state.read(cx);
                    matching_requests(cols.collections(), cols.root_requests(), &query_lower)
                };
                if !matches.is_empty() {
                    let idx = self.search_selected_index.min(matches.len() - 1);
                    let (col_id, saved) = matches[idx].clone();
                    self.open_request(col_id, saved, false, true, cx);
                }
            }
            SidebarSection::History => {
                let matches =
                    matching_history_ids(self.history_state.read(cx).entries(), &query_lower);
                if !matches.is_empty() {
                    let idx = self.search_selected_index.min(matches.len() - 1);
                    cx.emit(SidebarEvent::SelectHistoryEntry(matches[idx].clone()));
                }
            }
        }
    }

    #[cfg(test)]
    pub fn open_first_search_match(&mut self, cx: &mut Context<Self>) {
        self.open_selected_search_match(cx);
    }

    #[cfg(test)]
    pub fn search_input(&self) -> &Entity<TextInputView> {
        &self.search_input
    }

    pub fn is_search_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn set_section(&mut self, index: usize, cx: &mut Context<Self>) {
        let next = if index == 0 {
            SidebarSection::Collections
        } else {
            SidebarSection::History
        };
        if self.section != next {
            self.section = next;
            self.search_selected_index = 0;
            cx.notify();
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |input, cx| {
            input.select_all_text(window, cx);
        });
        self.search_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_query.clear();
        self.search_selected_index = 0;
        self.search_input
            .update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    pub fn is_renaming_any(&self) -> bool {
        self.renaming.is_some()
    }

    pub fn toggle_collapse(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.collapsed_ids.remove(&id) {
            self.collapsed_ids.insert(id);
        }
        cx.notify();
    }

    pub fn has_folders(&self, collection_id: &str, cx: &App) -> bool {
        self.collections_state
            .read(cx)
            .collection(collection_id)
            .is_some_and(|c| !c.collect_folder_ids().is_empty())
    }

    pub fn has_any_expanded_folder(&self, collection_id: &str, cx: &App) -> bool {
        self.collections_state
            .read(cx)
            .collection(collection_id)
            .is_some_and(|c| {
                c.collect_folder_ids()
                    .iter()
                    .any(|id| !self.collapsed_ids.contains(id))
            })
    }

    pub fn set_all_folders_collapsed(
        &mut self,
        collection_id: &str,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(folder_ids) = self
            .collections_state
            .read(cx)
            .collection(collection_id)
            .map(|c| c.collect_folder_ids())
        else {
            return;
        };
        if collapsed {
            for id in folder_ids {
                self.collapsed_ids.insert(id);
            }
        } else {
            self.collapsed_ids.remove(collection_id);
            for id in folder_ids {
                self.collapsed_ids.remove(&id);
            }
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn is_collapsed(&self, id: &str) -> bool {
        self.collapsed_ids.contains(id)
    }

    pub fn start_rename_target(
        &mut self,
        collection_id: Option<String>,
        node_id: Option<String>,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Name", cx);
            input.set_text(current_name, cx);
            input
        });
        input.update(cx, |i, cx| i.select_all_text(window, cx));
        let sub = cx.subscribe(&input, |this, _, event, cx| {
            if let TextInputEvent::Submitted(value) = event {
                let value = value.clone();
                this.commit_rename(value, cx);
            }
        });
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.renaming = Some(RenameTarget {
            collection_id,
            node_id,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    pub fn start_rename_active_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (col_id, req_id, name) = {
            let req = self.request_state.read(cx);
            (
                req.active_collection_id().map(ToOwned::to_owned),
                req.active_request_id().map(ToOwned::to_owned),
                req.request_name().to_string(),
            )
        };
        if let Some(req_id) = req_id {
            self.start_rename_target(col_id, Some(req_id), name, window, cx);
        }
    }

    fn commit_rename(&mut self, new_name: String, cx: &mut Context<Self>) {
        let Some(target) = self.renaming.take() else {
            return;
        };
        let trimmed = new_name.trim().to_string();
        if !trimmed.is_empty() {
            match (target.collection_id, target.node_id) {
                (Some(col_id), None) => {
                    self.collections_state.update(cx, |cols, cx| {
                        cols.rename_collection(&col_id, trimmed.clone(), cx);
                    });
                    cx.emit(SidebarEvent::RenamedCollection {
                        collection_id: col_id,
                        new_name: trimmed,
                    });
                }
                (Some(col_id), Some(node_id)) => {
                    let active_req = self
                        .request_state
                        .read(cx)
                        .active_request_id()
                        .map(ToOwned::to_owned);
                    self.collections_state.update(cx, |cols, cx| {
                        cols.rename_node(&col_id, &node_id, trimmed.clone(), cx);
                    });
                    if active_req.as_deref() == Some(node_id.as_str()) {
                        self.request_state.update(cx, |req, cx| {
                            req.sync_active_request_name(trimmed.clone(), cx);
                        });
                    }
                    cx.emit(SidebarEvent::RenamedRequest {
                        request_id: node_id,
                        new_name: trimmed,
                    });
                }
                (None, Some(node_id)) => {
                    let active_req = self
                        .request_state
                        .read(cx)
                        .active_request_id()
                        .map(ToOwned::to_owned);
                    self.collections_state.update(cx, |cols, cx| {
                        cols.rename_root_request(&node_id, trimmed.clone(), cx);
                    });
                    if active_req.as_deref() == Some(node_id.as_str()) {
                        self.request_state.update(cx, |req, cx| {
                            req.sync_active_request_name(trimmed.clone(), cx);
                        });
                    }
                    cx.emit(SidebarEvent::RenamedRequest {
                        request_id: node_id,
                        new_name: trimmed,
                    });
                }
                (None, None) => {}
            }
        }
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            cx.notify();
        }
    }

    fn is_renaming(&self, collection_id: Option<&str>, node_id: Option<&str>) -> bool {
        self.renaming.as_ref().is_some_and(|t| {
            t.collection_id.as_deref() == collection_id && t.node_id.as_deref() == node_id
        })
    }

    fn open_request(
        &mut self,
        collection_id: Option<String>,
        saved: SavedRequest,
        pin: bool,
        focus_url: bool,
        cx: &mut Context<Self>,
    ) {
        cx.emit(SidebarEvent::OpenSavedRequest {
            collection_id,
            request: saved,
            pin,
            focus_url,
        });
    }

    pub fn create_folder_and_rename(
        &mut self,
        collection_id: String,
        parent_folder_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(folder_id) = &parent_folder_id {
            self.collapsed_ids.remove(folder_id);
        }
        self.collapsed_ids.remove(&collection_id);
        let created = self.collections_state.update(cx, |cols, cx| {
            cols.create_folder(
                &collection_id,
                parent_folder_id.as_deref(),
                "New Folder".to_string(),
                cx,
            )
        });
        if let Some(folder_id) = created {
            self.start_rename_target(
                Some(collection_id),
                Some(folder_id),
                "New Folder".to_string(),
                window,
                cx,
            );
        }
    }

    pub fn create_and_open_request(
        &mut self,
        collection_id: String,
        parent_folder_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(folder_id) = &parent_folder_id {
            self.collapsed_ids.remove(folder_id);
        }
        self.collapsed_ids.remove(&collection_id);
        let created = self.collections_state.update(cx, |cols, cx| {
            cols.create_request(
                &collection_id,
                parent_folder_id.as_deref(),
                "New Request".to_string(),
                cx,
            )
        });
        if let Some(saved) = created {
            self.open_request(Some(collection_id), saved, false, false, cx);
        }
    }

    pub fn duplicate_and_open_request(
        &mut self,
        collection_id: Option<String>,
        request_id: String,
        cx: &mut Context<Self>,
    ) {
        let copy = self.collections_state.update(cx, |cols, cx| match &collection_id {
            Some(cid) => cols.duplicate_request(cid, &request_id, cx),
            None => cols.duplicate_root_request(&request_id, cx),
        });
        if let Some(saved) = copy {
            self.open_request(collection_id, saved, false, false, cx);
        }
    }

    pub fn delete_collection_item(&mut self, collection_id: String, cx: &mut Context<Self>) {
        let active_req = self
            .request_state
            .read(cx)
            .active_request_id()
            .map(ToOwned::to_owned);
        let should_clear = active_req.as_ref().is_some_and(|req_id| {
            self.collections_state
                .read(cx)
                .collection_contains_request(&collection_id, req_id)
        });
        self.collections_state.update(cx, |cols, cx| {
            cols.delete_collection(&collection_id, cx);
        });
        if should_clear
            && let Some(req_id) = active_req
        {
            self.request_state
                .update(cx, |req, cx| req.clear_active_binding(cx));
            cx.emit(SidebarEvent::DeletedRequest { request_id: req_id });
        }
        cx.emit(SidebarEvent::DeletedCollection { collection_id });
    }

    pub fn delete_node_item(
        &mut self,
        collection_id: Option<String>,
        node_id: String,
        cx: &mut Context<Self>,
    ) {
        let active_req = self
            .request_state
            .read(cx)
            .active_request_id()
            .map(ToOwned::to_owned);
        let should_clear = match &collection_id {
            Some(cid) => active_req.as_deref().is_some_and(|req_id| {
                self.collections_state
                    .read(cx)
                    .node_contains_request(cid, &node_id, req_id)
            }),
            None => active_req.as_deref() == Some(node_id.as_str()),
        };
        self.collections_state.update(cx, |cols, cx| match &collection_id {
            Some(cid) => cols.delete_node(cid, &node_id, cx),
            None => cols.delete_root_request(&node_id, cx),
        });
        if should_clear {
            self.request_state
                .update(cx, |req, cx| req.clear_active_binding(cx));
        }
        cx.emit(SidebarEvent::DeletedRequest {
            request_id: node_id,
        });
    }

    fn render_inline_rename(&self, prefix: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(target) = &self.renaming else {
            return div().into_any_element();
        };
        div()
            .id(SharedString::from(format!("{prefix}-wrap")))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .flex_1()
            .min_w_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().flex_1().min_w_0().child(target.input.clone()))
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-ok")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .bg(theme::accent_primary())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let text = this
                            .renaming
                            .as_ref()
                            .map(|t| t.input.read(cx).text().to_string())
                            .unwrap_or_default();
                        this.commit_rename(text, cx);
                    }))
                    .child(icon(IconName::Check, 12.0, theme::text_primary())),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-cancel")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::bg_elevated()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel_rename(cx);
                    }))
                    .child(icon(IconName::Close, 12.0, theme::text_muted())),
            )
            .into_any_element()
    }

    fn render_collection(
        &self,
        col: &Collection,
        query_lower: &str,
        search_selected_req_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_collapsed = query_lower.is_empty() && self.collapsed_ids.contains(&col.id);
        let col_toggle = col.id.clone();
        let col_overview = col.id.clone();
        let col_ctx_id = col.id.clone();
        let col_ctx_name = col.name.clone();
        let col_drop = col.id.clone();
        let col_drop_col = col.id.clone();
        let col_drop_col_after = col.id.clone();
        let col_drag = DraggedCollection {
            collection_id: col.id.clone(),
            name: col.name.clone().into(),
            position: Point::default(),
        };

        let row_body = if self.is_renaming(Some(&col.id), None) {
            self.render_inline_rename(&format!("ren-col-{}", col.id), cx)
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .id(SharedString::from(format!("col-chev-{}", col.id)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme::bg_input()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_collapse(col_toggle.clone(), cx);
                        }))
                        .child(icon(
                            if is_collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            },
                            12.0,
                            theme::text_muted(),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child(col.name.clone()),
                )
                .into_any_element()
        };

        let mut block = div().flex().flex_col().gap(px(1.0)).child(
            div()
                .id(SharedString::from(format!("col-row-{}", col.id)))
                .flex()
                .flex_row()
                .items_center()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme::bg_elevated()))
                .on_drag(col_drag, |info: &DraggedCollection, pos, _, cx| {
                    cx.new(|_| info.clone().positioned(pos))
                })
                .drag_over::<DraggedCollection>(|style, _, _, _| {
                    style.border_t_2().border_color(theme::accent_postman())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedCollection, _, cx| {
                    if dragged.collection_id != col_drop_col {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.reorder_collection(&dragged.collection_id, &col_drop_col, false, cx);
                        });
                    }
                }))
                .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                    style.bg(theme::bg_elevated()).border_b_2().border_color(theme::accent_postman())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTreeNode, _, cx| {
                    match &dragged.collection_id {
                        Some(src_col) if src_col == &col_drop => {
                            this.collections_state.update(cx, |cols, cx| {
                                cols.move_node_to_root(&col_drop, &dragged.node_id, cx);
                            });
                        }
                        Some(src_col) => {
                            let moved_ids = this.collections_state.update(cx, |cols, cx| {
                                cols.move_node_between_collections_to_root(
                                    src_col,
                                    &dragged.node_id,
                                    &col_drop,
                                    cx,
                                )
                            });
                            if !moved_ids.is_empty() {
                                this.collapsed_ids.remove(&col_drop);
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: moved_ids,
                                    new_collection_id: Some(col_drop.clone()),
                                });
                                cx.notify();
                            }
                        }
                        None => {
                            let moved = this.collections_state.update(cx, |cols, cx| {
                                cols.move_root_request_to_collection(
                                    &dragged.node_id,
                                    &col_drop,
                                    None,
                                    None,
                                    cx,
                                )
                            });
                            if moved {
                                this.collapsed_ids.remove(&col_drop);
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: vec![dragged.node_id.clone()],
                                    new_collection_id: Some(col_drop.clone()),
                                });
                                cx.notify();
                            }
                        }
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.is_renaming(Some(&col_overview), None) {
                        return;
                    }
                    cx.emit(SidebarEvent::OpenCollectionOverview(col_overview.clone()));
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(SidebarEvent::OpenContextMenu {
                            position: event.position,
                            target: SidebarContextTarget::Collection {
                                collection_id: col_ctx_id.clone(),
                                name: col_ctx_name.clone(),
                            },
                        });
                    }),
                )
                .child(row_body),
        );

        if !is_collapsed {
            for node in &col.items {
                if query_lower.is_empty() || node_matches_query(node, query_lower) {
                    block = block.child(self.render_node(
                        &col.id,
                        node,
                        1,
                        query_lower,
                        search_selected_req_id,
                        cx,
                    ));
                }
            }
            let col_end_drop = col.id.clone();
            block = block.child(
                div()
                    .id(SharedString::from(format!("col-end-drop-{}", col.id)))
                    .h(px(6.0))
                    .w_full()
                    .rounded(px(2.0))
                    .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                        style.bg(theme::accent_postman())
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTreeNode, _, cx| {
                        match &dragged.collection_id {
                            Some(src_col) if src_col == &col_end_drop => {
                                this.collections_state.update(cx, |cols, cx| {
                                    cols.move_node_to_root(&col_end_drop, &dragged.node_id, cx);
                                });
                            }
                            Some(src_col) => {
                                let moved_ids = this.collections_state.update(cx, |cols, cx| {
                                    cols.move_node_between_collections_to_root(
                                        src_col,
                                        &dragged.node_id,
                                        &col_end_drop,
                                        cx,
                                    )
                                });
                                if !moved_ids.is_empty() {
                                    this.collapsed_ids.remove(&col_end_drop);
                                    cx.emit(SidebarEvent::MovedRequestsToCollection {
                                        request_ids: moved_ids,
                                        new_collection_id: Some(col_end_drop.clone()),
                                    });
                                    cx.notify();
                                }
                            }
                            None => {
                                let moved = this.collections_state.update(cx, |cols, cx| {
                                    cols.move_root_request_to_collection(
                                        &dragged.node_id,
                                        &col_end_drop,
                                        None,
                                        None,
                                        cx,
                                    )
                                });
                                if moved {
                                    this.collapsed_ids.remove(&col_end_drop);
                                    cx.emit(SidebarEvent::MovedRequestsToCollection {
                                        request_ids: vec![dragged.node_id.clone()],
                                        new_collection_id: Some(col_end_drop.clone()),
                                    });
                                    cx.notify();
                                }
                            }
                        }
                    })),
            );
        }

        block = block.child(
            div()
                .id(SharedString::from(format!("col-after-drop-{}", col.id)))
                .h(px(4.0))
                .w_full()
                .rounded(px(2.0))
                .drag_over::<DraggedCollection>(|style, _, _, _| {
                    style.bg(theme::accent_postman())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedCollection, _, cx| {
                    if dragged.collection_id != col_drop_col_after {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.reorder_collection(
                                &dragged.collection_id,
                                &col_drop_col_after,
                                true,
                                cx,
                            );
                        });
                    }
                })),
        );

        block.into_any_element()
    }

    fn render_node(
        &self,
        collection_id: &str,
        node: &CollectionNode,
        depth: usize,
        query_lower: &str,
        search_selected_req_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match node {
            CollectionNode::Folder(folder) => self.render_folder(
                collection_id,
                folder,
                depth,
                query_lower,
                search_selected_req_id,
                cx,
            ),
            CollectionNode::Request(req) => self.render_request(
                Some(collection_id),
                req,
                depth,
                search_selected_req_id,
                cx,
            ),
        }
    }

    fn render_folder(
        &self,
        collection_id: &str,
        folder: &FolderItem,
        depth: usize,
        query_lower: &str,
        search_selected_req_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_collapsed = query_lower.is_empty() && self.collapsed_ids.contains(&folder.id);
        let pad_left = 10.0 + (depth as f32 * 14.0);
        let toggle_id = folder.id.clone();
        let col_ren = collection_id.to_string();
        let id_ren = folder.id.clone();
        let col_ctx = collection_id.to_string();
        let id_ctx = folder.id.clone();
        let name_ctx = folder.name.clone();
        let col_drop = collection_id.to_string();
        let id_drop = folder.id.clone();
        let col_drop_after = collection_id.to_string();
        let id_drop_after = folder.id.clone();
        let drag_data = DraggedTreeNode {
            collection_id: Some(collection_id.to_string()),
            node_id: folder.id.clone(),
            label: folder.name.clone().into(),
            method: None,
            position: Point::default(),
        };

        let content = if self.is_renaming(Some(collection_id), Some(&folder.id)) {
            self.render_inline_rename(&format!("ren-fld-{}", folder.id), cx)
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .flex_1()
                .min_w_0()
                .child(icon(
                    if is_collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    },
                    12.0,
                    theme::text_muted(),
                ))
                .child(icon(
                    if is_collapsed {
                        IconName::Folder
                    } else {
                        IconName::FolderOpen
                    },
                    13.0,
                    theme::accent_primary(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(folder.name.clone()),
                )
                .into_any_element()
        };

        let mut block = div().flex().flex_col().gap(px(1.0)).child(
            div()
                .id(SharedString::from(format!("fld-row-{}", folder.id)))
                .flex()
                .flex_row()
                .items_center()
                .pl(px(pad_left))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme::bg_elevated()))
                .on_drag(drag_data, |info: &DraggedTreeNode, pos, _, cx| {
                    cx.new(|_| info.clone().positioned(pos))
                })
                .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                    style
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::accent_postman())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTreeNode, _, cx| {
                    match &dragged.collection_id {
                        Some(src_col) if src_col == &col_drop && dragged.node_id != id_drop => {
                            this.collapsed_ids.remove(&id_drop);
                            this.collections_state.update(cx, |cols, cx| {
                                cols.move_node_into_folder(
                                    &col_drop,
                                    &dragged.node_id,
                                    &id_drop,
                                    cx,
                                );
                            });
                        }
                        Some(src_col) if src_col != &col_drop => {
                            let moved_ids = this.collections_state.update(cx, |cols, cx| {
                                cols.move_node_between_collections_into_folder(
                                    src_col,
                                    &dragged.node_id,
                                    &col_drop,
                                    &id_drop,
                                    cx,
                                )
                            });
                            if !moved_ids.is_empty() {
                                this.collapsed_ids.remove(&col_drop);
                                this.collapsed_ids.remove(&id_drop);
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: moved_ids,
                                    new_collection_id: Some(col_drop.clone()),
                                });
                                cx.notify();
                            }
                        }
                        None => {
                            let moved = this.collections_state.update(cx, |cols, cx| {
                                cols.move_root_request_to_collection(
                                    &dragged.node_id,
                                    &col_drop,
                                    Some(&id_drop),
                                    None,
                                    cx,
                                )
                            });
                            if moved {
                                this.collapsed_ids.remove(&col_drop);
                                this.collapsed_ids.remove(&id_drop);
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: vec![dragged.node_id.clone()],
                                    new_collection_id: Some(col_drop.clone()),
                                });
                                cx.notify();
                            }
                        }
                        _ => {}
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.is_renaming(Some(&col_ren), Some(&id_ren)) {
                        return;
                    }
                    this.toggle_collapse(toggle_id.clone(), cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(SidebarEvent::OpenContextMenu {
                            position: event.position,
                            target: SidebarContextTarget::Folder {
                                collection_id: col_ctx.clone(),
                                folder_id: id_ctx.clone(),
                                name: name_ctx.clone(),
                            },
                        });
                    }),
                )
                .child(content),
        );

        if !is_collapsed {
            for child in &folder.items {
                if query_lower.is_empty() || node_matches_query(child, query_lower) {
                    block = block.child(self.render_node(
                        collection_id,
                        child,
                        depth + 1,
                        query_lower,
                        search_selected_req_id,
                        cx,
                    ));
                }
            }
        }

        block = block.child(
            div()
                .id(SharedString::from(format!("fld-after-{}", folder.id)))
                .ml(px(pad_left))
                .h(px(6.0))
                .rounded(px(2.0))
                .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                    style.bg(theme::accent_postman())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTreeNode, _, cx| {
                    match &dragged.collection_id {
                        Some(src_col)
                            if src_col == &col_drop_after && dragged.node_id != id_drop_after =>
                        {
                            this.collections_state.update(cx, |cols, cx| {
                                cols.reorder_node_after(
                                    &col_drop_after,
                                    &dragged.node_id,
                                    &id_drop_after,
                                    cx,
                                );
                            });
                        }
                        Some(src_col) if src_col != &col_drop_after => {
                            let moved_ids = this.collections_state.update(cx, |cols, cx| {
                                cols.move_node_between_collections_after(
                                    src_col,
                                    &dragged.node_id,
                                    &col_drop_after,
                                    &id_drop_after,
                                    cx,
                                )
                            });
                            if !moved_ids.is_empty() {
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: moved_ids,
                                    new_collection_id: Some(col_drop_after.clone()),
                                });
                                cx.notify();
                            }
                        }
                        None => {
                            let moved = this.collections_state.update(cx, |cols, cx| {
                                cols.move_root_request_to_collection(
                                    &dragged.node_id,
                                    &col_drop_after,
                                    None,
                                    None,
                                    cx,
                                )
                            });
                            if moved {
                                cx.emit(SidebarEvent::MovedRequestsToCollection {
                                    request_ids: vec![dragged.node_id.clone()],
                                    new_collection_id: Some(col_drop_after.clone()),
                                });
                                cx.notify();
                            }
                        }
                        _ => {}
                    }
                })),
        );

        block.into_any_element()
    }

    fn render_request(
        &self,
        collection_id: Option<&str>,
        req: &SavedRequest,
        depth: usize,
        search_selected_req_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_req_id = self.request_state.read(cx).active_request_id();
        let is_active = active_req_id == Some(req.id.as_str());
        let is_search_match = search_selected_req_id == Some(req.id.as_str());
        let pad_left = 10.0 + (depth as f32 * 14.0);
        let col_open = collection_id.map(ToOwned::to_owned);
        let req_open = req.clone();
        let col_ren = collection_id.map(ToOwned::to_owned);
        let id_ren = req.id.clone();
        let col_ctx = collection_id.map(ToOwned::to_owned);
        let id_ctx = req.id.clone();
        let name_ctx = req.name.clone();
        let col_drop = collection_id.map(ToOwned::to_owned);
        let id_drop = req.id.clone();
        let drag_data = DraggedTreeNode {
            collection_id: collection_id.map(ToOwned::to_owned),
            node_id: req.id.clone(),
            label: req.name.clone().into(),
            method: Some(req.request.method),
            position: Point::default(),
        };

        let content = if self.is_renaming(collection_id, Some(&req.id)) {
            self.render_inline_rename(&format!("ren-req-{}", req.id), cx)
        } else {
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .flex_1()
                .min_w_0()
                .child(MethodBadge::new(req.request.method).compact())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_xs()
                        .text_color(if is_active || is_search_match {
                            theme::text_primary()
                        } else {
                            theme::text_muted()
                        })
                        .child(req.name.clone()),
                );
            if is_search_match {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(4.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme::bg_input())
                        .flex_shrink_0()
                        .child(icon(IconName::CornerDownLeft, 11.0, theme::accent_primary())),
                );
            }
            row.into_any_element()
        };

        div()
            .id(SharedString::from(format!("req-row-{}", req.id)))
            .flex()
            .flex_row()
            .items_center()
            .pl(px(pad_left))
            .pr(px(8.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .bg(if is_search_match {
                theme::active_field_bg()
            } else if is_active {
                theme::bg_elevated()
            } else {
                theme::bg_surface()
            })
            .border_l_2()
            .border_color(if is_active || is_search_match {
                theme::accent_postman()
            } else {
                gpui::rgba(0x00000000)
            })
            .hover(|s| s.bg(theme::bg_elevated()))
            .on_drag(drag_data, |info: &DraggedTreeNode, pos, _, cx| {
                cx.new(|_| info.clone().positioned(pos))
            })
            .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                style.border_t_2().border_color(theme::accent_postman())
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTreeNode, _, cx| {
                match (&dragged.collection_id, &col_drop) {
                    (Some(src_col), Some(dst_col))
                        if src_col == dst_col && dragged.node_id != id_drop =>
                    {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.reorder_node_before(dst_col, &dragged.node_id, &id_drop, cx);
                        });
                    }
                    (Some(src_col), Some(dst_col)) if src_col != dst_col => {
                        let moved_ids = this.collections_state.update(cx, |cols, cx| {
                            cols.move_node_between_collections_before(
                                src_col,
                                &dragged.node_id,
                                dst_col,
                                &id_drop,
                                cx,
                            )
                        });
                        if !moved_ids.is_empty() {
                            cx.emit(SidebarEvent::MovedRequestsToCollection {
                                request_ids: moved_ids,
                                new_collection_id: Some(dst_col.clone()),
                            });
                            cx.notify();
                        }
                    }
                    (None, Some(dst_col)) => {
                        let moved = this.collections_state.update(cx, |cols, cx| {
                            cols.move_root_request_to_collection(
                                &dragged.node_id,
                                dst_col,
                                None,
                                Some(&id_drop),
                                cx,
                            )
                        });
                        if moved {
                            cx.emit(SidebarEvent::MovedRequestsToCollection {
                                request_ids: vec![dragged.node_id.clone()],
                                new_collection_id: Some(dst_col.clone()),
                            });
                            cx.notify();
                        }
                    }
                    (None, None) if dragged.node_id != id_drop => {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.reorder_root_request_before(&dragged.node_id, &id_drop, cx);
                        });
                    }
                    (Some(src_col), None) => {
                        let moved = this.collections_state.update(cx, |cols, cx| {
                            cols.move_collection_request_to_root_list(
                                src_col,
                                &dragged.node_id,
                                Some(&id_drop),
                                cx,
                            )
                        });
                        if moved {
                            cx.emit(SidebarEvent::MovedRequestsToCollection {
                                request_ids: vec![dragged.node_id.clone()],
                                new_collection_id: None,
                            });
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if this.is_renaming(col_ren.as_deref(), Some(&id_ren)) {
                    return;
                }
                let pin = matches!(
                    event,
                    ClickEvent::Mouse(m) if m.down.click_count >= 2 || m.up.click_count >= 2
                );
                this.open_request(col_open.clone(), req_open.clone(), pin, false, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(SidebarEvent::OpenContextMenu {
                        position: event.position,
                        target: SidebarContextTarget::Request {
                            collection_id: col_ctx.clone(),
                            request_id: id_ctx.clone(),
                            name: name_ctx.clone(),
                        },
                    });
                }),
            )
            .child(content)
            .into_any_element()
    }
}

impl Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let history_count = self.history_state.read(cx).entries().len();
        let active_section_idx = match self.section {
            SidebarSection::Collections => 0,
            SidebarSection::History => 1,
        };
        let view = cx.entity().clone();
        let section_tabs = TabBar::new(
            vec![
                "Collections".into(),
                if history_count > 0 {
                    format!("History ({history_count})").into()
                } else {
                    "History".into()
                },
            ],
            active_section_idx,
        )
        .on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| this.set_section(idx, cx));
        });

        let mut search_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme::border_default())
            .child(div().flex_1().min_w_0().child(self.search_input.clone()));
        if !self.search_query.is_empty() {
            search_bar = search_bar.child(
                div()
                    .id("sidebar-clear-search")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::bg_elevated()))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)))
                    .child(icon(IconName::Close, 12.0, theme::text_muted())),
            );
        }

        let query_lower = self.search_query.trim().to_lowercase();
        let search_active =
            self.search_input.read(cx).focus_handle(cx).is_focused(window) || !query_lower.is_empty();

        let (header, list) = match self.section {
            SidebarSection::Collections => {
                let (collections, root_requests, error) = {
                    let state = self.collections_state.read(cx);
                    (
                        state.collections().to_vec(),
                        state.root_requests().to_vec(),
                        state.error().map(ToOwned::to_owned),
                    )
                };

                let header = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(theme::border_default())
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_muted())
                            .whitespace_nowrap()
                            .child("COLLECTIONS"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id("sidebar-import-collection")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_shrink_0()
                                    .gap(px(4.0))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(theme::bg_elevated())
                                    .border_1()
                                    .border_color(theme::border_default())
                                    .text_color(theme::text_primary())
                                    .hover(|s| s.border_color(theme::accent_primary()))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(SidebarEvent::PromptImportCollection);
                                    }))
                                    .child(icon(IconName::Upload, 11.0, theme::accent_primary()))
                                    .child("Import"),
                            )
                            .child(
                                div()
                                    .id("sidebar-new-collection")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_shrink_0()
                                    .gap(px(4.0))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(theme::bg_elevated())
                                    .border_1()
                                    .border_color(theme::border_default())
                                    .text_color(theme::text_primary())
                                    .hover(|s| s.border_color(theme::accent_primary()))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let col_id = this.collections_state.update(cx, |cols, cx| {
                                            cols.create_collection("New Collection".to_string(), cx)
                                        });
                                        this.start_rename_target(
                                            Some(col_id),
                                            None,
                                            "New Collection".to_string(),
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(icon(IconName::Plus, 11.0, theme::accent_primary()))
                                    .child("New"),
                            ),
                    );

                let mut list = div()
                    .id("sidebar-collections-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(6.0))
                    .pb(px(12.0));

                if let Some(err) = error {
                    list = list.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .justify_between()
                            .gap(px(6.0))
                            .p(px(8.0))
                            .rounded(px(4.0))
                            .bg(theme::danger_bg())
                            .text_xs()
                            .text_color(theme::text_primary())
                            .child(div().flex_1().min_w_0().child(err))
                            .child(
                                div()
                                    .id("sidebar-dismiss-col-error")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::bg_elevated()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.collections_state.update(cx, |c, cx| c.clear_error(cx));
                                    }))
                                    .child(icon(IconName::Close, 11.0, theme::text_muted())),
                            ),
                    );
                }

                let filtered: Vec<Collection> = collections
                    .into_iter()
                    .filter(|col| collection_matches_query(col, &query_lower))
                    .collect();
                let filtered_root: Vec<SavedRequest> = root_requests
                    .into_iter()
                    .filter(|req| {
                        query_lower.is_empty() || req.name.to_lowercase().contains(&query_lower)
                    })
                    .collect();

                if filtered.is_empty() && filtered_root.is_empty() {
                    let empty_msg = if query_lower.is_empty() {
                        "No collections yet. Click + New or press Ctrl+S to save a request."
                    } else {
                        "No requests match your search."
                    };
                    list = list.child(
                        div()
                            .p(px(12.0))
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(empty_msg),
                    );
                } else {
                    let search_selected_req_id = if search_active {
                        let matches = matching_requests(&filtered, &filtered_root, &query_lower);
                        if matches.is_empty() {
                            None
                        } else {
                            let idx = self.search_selected_index.min(matches.len() - 1);
                            Some(matches[idx].1.id.clone())
                        }
                    } else {
                        None
                    };
                    for req in &filtered_root {
                        list = list.child(self.render_request(
                            None,
                            req,
                            0,
                            search_selected_req_id.as_deref(),
                            cx,
                        ));
                    }
                    for col in &filtered {
                        list = list.child(self.render_collection(
                            col,
                            &query_lower,
                            search_selected_req_id.as_deref(),
                            cx,
                        ));
                    }
                }
                list = list.child(
                    div()
                        .id("sidebar-root-requests-drop")
                        .min_h(px(16.0))
                        .flex_1()
                        .w_full()
                        .rounded(px(4.0))
                        .drag_over::<DraggedTreeNode>(|style, _, _, _| {
                            style.border_t_2().border_color(theme::accent_postman())
                        })
                        .on_drop(cx.listener(|this, dragged: &DraggedTreeNode, _, cx| {
                            if let Some(src_col) = &dragged.collection_id {
                                let moved = this.collections_state.update(cx, |cols, cx| {
                                    cols.move_collection_request_to_root_list(
                                        src_col,
                                        &dragged.node_id,
                                        None,
                                        cx,
                                    )
                                });
                                if moved {
                                    cx.emit(SidebarEvent::MovedRequestsToCollection {
                                        request_ids: vec![dragged.node_id.clone()],
                                        new_collection_id: None,
                                    });
                                    cx.notify();
                                }
                            }
                        })),
                );
                (header, list)
            }
            SidebarSection::History => {
                let (entries, selected_id, error) = {
                    let state = self.history_state.read(cx);
                    (
                        state.entries().to_vec(),
                        state.selected_id().map(ToOwned::to_owned),
                        state.error().map(ToOwned::to_owned),
                    )
                };

                let header = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(theme::border_default())
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_muted())
                            .child("HISTORY"),
                    )
                    .child(
                        div()
                            .id("sidebar-clear-history")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_color(theme::text_primary())
                            .hover(|s| s.border_color(theme::danger()).text_color(theme::danger()))
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                this.clear_history_hovered = *hovered;
                                cx.notify();
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.history_state.update(cx, |h, cx| h.clear_all(cx));
                            }))
                            .child(icon(
                                IconName::Trash,
                                11.0,
                                if self.clear_history_hovered {
                                    theme::danger()
                                } else {
                                    theme::text_muted()
                                },
                            ))
                            .child("Clear"),
                    );

                let mut list = div()
                    .id("sidebar-history-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(6.0))
                    .pb(px(12.0));

                if let Some(err) = error {
                    list = list.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .justify_between()
                            .gap(px(6.0))
                            .p(px(8.0))
                            .rounded(px(4.0))
                            .bg(theme::danger_bg())
                            .text_xs()
                            .text_color(theme::text_primary())
                            .child(div().flex_1().min_w_0().child(err))
                            .child(
                                div()
                                    .id("sidebar-dismiss-hist-error")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::bg_elevated()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.history_state.update(cx, |h, cx| h.clear_error(cx));
                                    }))
                                    .child(icon(IconName::Close, 11.0, theme::text_muted())),
                            ),
                    );
                }

                let filtered: Vec<HistorySummary> = entries
                    .into_iter()
                    .filter(|item| history_matches_query(item, &query_lower))
                    .collect();

                if filtered.is_empty() {
                    let empty_msg = if query_lower.is_empty() {
                        "No requests sent yet. Send a request to record it here."
                    } else {
                        "No history entries match your search."
                    };
                    list = list.child(
                        div()
                            .p(px(12.0))
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(empty_msg),
                    );
                } else {
                    let search_selected_hist_id = if search_active && !filtered.is_empty() {
                        let idx = self.search_selected_index.min(filtered.len() - 1);
                        Some(filtered[idx].id.clone())
                    } else {
                        None
                    };
                    for entry in &filtered {
                        let is_selected = selected_id.as_deref() == Some(entry.id.as_str());
                        let is_search_match =
                            search_selected_hist_id.as_deref() == Some(entry.id.as_str());
                        let select_id = entry.id.clone();
                        let ctx_id = entry.id.clone();
                        let status_label = entry
                            .status
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| "ERR".to_string());
                        let status_color = entry
                            .status
                            .map(theme::status_color)
                            .unwrap_or_else(theme::danger);
                        let duration = entry
                            .duration_ms
                            .map(|ms| format!("{ms}ms"))
                            .unwrap_or_default();
                        let timestamp = format_timestamp_utc(entry.timestamp_ms);

                        list = list.child(
                            div()
                                .id(SharedString::from(format!("hist-row-{}", entry.id)))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_search_match {
                                    theme::active_field_bg()
                                } else if is_selected {
                                    theme::bg_elevated()
                                } else {
                                    theme::bg_surface()
                                })
                                .border_l_2()
                                .border_color(if is_selected || is_search_match {
                                    theme::accent_postman()
                                } else {
                                    gpui::rgba(0x00000000)
                                })
                                .hover(|s| s.bg(theme::bg_elevated()))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_, _, _, cx| {
                                        cx.emit(SidebarEvent::SelectHistoryEntry(
                                            select_id.clone(),
                                        ));
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        cx.emit(SidebarEvent::OpenContextMenu {
                                            position: event.position,
                                            target: SidebarContextTarget::HistoryEntry {
                                                id: ctx_id.clone(),
                                            },
                                        });
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(MethodBadge::new(entry.method).compact())
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(status_color)
                                                        .child(status_label),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child(duration),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .overflow_hidden()
                                        .text_xs()
                                        .text_color(if is_selected {
                                            theme::text_primary()
                                        } else {
                                            theme::text_muted()
                                        })
                                        .child(entry.url.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::gutter_text())
                                        .child(format!("{timestamp} UTC")),
                                ),
                        );
                    }
                }
                (header, list)
            }
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(section_tabs)
            .child(header)
            .child(search_bar)
            .child(list)
    }
}
