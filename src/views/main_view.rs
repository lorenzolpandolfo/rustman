use std::path::PathBuf;

use gpui::{
    AnyElement, App, ClipboardItem, Context, Corners, CursorStyle, Entity, FocusHandle,
    Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathPromptOptions, Pixels, Point, Render, SharedString, Subscription, Window,
    WindowControlArea, actions, div, prelude::*, px, rems,
};

use crate::components::icons::{IconName, icon};
use crate::components::theme;
use crate::models::history::HistoryEntry;
use crate::services::{curl, variables};
use crate::state::collections::CollectionsState;
use crate::state::history::HistoryState;
use crate::state::request::{RequestState, RequestStateEvent};
use crate::state::runner::{RunnerEvent, RunnerState};
use crate::state::settings::SettingsState;
use crate::state::tabs::{TabKind, TabsState};
use crate::state::updater::{UpdateStatus, UpdaterState};
use crate::state::variables::VariablesState;
use crate::views::collection_overview::{CollectionOverviewEvent, CollectionOverviewView};
use crate::views::collection_vars_panel::{CollectionVarsPanelEvent, CollectionVarsPanelView};
use crate::views::curl_import_modal::{
    ConfirmCurlImport, CurlImportModalEvent, CurlImportModalView,
};
use crate::views::history_detail::{HistoryDetailEvent, HistoryDetailView};
use crate::views::request_editor::{RequestEditorEvent, RequestEditorView, RequestLayoutMode};
use crate::views::request_tabs::{RequestTabsEvent, RequestTabsView};
use crate::views::response_panel::{
    ResponseContextMenuRequest, ResponsePanelEvent, ResponsePanelView,
};
use crate::views::runner_view::{RunnerView, RunnerViewEvent};
use crate::views::sidebar::{SidebarContextTarget, SidebarEvent, SidebarView};
use crate::views::variables_modal::{
    ConfirmVariablesModal, VariablesModalEvent, VariablesModalView,
};

const DEFAULT_EDITOR_HEIGHT: f32 = 260.0;
const MIN_EDITOR_HEIGHT: f32 = 120.0;
const MAX_EDITOR_HEIGHT: f32 = 620.0;
const DEFAULT_SIDEBAR_WIDTH: f32 = 260.0;
const MIN_SIDEBAR_WIDTH: f32 = 240.0;
const MAX_SIDEBAR_WIDTH: f32 = 520.0;
const DEFAULT_UI_REM_SIZE: f32 = 16.0;
const MIN_UI_REM_SIZE: f32 = 11.0;
const MAX_UI_REM_SIZE: f32 = 24.0;
const UI_REM_STEP: f32 = 1.0;

actions!(
    workspace,
    [
        NewRequestTab,
        OpenCurlImport,
        CloseModal,
        SendRequest,
        SaveRequest,
        RenameActiveRequest,
        DuplicateActiveRequest,
        DeleteActiveRequest,
        FocusSidebarSearch,
        CloseActiveTab,
        NextTab,
        PrevTab,
        GlobalZoomIn,
        GlobalZoomOut,
        GlobalZoomReset,
        ConfirmDeleteModal,
        ToggleVariablesShortcut,
        CloseVarsPanelShortcut,
        WorkspaceUndo,
        WorkspaceRedo
    ]
);

pub fn register_workspace_key_bindings(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("escape", CloseModal, Some("MainView")),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("enter", ConfirmDeleteModal, Some("ConfirmDeleteModal")),
        KeyBinding::new("enter", ConfirmDeleteModal, Some("MainView")),
        KeyBinding::new("enter", ConfirmVariablesModal, Some("VariablesModal")),
    ];

    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-n", NewRequestTab, None),
        KeyBinding::new("cmd-o", OpenCurlImport, None),
        KeyBinding::new("cmd-s", SaveRequest, None),
        KeyBinding::new("cmd-e", RenameActiveRequest, None),
        KeyBinding::new("cmd-d", DuplicateActiveRequest, None),
        KeyBinding::new("cmd-backspace", DeleteActiveRequest, None),
        KeyBinding::new("ctrl-delete", DeleteActiveRequest, None),
        KeyBinding::new("cmd-f", FocusSidebarSearch, Some("MainView")),
        KeyBinding::new("cmd-w", CloseActiveTab, None),
        KeyBinding::new("cmd-=", GlobalZoomIn, None),
        KeyBinding::new("cmd-+", GlobalZoomIn, None),
        KeyBinding::new("cmd-shift-=", GlobalZoomIn, None),
        KeyBinding::new("cmd--", GlobalZoomOut, None),
        KeyBinding::new("cmd-0", GlobalZoomReset, None),
        KeyBinding::new("cmd-enter", SendRequest, None),
        KeyBinding::new("cmd-enter", ConfirmCurlImport, Some("CurlImportModal")),
        KeyBinding::new("cmd-v", ToggleVariablesShortcut, Some("MainView")),
        KeyBinding::new("cmd-shift-v", CloseVarsPanelShortcut, None),
        KeyBinding::new("cmd-z", WorkspaceUndo, Some("MainView")),
        KeyBinding::new("cmd-y", WorkspaceRedo, Some("MainView")),
        KeyBinding::new("cmd-shift-z", WorkspaceRedo, Some("MainView")),
    ]);

    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-n", NewRequestTab, None),
        KeyBinding::new("ctrl-o", OpenCurlImport, None),
        KeyBinding::new("ctrl-s", SaveRequest, None),
        KeyBinding::new("ctrl-e", RenameActiveRequest, None),
        KeyBinding::new("ctrl-d", DuplicateActiveRequest, None),
        KeyBinding::new("ctrl-delete", DeleteActiveRequest, None),
        KeyBinding::new("ctrl-f", FocusSidebarSearch, Some("MainView")),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("ctrl-=", GlobalZoomIn, None),
        KeyBinding::new("ctrl-+", GlobalZoomIn, None),
        KeyBinding::new("ctrl-shift-=", GlobalZoomIn, None),
        KeyBinding::new("ctrl--", GlobalZoomOut, None),
        KeyBinding::new("ctrl-0", GlobalZoomReset, None),
        KeyBinding::new("ctrl-enter", SendRequest, None),
        KeyBinding::new("ctrl-enter", ConfirmCurlImport, Some("CurlImportModal")),
        KeyBinding::new("ctrl-v", ToggleVariablesShortcut, Some("MainView")),
        KeyBinding::new("ctrl-shift-v", CloseVarsPanelShortcut, None),
        KeyBinding::new("ctrl-z", WorkspaceUndo, Some("MainView")),
        KeyBinding::new("ctrl-y", WorkspaceRedo, Some("MainView")),
        KeyBinding::new("ctrl-shift-z", WorkspaceRedo, Some("MainView")),
    ]);

    cx.bind_keys(bindings);
}

fn clamp_menu_position(
    position: Point<Pixels>,
    menu_width: f32,
    menu_height: f32,
    viewport: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let margin = 8.0;
    let vw = f32::from(viewport.width);
    let vh = f32::from(viewport.height);
    let mut x = f32::from(position.x);
    let mut y = f32::from(position.y);
    if x + menu_width + margin > vw {
        x = (x - menu_width).max(margin);
    }
    if y + menu_height + margin > vh {
        y = (y - menu_height).max(margin);
    }
    let max_x = (vw - menu_width - margin).max(margin);
    let max_y = (vh - menu_height - margin).max(margin);
    gpui::point(px(x.clamp(margin, max_x)), px(y.clamp(margin, max_y)))
}

fn suggest_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('_');
    if trimmed.is_empty() {
        "export.json".to_string()
    } else {
        format!("{trimmed}.json")
    }
}

pub struct MainView {
    focus_handle: FocusHandle,
    center_focus_handle: FocusHandle,
    confirm_modal_focus: FocusHandle,
    needs_confirm_modal_focus: bool,
    collections_state: Entity<CollectionsState>,
    history_state: Entity<HistoryState>,
    variables_state: Entity<VariablesState>,
    tabs_state: Entity<TabsState>,
    request_state: Entity<RequestState>,
    runner_state: Entity<RunnerState>,
    updater_state: Entity<UpdaterState>,
    sidebar: Entity<SidebarView>,
    request_tabs: Entity<RequestTabsView>,
    request_editor: Entity<RequestEditorView>,
    response_panel: Entity<ResponsePanelView>,
    collection_vars_panel: Entity<CollectionVarsPanelView>,
    vars_panel_dismissed: bool,
    active_overview: Option<Entity<CollectionOverviewView>>,
    history_detail: Option<Entity<HistoryDetailView>>,
    runner_view: Option<Entity<RunnerView>>,
    context_menu: Option<(Point<Pixels>, SidebarContextTarget)>,
    tab_context_menu: Option<(Point<Pixels>, Option<String>)>,
    response_value_context_menu: Option<ResponseContextMenuRequest>,
    curl_modal: Option<Entity<CurlImportModalView>>,
    variables_modal: Option<Entity<VariablesModalView>>,
    pending_delete_var: Option<(String, String, String)>,
    pending_delete_request: Option<(Option<String>, String, String)>,
    pending_delete_collection: Option<(String, String)>,
    needs_center_focus: bool,
    needs_url_focus: bool,
    last_uncontained_focus: Option<FocusHandle>,
    ui_rem_size: f32,
    sidebar_width: f32,
    is_resizing_sidebar: bool,
    sidebar_resize_origin_x: Pixels,
    sidebar_resize_origin_width: f32,
    editor_height: f32,
    is_resizing: bool,
    resize_origin_y: Pixels,
    resize_origin_height: f32,
    _subscriptions: Vec<Subscription>,
    _modal_subscription: Option<Subscription>,
    _vars_modal_subscription: Option<Subscription>,
    _history_detail_subscription: Option<Subscription>,
    _runner_view_subscription: Option<Subscription>,
    _overview_subscription: Option<Subscription>,
}

impl Focusable for MainView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MainView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        history_state: Entity<HistoryState>,
        variables_state: Entity<VariablesState>,
        settings_state: Entity<SettingsState>,
        tabs_state: Entity<TabsState>,
        request_state: Entity<RequestState>,
        updater_state: Entity<UpdaterState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar_cols = collections_state.clone();
        let sidebar_hist = history_state.clone();
        let sidebar_req = request_state.clone();
        let sidebar = cx.new(|cx| SidebarView::new(sidebar_cols, sidebar_hist, sidebar_req, cx));

        let tabs_for_bar = tabs_state.clone();
        let req_for_bar = request_state.clone();
        let request_tabs = cx.new(|cx| RequestTabsView::new(tabs_for_bar, req_for_bar, cx));

        let response_state = request_state.clone();
        let response_panel = cx.new(|cx| ResponsePanelView::new(response_state, cx));

        let editor_cols = collections_state.clone();
        let editor_vars = variables_state.clone();
        let editor_settings = settings_state.clone();
        let editor_req = request_state.clone();
        let editor_resp = response_panel.clone();
        let request_editor = cx.new(|cx| {
            RequestEditorView::new(
                editor_cols,
                editor_vars,
                editor_settings,
                editor_req,
                editor_resp,
                cx,
            )
        });
        let editor_obs = cx.observe(&request_editor, |_, _, cx| cx.notify());
        let editor_sub = cx.subscribe(&request_editor, |this, _, event, cx| match event {
            RequestEditorEvent::OpenCollectionOverview(col_id) => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.close_history_detail(cx);
                this.close_runner_view(cx);
                let name = this
                    .collections_state
                    .read(cx)
                    .collection(col_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "Collection".to_string());
                let req = this.request_state.clone();
                let cid = col_id.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.open_collection_tab(cid, name, &req, cx);
                });
                this.open_collection_overview(col_id.clone(), cx);
            }
            RequestEditorEvent::OpenJsonContextMenu { position, copy } => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = Some(ResponseContextMenuRequest {
                    position: *position,
                    copy_value: copy.copy_value.clone(),
                    copy_object: copy.copy_object.clone(),
                    copy_key: copy.copy_key.clone(),
                    copy_selection: copy.copy_selection.clone(),
                });
                cx.notify();
            }
        });

        let updater_obs = cx.observe(&updater_state, |_, _, cx| cx.notify());
        let hist_obs = cx.observe(&history_state, |this, hist, cx| {
            let existing_ids: std::collections::HashSet<String> = hist
                .read(cx)
                .entries()
                .iter()
                .map(|e| e.id.clone())
                .collect();
            let req = this.request_state.clone();
            let stale_ids: Vec<String> = this
                .tabs_state
                .read(cx)
                .tabs()
                .iter()
                .filter_map(|t| match &t.kind {
                    TabKind::History { entry_id } if !existing_ids.contains(entry_id) => {
                        Some(entry_id.clone())
                    }
                    _ => None,
                })
                .collect();
            if !stale_ids.is_empty() {
                this.tabs_state.update(cx, |tabs, cx| {
                    for id in stale_ids {
                        tabs.close_deleted_history(&id, &req, cx);
                    }
                });
                this.sync_view_with_active_tab(cx);
            }
        });

        let vars_cols = collections_state.clone();
        let collection_vars_panel = cx.new(|cx| CollectionVarsPanelView::new(vars_cols, cx));
        let vars_panel_sub =
            cx.subscribe(&collection_vars_panel, |this, _, event, cx| match event {
                CollectionVarsPanelEvent::Close => {
                    this.vars_panel_dismissed = true;
                    cx.notify();
                }
                CollectionVarsPanelEvent::AddVariable(col_id) => {
                    this.open_variables_modal_and_add_for_collection(col_id.clone(), cx);
                }
                CollectionVarsPanelEvent::RequestDeleteVariable {
                    collection_id,
                    variable_id,
                    variable_key,
                } => {
                    this.context_menu = None;
                    this.tab_context_menu = None;
                    this.response_value_context_menu = None;
                    this.pending_delete_var = Some((
                        collection_id.clone(),
                        variable_id.clone(),
                        variable_key.clone(),
                    ));
                    cx.notify();
                }
            });

        let cols_obs = cx.observe(&collections_state, |this, _, cx| {
            this.sync_collection_vars_panel(cx);
            cx.notify();
        });
        let req_obs = cx.observe(&request_state, |this, _, cx| {
            this.sync_collection_vars_panel(cx);
        });
        let tabs_obs = cx.observe(&tabs_state, |this, _, cx| {
            this.sync_collection_vars_panel(cx);
            cx.notify();
        });

        let req_sub = cx.subscribe(&request_state, |this, _, event, cx| match event {
            RequestStateEvent::Executed {
                request_name,
                definition,
                resolved_request,
                response,
                error,
            } => {
                let entry = HistoryEntry::from_execution(
                    request_name.clone(),
                    definition.clone(),
                    resolved_request.clone(),
                    response.clone(),
                    error.clone(),
                );
                this.history_state.update(cx, |history, cx| {
                    history.record_execution(entry, cx);
                });
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.pin_active_tab(cx);
                });
            }
            RequestStateEvent::VariablesMutated {
                collection_id,
                mutations,
            } => {
                if !mutations.set_globals.is_empty() || !mutations.unset_globals.is_empty() {
                    this.variables_state.update(cx, |vars, cx| {
                        vars.apply_mutations(&mutations.set_globals, &mutations.unset_globals, cx);
                    });
                }
                if let Some(cid) = collection_id
                    && (!mutations.set_collection_vars.is_empty()
                        || !mutations.unset_collection_vars.is_empty())
                {
                    this.collections_state.update(cx, |cols, cx| {
                        cols.apply_collection_variable_mutations(
                            cid,
                            &mutations.set_collection_vars,
                            &mutations.unset_collection_vars,
                            cx,
                        );
                    });
                }
            }
        });

        let runner_state = cx.new(|_| RunnerState::new());
        let runner_sub = cx.subscribe(&runner_state, |this, _, event, cx| match event {
            RunnerEvent::StepCompleted {
                request_name,
                definition,
                resolved_request,
                response,
                error,
            } => {
                let entry = HistoryEntry::from_execution(
                    request_name.clone(),
                    definition.clone(),
                    resolved_request.clone(),
                    response.clone(),
                    error.clone(),
                );
                this.history_state.update(cx, |history, cx| {
                    history.record_execution(entry, cx);
                });
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.pin_active_tab(cx);
                });
            }
            RunnerEvent::VariablesMutated {
                collection_id,
                mutations,
            } => {
                if !mutations.set_globals.is_empty() || !mutations.unset_globals.is_empty() {
                    this.variables_state.update(cx, |vars, cx| {
                        vars.apply_mutations(&mutations.set_globals, &mutations.unset_globals, cx);
                    });
                }
                if !mutations.set_collection_vars.is_empty()
                    || !mutations.unset_collection_vars.is_empty()
                {
                    this.collections_state.update(cx, |cols, cx| {
                        cols.apply_collection_variable_mutations(
                            collection_id,
                            &mutations.set_collection_vars,
                            &mutations.unset_collection_vars,
                            cx,
                        );
                    });
                }
            }
        });

        let sidebar_sub = cx.subscribe(&sidebar, |this, _, event, cx| match event {
            SidebarEvent::OpenCollectionOverview(col_id) => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                let is_already_open = this.runner_view.is_none()
                    && this.history_detail.is_none()
                    && this
                        .active_overview
                        .as_ref()
                        .is_some_and(|ov| ov.read(cx).collection_id() == col_id);
                if is_already_open {
                    this.sidebar.update(cx, |sidebar, cx| {
                        sidebar.toggle_collapse(col_id.clone(), cx);
                    });
                    return;
                }
                this.close_history_detail(cx);
                this.close_runner_view(cx);
                let name = this
                    .collections_state
                    .read(cx)
                    .collection(col_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "Collection".to_string());
                let req = this.request_state.clone();
                let cid = col_id.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.open_collection_tab(cid, name, &req, cx);
                });
                this.open_collection_overview(col_id.clone(), cx);
            }
            SidebarEvent::OpenSavedRequest {
                collection_id,
                request,
                pin,
                focus_url,
            } => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.active_overview = None;
                this.close_history_detail(cx);
                this.close_runner_view(cx);
                let req_state = this.request_state.clone();
                let cid = collection_id.clone();
                let saved = request.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.open_saved_request(cid, &saved, &req_state, cx);
                    if *pin {
                        tabs.pin_active_tab(cx);
                    }
                });
                if *focus_url {
                    this.needs_url_focus = true;
                }
                cx.notify();
            }
            SidebarEvent::SelectHistoryEntry(entry_id) => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.close_runner_view(cx);
                this.open_history_tab_for_entry(entry_id.clone(), cx);
            }
            SidebarEvent::PromptImportCollection => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.prompt_import_collection(cx);
            }
            SidebarEvent::RenamedRequest {
                request_id,
                new_name,
            } => {
                let rid = request_id.clone();
                let name = new_name.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.sync_renamed_request(&rid, &name, cx);
                });
            }
            SidebarEvent::RenamedCollection {
                collection_id,
                new_name,
            } => {
                let cid = collection_id.clone();
                let name = new_name.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.sync_renamed_collection(&cid, &name, cx);
                });
            }
            SidebarEvent::DeletedRequest { request_id } => {
                let rid = request_id.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.detach_deleted_request(&rid, cx);
                });
            }
            SidebarEvent::DeletedCollection { collection_id } => {
                let cid = collection_id.clone();
                let req = this.request_state.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.close_deleted_collection(&cid, &req, cx);
                });
                this.sync_view_with_active_tab(cx);
            }
            SidebarEvent::MovedRequestsToCollection {
                request_ids,
                new_collection_id,
            } => {
                let ids = request_ids.clone();
                let cid = new_collection_id.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.sync_moved_requests(&ids, cid.as_deref(), cx);
                });
                this.request_state.update(cx, |req, cx| {
                    req.sync_moved_collection(&ids, cid.as_deref(), cx);
                });
                this.sync_collection_vars_panel(cx);
                cx.notify();
            }
            SidebarEvent::OpenContextMenu { position, target } => {
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.context_menu = Some((*position, target.clone()));
                cx.notify();
            }
        });

        let tabs_sub = cx.subscribe(&request_tabs, |this, _, event, cx| match event {
            RequestTabsEvent::SelectedTab => {
                this.tab_context_menu = None;
                this.context_menu = None;
                this.response_value_context_menu = None;
                this.close_history_detail(cx);
                this.close_runner_view(cx);
                this.sync_view_with_active_tab(cx);
                this.needs_center_focus = true;
                cx.notify();
            }
            RequestTabsEvent::OpenTabContextMenu { position, tab_id } => {
                this.context_menu = None;
                this.response_value_context_menu = None;
                this.tab_context_menu = Some((*position, tab_id.clone()));
                cx.notify();
            }
        });

        let resp_sub = cx.subscribe(&response_panel, |this, _, event, cx| match event {
            ResponsePanelEvent::OpenValueContextMenu(req) => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = Some(req.clone());
                cx.notify();
            }
        });

        Self {
            focus_handle: cx.focus_handle(),
            center_focus_handle: cx.focus_handle(),
            confirm_modal_focus: cx.focus_handle(),
            needs_confirm_modal_focus: false,
            collections_state,
            history_state,
            variables_state,
            tabs_state,
            request_state,
            runner_state,
            updater_state,
            sidebar,
            request_tabs,
            request_editor,
            response_panel,
            collection_vars_panel,
            vars_panel_dismissed: false,
            active_overview: None,
            history_detail: None,
            runner_view: None,
            context_menu: None,
            tab_context_menu: None,
            response_value_context_menu: None,
            curl_modal: None,
            variables_modal: None,
            pending_delete_var: None,
            pending_delete_request: None,
            pending_delete_collection: None,
            needs_center_focus: false,
            needs_url_focus: false,
            last_uncontained_focus: None,
            ui_rem_size: DEFAULT_UI_REM_SIZE,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            is_resizing_sidebar: false,
            sidebar_resize_origin_x: px(0.0),
            sidebar_resize_origin_width: DEFAULT_SIDEBAR_WIDTH,
            editor_height: DEFAULT_EDITOR_HEIGHT,
            is_resizing: false,
            resize_origin_y: px(0.0),
            resize_origin_height: DEFAULT_EDITOR_HEIGHT,
            _subscriptions: vec![
                req_sub,
                runner_sub,
                sidebar_sub,
                tabs_sub,
                resp_sub,
                vars_panel_sub,
                editor_obs,
                editor_sub,
                cols_obs,
                req_obs,
                tabs_obs,
                updater_obs,
                hist_obs,
            ],
            _modal_subscription: None,
            _vars_modal_subscription: None,
            _history_detail_subscription: None,
            _runner_view_subscription: None,
            _overview_subscription: None,
        }
    }

    fn active_collection_id_for_vars(&self, cx: &App) -> Option<String> {
        if let Some(overview) = &self.active_overview {
            return Some(overview.read(cx).collection_id().to_string());
        }
        if self.runner_view.is_some() || self.history_detail.is_some() {
            return None;
        }
        match self.tabs_state.read(cx).active_tab() {
            Some(tab) => match &tab.kind {
                TabKind::Collection { collection_id } => Some(collection_id.clone()),
                TabKind::Request => tab.collection_id.clone().or_else(|| {
                    self.request_state
                        .read(cx)
                        .active_collection_id()
                        .map(ToOwned::to_owned)
                }),
                TabKind::History { .. } => None,
            },
            None => None,
        }
    }

    fn sync_collection_vars_panel(&mut self, cx: &mut Context<Self>) {
        let active_col = self.active_collection_id_for_vars(cx);
        self.collection_vars_panel
            .update(cx, |panel, cx| panel.set_collection(active_col, cx));
    }

    fn active_collection_var_count(&self, cx: &App) -> usize {
        let Some(col_id) = self.active_collection_id_for_vars(cx) else {
            return 0;
        };
        self.collections_state
            .read(cx)
            .collection(&col_id)
            .map(|c| c.variables.len())
            .unwrap_or(0)
    }

    fn new_request_tab(
        &mut self,
        _: &NewRequestTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_col = self.active_collection_id_for_vars(cx);
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        self.active_overview = None;
        self._overview_subscription = None;
        self.close_history_detail(cx);
        self.close_runner_view(cx);
        let req = self.request_state.clone();
        self.tabs_state
            .update(cx, |tabs, cx| tabs.open_new_tab_in_collection(target_col, &req, cx));
        self.sync_collection_vars_panel(cx);
        self.request_editor.update(cx, |editor, cx| {
            editor.focus_url_input(window, cx);
        });
        cx.notify();
    }

    fn open_history_tab_for_entry(&mut self, entry_id: String, cx: &mut Context<Self>) {
        let (method, label) = self
            .history_state
            .read(cx)
            .entries()
            .iter()
            .find(|e| e.id == entry_id)
            .map(|e| {
                let name = if e.request_name.trim().is_empty() {
                    e.url.clone()
                } else {
                    e.request_name.clone()
                };
                (e.method, name)
            })
            .unwrap_or((crate::models::http::HttpMethod::Get, "History".to_string()));
        let req = self.request_state.clone();
        self.tabs_state.update(cx, |tabs, cx| {
            tabs.open_history_tab(entry_id.clone(), method, label, &req, cx);
        });
        self.sync_view_with_active_tab(cx);
    }

    fn sync_view_with_active_tab(&mut self, cx: &mut Context<Self>) {
        let active_kind = self
            .tabs_state
            .read(cx)
            .active_tab()
            .map(|tab| tab.kind.clone());
        match active_kind {
            Some(TabKind::Collection { collection_id }) => {
                self.close_history_detail(cx);
                self.open_collection_overview(collection_id, cx);
            }
            Some(TabKind::History { entry_id }) => {
                self.active_overview = None;
                self._overview_subscription = None;
                self.open_history_detail(entry_id, cx);
            }
            Some(TabKind::Request) | None => {
                self.active_overview = None;
                self._overview_subscription = None;
                self.close_history_detail(cx);
            }
        }
        self.sync_collection_vars_panel(cx);
    }

    fn open_runner(
        &mut self,
        collection_id: String,
        folder_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(collection) = self
            .collections_state
            .read(cx)
            .collection(&collection_id)
            .cloned()
        else {
            return;
        };
        self.active_overview = None;
        self.close_history_detail(cx);
        self.runner_state
            .update(cx, |r, cx| r.prepare(&collection, folder_id.as_deref(), cx));
        if self.runner_view.is_none() {
            let runner = self.runner_state.clone();
            let cols = self.collections_state.clone();
            let vars = self.variables_state.clone();
            let view = cx.new(|cx| RunnerView::new(runner, cols, vars, cx));
            let sub = cx.subscribe(&view, |this, _, event, cx| match event {
                RunnerViewEvent::Closed => {
                    this.close_runner_view(cx);
                    cx.notify();
                }
            });
            self.runner_view = Some(view);
            self._runner_view_subscription = Some(sub);
        }
        cx.notify();
    }

    fn close_runner_view(&mut self, _cx: &mut Context<Self>) {
        self.runner_view = None;
        self._runner_view_subscription = None;
    }

    fn prompt_import_collection(&self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Collection JSON".into()),
        });
        let cols = self.collections_state.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(path) = paths.into_iter().next()
            {
                cols.update(cx, |c, cx| {
                    c.import_collection_from_path(path, cx);
                });
            }
        })
        .detach();
    }

    fn open_history_detail(&mut self, entry_id: String, cx: &mut Context<Self>) {
        self.active_overview = None;
        self.history_state
            .update(cx, |h, cx| h.select_entry(entry_id, cx));
        if self.history_detail.is_none() {
            let hist = self.history_state.clone();
            let view = cx.new(|cx| HistoryDetailView::new(hist, cx));
            let sub = cx.subscribe(&view, |this, _, event, cx| match event {
                HistoryDetailEvent::ReopenInEditor(entry) => {
                    let req = this.request_state.clone();
                    let entry = entry.clone();
                    this.close_history_detail(cx);
                    this.tabs_state
                        .update(cx, |tabs, cx| tabs.open_history_entry(&entry, &req, cx));
                    cx.notify();
                }
                HistoryDetailEvent::Closed => {
                    let req = this.request_state.clone();
                    this.tabs_state
                        .update(cx, |tabs, cx| tabs.close_active_tab(&req, cx));
                    this.sync_view_with_active_tab(cx);
                    cx.notify();
                }
            });
            self.history_detail = Some(view);
            self._history_detail_subscription = Some(sub);
        }
        cx.notify();
    }

    fn close_history_detail(&mut self, cx: &mut Context<Self>) {
        self.history_detail = None;
        self._history_detail_subscription = None;
        self.history_state.update(cx, |h, cx| h.clear_selection(cx));
    }

    fn open_collection_overview(&mut self, collection_id: String, cx: &mut Context<Self>) {
        if let Some(overview) = &self.active_overview {
            overview.update(cx, |view, cx| view.set_collection(collection_id, cx));
        } else {
            let cols = self.collections_state.clone();
            let overview = cx.new(|cx| CollectionOverviewView::new(cols, collection_id, cx));
            let sub = cx.subscribe(&overview, |this, _, event, cx| match event {
                CollectionOverviewEvent::Modified(col_id) => {
                    this.tabs_state.update(cx, |tabs, cx| {
                        tabs.pin_collection_tab(col_id, cx);
                    });
                }
            });
            self.active_overview = Some(overview);
            self._overview_subscription = Some(sub);
        }
        cx.notify();
    }

    fn open_variables_modal(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        if self.variables_modal.is_some() {
            self.variables_modal = None;
            self._vars_modal_subscription = None;
            self.needs_center_focus = true;
            cx.notify();
            return;
        }
        if self.curl_modal.is_some() {
            self.curl_modal = None;
            self._modal_subscription = None;
        }
        let active_col = self.active_collection_id_for_vars(cx);
        let vars = self.variables_state.clone();
        let cols = self.collections_state.clone();
        let modal = cx.new(|cx| VariablesModalView::new(vars, cols, active_col, cx));
        let sub = cx.subscribe(&modal, |this, _, event, cx| match event {
            VariablesModalEvent::Closed => {
                this.variables_modal = None;
                this._vars_modal_subscription = None;
                this.needs_center_focus = true;
                cx.notify();
            }
        });
        self.variables_modal = Some(modal);
        self._vars_modal_subscription = Some(sub);
        cx.notify();
    }

    fn open_variables_modal_and_add_for_collection(
        &mut self,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        if self.curl_modal.is_some() {
            self.curl_modal = None;
            self._modal_subscription = None;
        }
        if let Some(modal) = &self.variables_modal {
            modal.update(cx, |m, cx| {
                m.select_collection_and_add_variable(collection_id, cx);
            });
            cx.notify();
            return;
        }
        let vars = self.variables_state.clone();
        let cols = self.collections_state.clone();
        let modal = cx.new(|cx| VariablesModalView::new(vars, cols, Some(collection_id), cx));
        let sub = cx.subscribe(&modal, |this, _, event, cx| match event {
            VariablesModalEvent::Closed => {
                this.variables_modal = None;
                this._vars_modal_subscription = None;
                this.needs_center_focus = true;
                cx.notify();
            }
        });
        modal.update(cx, |m, cx| m.add_variable(cx));
        self.variables_modal = Some(modal);
        self._vars_modal_subscription = Some(sub);
        cx.notify();
    }

    fn open_curl_import(&mut self, _: &OpenCurlImport, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        if self.curl_modal.is_some() {
            self.curl_modal = None;
            self._modal_subscription = None;
            self.needs_center_focus = true;
            cx.notify();
            return;
        }
        if self.variables_modal.is_some() {
            self.variables_modal = None;
            self._vars_modal_subscription = None;
        }
        let cols = self.collections_state.clone();
        let state = self.request_state.clone();
        let modal = cx.new(|cx| CurlImportModalView::new(cols, state, window, cx));
        let sub = cx.subscribe(&modal, |this, _, event, cx| match event {
            CurlImportModalEvent::Closed => {
                this.curl_modal = None;
                this._modal_subscription = None;
                this.needs_center_focus = true;
                cx.notify();
            }
            CurlImportModalEvent::Imported => {
                this.curl_modal = None;
                this._modal_subscription = None;
                this.active_overview = None;
                this._overview_subscription = None;
                this.close_history_detail(cx);
                this.close_runner_view(cx);
                let req = this.request_state.clone();
                this.tabs_state.update(cx, |tabs, cx| {
                    tabs.ensure_tab_for_current_request(&req, cx);
                });
                this.sync_collection_vars_panel(cx);
                this.needs_center_focus = true;
                cx.notify();
            }
            CurlImportModalEvent::ImportedCollection => {
                this.curl_modal = None;
                this._modal_subscription = None;
                this.needs_center_focus = true;
                cx.notify();
            }
            CurlImportModalEvent::PromptImportCollectionFile => {
                this.curl_modal = None;
                this._modal_subscription = None;
                this.prompt_import_collection(cx);
                cx.notify();
            }
        });
        self.curl_modal = Some(modal);
        self._modal_subscription = Some(sub);
        cx.notify();
    }

    fn focus_sidebar_search(
        &mut self,
        _: &FocusSidebarSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.focus_search(window, cx);
        });
    }

    fn close_active_tab(
        &mut self,
        _: &CloseActiveTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let req = self.request_state.clone();
        self.close_history_detail(cx);
        self.close_runner_view(cx);
        self.tabs_state
            .update(cx, |tabs, cx| tabs.close_active_tab(&req, cx));
        self.sync_view_with_active_tab(cx);
        window.focus(&self.center_focus_handle, cx);
        cx.notify();
    }

    fn delete_active_request(
        &mut self,
        _: &DeleteActiveRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.curl_modal.is_some()
            || self.variables_modal.is_some()
            || self.pending_delete_var.is_some()
            || self.pending_delete_request.is_some()
            || self.pending_delete_collection.is_some()
            || self.active_overview.is_some()
            || self.history_detail.is_some()
            || self.runner_view.is_some()
            || self.tabs_state.read(cx).tabs().is_empty()
        {
            return;
        }
        let (col_id, req_id, req_name) = {
            let req = self.request_state.read(cx);
            (
                req.active_collection_id().map(ToOwned::to_owned),
                req.active_request_id().map(ToOwned::to_owned),
                req.request_name().to_string(),
            )
        };
        if let Some(rid) = req_id {
            self.context_menu = None;
            self.tab_context_menu = None;
            self.response_value_context_menu = None;
            self.pending_delete_request = Some((col_id, rid, req_name));
            self.needs_confirm_modal_focus = true;
            window.focus(&self.confirm_modal_focus, cx);
            cx.notify();
        }
    }

    fn next_tab(&mut self, _: &NextTab, _window: &mut Window, cx: &mut Context<Self>) {
        let req = self.request_state.clone();
        self.close_history_detail(cx);
        self.close_runner_view(cx);
        self.tabs_state
            .update(cx, |tabs, cx| tabs.select_next_tab(&req, cx));
        self.sync_view_with_active_tab(cx);
        cx.notify();
    }

    fn prev_tab(&mut self, _: &PrevTab, _window: &mut Window, cx: &mut Context<Self>) {
        let req = self.request_state.clone();
        self.close_history_detail(cx);
        self.close_runner_view(cx);
        self.tabs_state
            .update(cx, |tabs, cx| tabs.select_prev_tab(&req, cx));
        self.sync_view_with_active_tab(cx);
        cx.notify();
    }

    fn close_modal(&mut self, _: &CloseModal, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.context_menu.take().is_some() {
            changed = true;
        }
        if self.tab_context_menu.take().is_some() {
            changed = true;
        }
        if self.response_value_context_menu.take().is_some() {
            changed = true;
        }
        if self.pending_delete_var.take().is_some() {
            changed = true;
        }
        if self.pending_delete_request.take().is_some() {
            changed = true;
        }
        if self.pending_delete_collection.take().is_some() {
            changed = true;
        }
        if self.curl_modal.is_some() {
            self.curl_modal = None;
            self._modal_subscription = None;
            changed = true;
        }
        if self.variables_modal.is_some() {
            self.variables_modal = None;
            self._vars_modal_subscription = None;
            changed = true;
        }
        if self.sidebar.read(cx).is_renaming_any() {
            self.sidebar.update(cx, |s, cx| s.cancel_rename(cx));
            changed = true;
        }
        let search_focused = self.sidebar.read(cx).is_search_focused(window, cx);
        if changed || search_focused {
            window.focus(&self.center_focus_handle, cx);
            cx.notify();
        }
    }

    fn send_request(&mut self, _: &SendRequest, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(modal) = &self.curl_modal {
            modal.update(cx, |m, cx| m.import(cx));
            return;
        }
        if self.variables_modal.is_some()
            || self.active_overview.is_some()
            || self.history_detail.is_some()
            || self.runner_view.is_some()
            || self.tabs_state.read(cx).tabs().is_empty()
        {
            return;
        }
        self.tabs_state.update(cx, |tabs, cx| {
            tabs.pin_active_tab(cx);
        });
        let (col_id, req_id) = {
            let s = self.request_state.read(cx);
            (
                s.active_collection_id().map(ToOwned::to_owned),
                s.active_request_id().map(ToOwned::to_owned),
            )
        };
        let globals = self.variables_state.read(cx).globals().to_vec();
        let (col_vars, ancestors, ancestor_scripts) = if let Some(cid) = &col_id {
            let cols = self.collections_state.read(cx);
            let anc = req_id
                .as_deref()
                .map(|rid| cols.ancestor_auths_for_request(cid, rid))
                .unwrap_or_default();
            let scripts = req_id
                .as_deref()
                .map(|rid| cols.ancestor_scripts_for_request(cid, rid))
                .unwrap_or_default();
            (cols.collection_variables(cid), anc, scripts)
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };
        self.request_state.update(cx, |state, cx| {
            state.send_with_scripts(&globals, &col_vars, &ancestors, &ancestor_scripts, cx);
        });
    }

    fn save_request(&mut self, _: &SaveRequest, _window: &mut Window, cx: &mut Context<Self>) {
        if self.active_overview.is_some()
            || self.history_detail.is_some()
            || self.runner_view.is_some()
            || self.curl_modal.is_some()
            || self.variables_modal.is_some()
            || self.pending_delete_var.is_some()
            || self.pending_delete_request.is_some()
            || self.pending_delete_collection.is_some()
            || self
                .tabs_state
                .read(cx)
                .active_tab()
                .is_none_or(|tab| tab.kind != TabKind::Request)
        {
            return;
        }
        let req_state = self.request_state.clone();
        self.collections_state.update(cx, |cols, cx| {
            cols.save_current_request(&req_state, cx);
        });
        self.request_editor.update(cx, |editor, cx| {
            editor.mark_saved_feedback(cx);
        });
    }

    fn reconcile_after_tree_undo_redo(&mut self, cx: &mut Context<Self>) {
        let cols_ref = self.collections_state.read(cx).clone_lookup_table();
        self.tabs_state.update(cx, |tabs, cx| {
            tabs.reconcile_request_collections(|rid| cols_ref.get(rid).cloned(), cx);
        });
        let active_req_id = self
            .request_state
            .read(cx)
            .active_request_id()
            .map(ToOwned::to_owned);
        if let Some(rid) = active_req_id
            && let Some(new_cid) = cols_ref.get(&rid).cloned()
        {
            self.request_state.update(cx, |req, cx| {
                req.sync_moved_collection(&[rid], new_cid.as_deref(), cx);
            });
        }
        self.sync_collection_vars_panel(cx);
        cx.notify();
    }

    fn workspace_undo(&mut self, _: &WorkspaceUndo, _window: &mut Window, cx: &mut Context<Self>) {
        if self.collections_state.update(cx, |cols, cx| cols.undo_tree(cx)) {
            self.reconcile_after_tree_undo_redo(cx);
        }
    }

    fn workspace_redo(&mut self, _: &WorkspaceRedo, _window: &mut Window, cx: &mut Context<Self>) {
        if self.collections_state.update(cx, |cols, cx| cols.redo_tree(cx)) {
            self.reconcile_after_tree_undo_redo(cx);
        }
    }

    fn execute_pending_delete_modal(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some((col_id, req_id, _)) = self.pending_delete_request.take() {
            self.sidebar.update(cx, |s, cx| {
                s.delete_node_item(col_id, req_id, cx);
            });
            self.needs_center_focus = true;
            cx.notify();
            true
        } else if let Some((col_id, _)) = self.pending_delete_collection.take() {
            if self
                .active_overview
                .as_ref()
                .is_some_and(|ov| ov.read(cx).collection_id() == col_id)
            {
                self.active_overview = None;
                self._overview_subscription = None;
            }
            self.sidebar.update(cx, |s, cx| {
                s.delete_collection_item(col_id, cx);
            });
            self.needs_center_focus = true;
            cx.notify();
            true
        } else if let Some((col_id, var_id, _)) = self.pending_delete_var.take() {
            self.collections_state.update(cx, |cols, cx| {
                cols.remove_collection_variable(&col_id, &var_id, cx);
            });
            self.needs_center_focus = true;
            cx.notify();
            true
        } else {
            false
        }
    }

    fn confirm_delete_modal(
        &mut self,
        _: &ConfirmDeleteModal,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.execute_pending_delete_modal(cx) {
            cx.propagate();
        }
    }

    fn toggle_variables_shortcut(
        &mut self,
        _: &ToggleVariablesShortcut,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_collection_var_count(cx) > 0 && self.vars_panel_dismissed {
            self.vars_panel_dismissed = false;
            cx.notify();
        } else {
            self.open_variables_modal(cx);
        }
    }

    fn close_vars_panel_shortcut(
        &mut self,
        _: &CloseVarsPanelShortcut,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.vars_panel_dismissed {
            self.vars_panel_dismissed = true;
            cx.notify();
        }
    }

    fn rename_active_request(
        &mut self,
        _: &RenameActiveRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.update(cx, |s, cx| {
            s.start_rename_active_request(window, cx);
        });
    }

    fn duplicate_active_request(
        &mut self,
        _: &DuplicateActiveRequest,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (col_id, req_id) = {
            let req = self.request_state.read(cx);
            (
                req.active_collection_id().map(ToOwned::to_owned),
                req.active_request_id().map(ToOwned::to_owned),
            )
        };
        if let Some(req_id) = req_id {
            self.sidebar.update(cx, |s, cx| {
                s.duplicate_and_open_request(col_id, req_id, cx);
            });
        }
    }

    fn copy_saved_request_as_curl(
        &self,
        collection_id: Option<&str>,
        request_id: &str,
        cx: &mut Context<Self>,
    ) {
        let cols = self.collections_state.read(cx);
        let globals = self.variables_state.read(cx).globals().to_vec();
        let (saved, col_vars, ancestors) = match collection_id {
            Some(cid) => {
                let Some(col) = cols.collection(cid) else {
                    return;
                };
                let Some(req) = col.find_request(request_id) else {
                    return;
                };
                (
                    req.clone(),
                    col.variables.clone(),
                    col.ancestor_auths_for_request(request_id),
                )
            }
            None => {
                let Some(req) = cols.root_request(request_id) else {
                    return;
                };
                (req.clone(), Vec::new(), Vec::new())
            }
        };
        let raw = variables::build_raw_request(&saved.request);
        let resolved = variables::finalize_request_for_send(
            &raw,
            &saved.request.auth,
            &globals,
            &col_vars,
            &ancestors,
        );
        cx.write_to_clipboard(ClipboardItem::new_string(curl::generate_curl(&resolved)));
    }

    fn prompt_export_collection(
        &self,
        collection_id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let suggested = suggest_filename(&name);
        let receiver = cx.prompt_for_new_path(&dir, Some(&suggested));
        let cols = self.collections_state.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(path))) = receiver.await {
                cols.update(cx, |c, cx| {
                    c.export_collection_to_path(&collection_id, path, cx);
                });
            }
        })
        .detach();
    }

    fn prompt_export_request(
        &self,
        collection_id: Option<String>,
        request_id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let suggested = suggest_filename(&name);
        let receiver = cx.prompt_for_new_path(&dir, Some(&suggested));
        let cols = self.collections_state.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(path))) = receiver.await {
                cols.update(cx, |c, cx| match &collection_id {
                    Some(cid) => c.export_request_to_path(cid, &request_id, path, cx),
                    None => c.export_root_request_to_path(&request_id, path, cx),
                });
            }
        })
        .detach();
    }

    fn menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .id(SharedString::from(id))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .text_xs()
            .text_color(if danger {
                theme::danger()
            } else {
                theme::text_primary()
            })
            .hover(|s| {
                s.bg(if danger {
                    theme::danger_bg()
                } else {
                    theme::bg_elevated()
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                on_click(this, window, cx);
                cx.notify();
            }))
            .child(label);
        if let Some(hint) = shortcut {
            row = row.child(div().text_color(theme::text_muted()).child(hint));
        }
        row.into_any_element()
    }

    fn global_zoom_in(&mut self, _: &GlobalZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.ui_rem_size + UI_REM_STEP).clamp(MIN_UI_REM_SIZE, MAX_UI_REM_SIZE);
        if (next - self.ui_rem_size).abs() > f32::EPSILON {
            self.ui_rem_size = next;
            window.set_rem_size(px(self.ui_rem_size));
            cx.notify();
        }
    }

    fn global_zoom_out(&mut self, _: &GlobalZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.ui_rem_size - UI_REM_STEP).clamp(MIN_UI_REM_SIZE, MAX_UI_REM_SIZE);
        if (next - self.ui_rem_size).abs() > f32::EPSILON {
            self.ui_rem_size = next;
            window.set_rem_size(px(self.ui_rem_size));
            cx.notify();
        }
    }

    fn global_zoom_reset(
        &mut self,
        _: &GlobalZoomReset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.ui_rem_size - DEFAULT_UI_REM_SIZE).abs() > f32::EPSILON {
            self.ui_rem_size = DEFAULT_UI_REM_SIZE;
            window.set_rem_size(px(self.ui_rem_size));
            cx.notify();
        }
    }

    fn render_response_value_context_menu(
        &self,
        req: ResponseContextMenuRequest,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = [
            req.copy_selection.is_some(),
            req.copy_value.is_some(),
            req.copy_object.is_some(),
            req.copy_key.is_some(),
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
        .max(1);
        let menu_height = 12.0 + (count as f32 * 30.0);
        let clamped = clamp_menu_position(req.position, 180.0, menu_height, viewport);
        let mut card = div()
            .id("response-value-context-menu")
            .absolute()
            .left(clamped.x)
            .top(clamped.y)
            .min_w(px(170.0))
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if let Some(selection) = req.copy_selection {
            card = card.child(self.menu_item(
                "ctx-resp-copy-selection",
                "Copy selection",
                Some("Ctrl+C"),
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(selection.clone()));
                    this.response_panel
                        .update(cx, |p, cx| p.notify_copied("Copied selection", cx));
                    this.response_value_context_menu = None;
                },
                cx,
            ));
        }
        if let Some(value) = req.copy_value {
            card = card.child(self.menu_item(
                "ctx-resp-copy-value",
                "Copy value",
                None,
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    this.response_panel
                        .update(cx, |p, cx| p.notify_copied("Copied value", cx));
                    this.response_value_context_menu = None;
                },
                cx,
            ));
        }
        if let Some(obj) = req.copy_object {
            card = card.child(self.menu_item(
                "ctx-resp-copy-object",
                "Copy object",
                None,
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(obj.clone()));
                    this.response_panel
                        .update(cx, |p, cx| p.notify_copied("Copied object", cx));
                    this.response_value_context_menu = None;
                },
                cx,
            ));
        }
        if let Some(key) = req.copy_key {
            card = card.child(self.menu_item(
                "ctx-resp-copy-key",
                "Copy field name",
                None,
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(key.clone()));
                    this.response_panel
                        .update(cx, |p, cx| p.notify_copied("Copied field name", cx));
                    this.response_value_context_menu = None;
                },
                cx,
            ));
        }

        div()
            .id("response-value-context-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.response_value_context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.response_value_context_menu = None;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn render_tab_context_menu(
        &self,
        position: Point<Pixels>,
        tab_id: Option<String>,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu_height = if tab_id.is_some() { 104.0 } else { 44.0 };
        let clamped = clamp_menu_position(position, 190.0, menu_height, viewport);
        let mut card = div()
            .id("tab-context-menu")
            .absolute()
            .left(clamped.x)
            .top(clamped.y)
            .min_w(px(180.0))
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if let Some(id) = tab_id {
            let id_close = id.clone();
            let id_others = id;
            card = card
                .child(self.menu_item(
                    "ctx-tab-close",
                    "Close Tab",
                    None,
                    false,
                    move |this, window, cx| {
                        let req = this.request_state.clone();
                        this.tabs_state
                            .update(cx, |tabs, cx| tabs.close_tab(&id_close, &req, cx));
                        this.sync_view_with_active_tab(cx);
                        window.focus(&this.center_focus_handle, cx);
                    },
                    cx,
                ))
                .child(self.menu_item(
                    "ctx-tab-close-others",
                    "Close Other Tabs",
                    None,
                    false,
                    move |this, window, cx| {
                        let req = this.request_state.clone();
                        this.tabs_state
                            .update(cx, |tabs, cx| tabs.close_other_tabs(&id_others, &req, cx));
                        this.sync_view_with_active_tab(cx);
                        window.focus(&this.center_focus_handle, cx);
                    },
                    cx,
                ));
        }

        card = card.child(self.menu_item(
            "ctx-tab-close-all",
            "Close All Tabs",
            None,
            true,
            |this, window, cx| {
                let req = this.request_state.clone();
                this.tabs_state
                    .update(cx, |tabs, cx| tabs.close_all_tabs(&req, cx));
                this.sync_view_with_active_tab(cx);
                window.focus(&this.center_focus_handle, cx);
            },
            cx,
        ));

        div()
            .id("tab-context-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.tab_context_menu = None;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                this.tab_context_menu = None;
                cx.notify();
            }))
            .child(card)
            .into_any_element()
    }

    fn render_context_menu(
        &self,
        position: Point<Pixels>,
        target: SidebarContextTarget,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu_height = match &target {
            SidebarContextTarget::Request { .. } => 240.0,
            SidebarContextTarget::Folder { .. } => 212.0,
            SidebarContextTarget::Collection { .. } => 268.0,
            SidebarContextTarget::HistoryEntry { .. } => 82.0,
        };
        let clamped = clamp_menu_position(position, 230.0, menu_height, viewport);
        let divider = || {
            div()
                .h(px(1.0))
                .w_full()
                .my(px(3.0))
                .bg(theme::border_default())
        };

        let mut card = div()
            .id("sidebar-context-menu")
            .absolute()
            .left(clamped.x)
            .top(clamped.y)
            .min_w(px(210.0))
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        match target {
            SidebarContextTarget::Request {
                collection_id,
                request_id,
                name,
            } => {
                let (c1, r1, n1) = (collection_id.clone(), request_id.clone(), name.clone());
                let (c2, r2) = (collection_id.clone(), request_id.clone());
                let (c_curl, r_curl) = (collection_id.clone(), request_id.clone());
                let (c3, r3, n3) = (collection_id.clone(), request_id.clone(), name.clone());
                let (c4, n4) = (collection_id.clone(), name.clone());
                let (c5, r5) = (collection_id, request_id);
                card = card
                    .child(self.menu_item(
                        "ctx-req-copy-curl",
                        "Copy as cURL",
                        None,
                        false,
                        move |this, _, cx| {
                            this.copy_saved_request_as_curl(c_curl.as_deref(), &r_curl, cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-req-rename",
                        "Rename",
                        Some("Ctrl+E"),
                        false,
                        move |this, window, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.start_rename_target(
                                    c1.clone(),
                                    Some(r1.clone()),
                                    n1.clone(),
                                    window,
                                    cx,
                                );
                            });
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-req-dup",
                        "Duplicate",
                        Some("Ctrl+D"),
                        false,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.duplicate_and_open_request(c2.clone(), r2.clone(), cx);
                            });
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-req-export",
                        "Export Request (JSON)",
                        None,
                        false,
                        move |this, _, cx| {
                            this.prompt_export_request(c3.clone(), r3.clone(), n3.clone(), cx);
                        },
                        cx,
                    ));
                if let Some(col_id) = c4 {
                    card = card.child(self.menu_item(
                        "ctx-req-export-col",
                        "Export Collection (JSON)",
                        None,
                        false,
                        move |this, _, cx| {
                            this.prompt_export_collection(col_id.clone(), n4.clone(), cx);
                        },
                        cx,
                    ));
                }
                card = card
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-req-delete",
                        "Delete",
                        Some("Ctrl+Del"),
                        true,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.delete_node_item(c5.clone(), r5.clone(), cx);
                            });
                        },
                        cx,
                    ));
            }
            SidebarContextTarget::Folder {
                collection_id,
                folder_id,
                name,
            } => {
                let (c1, f1) = (collection_id.clone(), folder_id.clone());
                let (c2, f2) = (collection_id.clone(), folder_id.clone());
                let (c_run, f_run) = (collection_id.clone(), folder_id.clone());
                let (c3, f3, n3) = (collection_id.clone(), folder_id.clone(), name.clone());
                let (c4, n4) = (collection_id.clone(), name.clone());
                let (c5, f5) = (collection_id, folder_id);
                card = card
                    .child(self.menu_item(
                        "ctx-fld-run",
                        "Run Folder",
                        None,
                        false,
                        move |this, _, cx| {
                            this.open_runner(c_run.clone(), Some(f_run.clone()), cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-fld-new-req",
                        "New Request",
                        None,
                        false,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.create_and_open_request(c1.clone(), Some(f1.clone()), cx);
                            });
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-fld-new-fld",
                        "New Folder",
                        None,
                        false,
                        move |this, window, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.create_folder_and_rename(
                                    c2.clone(),
                                    Some(f2.clone()),
                                    window,
                                    cx,
                                );
                            });
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-fld-rename",
                        "Rename",
                        None,
                        false,
                        move |this, window, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.start_rename_target(
                                    Some(c3.clone()),
                                    Some(f3.clone()),
                                    n3.clone(),
                                    window,
                                    cx,
                                );
                            });
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-fld-export-col",
                        "Export Collection (JSON)",
                        None,
                        false,
                        move |this, _, cx| {
                            this.prompt_export_collection(c4.clone(), n4.clone(), cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-fld-delete",
                        "Delete",
                        None,
                        true,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.delete_node_item(Some(c5.clone()), f5.clone(), cx);
                            });
                        },
                        cx,
                    ));
            }
            SidebarContextTarget::Collection {
                collection_id,
                name,
            } => {
                let c0 = collection_id.clone();
                let c_fold_check = collection_id.clone();
                let c_run = collection_id.clone();
                let c1 = collection_id.clone();
                let c2 = collection_id.clone();
                let (c3, n3) = (collection_id.clone(), name.clone());
                let (c4, n4) = (collection_id.clone(), name.clone());
                let c5 = collection_id;
                card = card
                    .child(self.menu_item(
                        "ctx-col-run",
                        "Run Collection",
                        None,
                        false,
                        move |this, _, cx| {
                            this.open_runner(c_run.clone(), None, cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-col-overview",
                        "Overview",
                        None,
                        false,
                        move |this, _, cx| {
                            let name = this
                                .collections_state
                                .read(cx)
                                .collection(&c0)
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| "Collection".to_string());
                            let req = this.request_state.clone();
                            this.tabs_state.update(cx, |tabs, cx| {
                                tabs.open_collection_tab(c0.clone(), name, &req, cx);
                            });
                            this.open_collection_overview(c0.clone(), cx);
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-col-new-req",
                        "New Request",
                        None,
                        false,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.create_and_open_request(c1.clone(), None, cx);
                            });
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-col-new-fld",
                        "New Folder",
                        None,
                        false,
                        move |this, window, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.create_folder_and_rename(c2.clone(), None, window, cx);
                            });
                        },
                        cx,
                    ))
                    .child(self.menu_item(
                        "ctx-col-rename",
                        "Rename",
                        None,
                        false,
                        move |this, window, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.start_rename_target(Some(c3.clone()), None, n3.clone(), window, cx);
                            });
                        },
                        cx,
                    ));
                if self.sidebar.read(cx).has_folders(&c_fold_check, cx) {
                    let should_collapse = self
                        .sidebar
                        .read(cx)
                        .has_any_expanded_folder(&c_fold_check, cx);
                    let c_fold = c_fold_check.clone();
                    card = card.child(self.menu_item(
                        "ctx-col-toggle-folders",
                        if should_collapse {
                            "Collapse All Folders"
                        } else {
                            "Expand All Folders"
                        },
                        None,
                        false,
                        move |this, _, cx| {
                            this.sidebar.update(cx, |s, cx| {
                                s.set_all_folders_collapsed(&c_fold, should_collapse, cx);
                            });
                        },
                        cx,
                    ));
                }
                card = card.child(divider())
                    .child(self.menu_item(
                        "ctx-col-export",
                        "Export Collection (JSON)",
                        None,
                        false,
                        move |this, _, cx| {
                            this.prompt_export_collection(c4.clone(), n4.clone(), cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-col-delete",
                        "Delete",
                        None,
                        true,
                        move |this, _, cx| {
                            this.pending_delete_collection = Some((c5.clone(), name.clone()));
                            this.needs_confirm_modal_focus = true;
                            cx.notify();
                        },
                        cx,
                    ));
            }
            SidebarContextTarget::HistoryEntry { id } => {
                let id_inspect = id.clone();
                let id_del = id;
                card = card
                    .child(self.menu_item(
                        "ctx-hist-inspect",
                        "Inspect",
                        None,
                        false,
                        move |this, _, cx| {
                            this.open_history_tab_for_entry(id_inspect.clone(), cx);
                        },
                        cx,
                    ))
                    .child(divider())
                    .child(self.menu_item(
                        "ctx-hist-delete",
                        "Delete",
                        None,
                        true,
                        move |this, _, cx| {
                            let req = this.request_state.clone();
                            this.tabs_state.update(cx, |tabs, cx| {
                                tabs.close_deleted_history(&id_del, &req, cx);
                            });
                            if this.history_state.read(cx).selected_id() == Some(id_del.as_str()) {
                                this.close_history_detail(cx);
                            }
                            this.history_state
                                .update(cx, |h, cx| h.delete_entry(&id_del, cx));
                            this.sync_view_with_active_tab(cx);
                        },
                        cx,
                    ));
            }
        }

        div()
            .id("context-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
            .child(card)
            .into_any_element()
    }

    fn set_editor_height(&mut self, height: f32, cx: &mut Context<Self>) {
        let clamped = height.clamp(MIN_EDITOR_HEIGHT, MAX_EDITOR_HEIGHT);
        self.editor_height = clamped;
        self.request_editor.update(cx, |editor, cx| {
            editor.set_editor_height(clamped, cx);
        });
        cx.notify();
    }

    fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let clamped = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        if (self.sidebar_width - clamped).abs() > f32::EPSILON {
            self.sidebar_width = clamped;
            cx.notify();
        }
    }

    fn on_sidebar_resize_start(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_resizing_sidebar = true;
        self.sidebar_resize_origin_x = event.position.x;
        self.sidebar_resize_origin_width = self.sidebar_width;
        cx.notify();
    }

    fn on_resize_start(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_resizing = true;
        self.resize_origin_y = event.position.y;
        self.resize_origin_height = self.editor_height;
        cx.notify();
    }

    fn on_resize_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_resizing {
            let delta = f32::from(event.position.y - self.resize_origin_y);
            self.set_editor_height(self.resize_origin_height + delta, cx);
            return;
        }
        if self.is_resizing_sidebar {
            let scale = self.ui_rem_size / DEFAULT_UI_REM_SIZE;
            let delta = f32::from(event.position.x - self.sidebar_resize_origin_x) / scale;
            self.set_sidebar_width(self.sidebar_resize_origin_width + delta, cx);
        }
    }

    fn on_resize_end(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.is_resizing {
            self.is_resizing = false;
            changed = true;
        }
        if self.is_resizing_sidebar {
            self.is_resizing_sidebar = false;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn render_delete_var_modal(
        &self,
        collection_id: String,
        variable_id: String,
        variable_key: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = if variable_key.trim().is_empty() {
            "this variable".to_string()
        } else {
            format!("{{{{{variable_key}}}}}")
        };

        let card = div()
            .id("delete-var-card")
            .w(px(380.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::text_primary())
                    .child("Delete Variable"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .child("Remove")
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_color(theme::text_primary())
                            .child(label),
                    )
                    .child("from this collection?"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("delete-var-cancel")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_xs()
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_delete_var = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("delete-var-confirm")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::danger())
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::danger_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.collections_state.update(cx, |cols, cx| {
                                    cols.remove_collection_variable(
                                        &collection_id,
                                        &variable_id,
                                        cx,
                                    );
                                });
                                this.pending_delete_var = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Delete"),
                    ),
            );

        div()
            .id("delete-var-backdrop")
            .key_context("ConfirmDeleteModal")
            .track_focus(&self.confirm_modal_focus)
            .on_action(cx.listener(Self::confirm_delete_modal))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pending_delete_var = None;
                    this.needs_center_focus = true;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn render_delete_request_modal(
        &self,
        collection_id: Option<String>,
        request_id: String,
        request_name: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let suffix = if collection_id.is_some() {
            "from this collection?"
        } else {
            "from your saved requests?"
        };
        let card = div()
            .id("delete-req-card")
            .w(px(380.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::text_primary())
                    .child("Delete Request"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .child("Delete")
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child(request_name),
                    )
                    .child(suffix),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("delete-req-cancel")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_xs()
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_delete_request = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("delete-req-confirm")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::danger())
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::danger_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sidebar.update(cx, |s, cx| {
                                    s.delete_node_item(
                                        collection_id.clone(),
                                        request_id.clone(),
                                        cx,
                                    );
                                });
                                this.pending_delete_request = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Delete"),
                    ),
            );

        div()
            .id("delete-req-backdrop")
            .key_context("ConfirmDeleteModal")
            .track_focus(&self.confirm_modal_focus)
            .on_action(cx.listener(Self::confirm_delete_modal))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pending_delete_request = None;
                    this.needs_center_focus = true;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn render_delete_collection_modal(
        &self,
        collection_id: String,
        collection_name: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = div()
            .id("delete-col-card")
            .w(px(380.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::text_primary())
                    .child("Delete Collection"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .child("Delete")
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child(collection_name),
                    )
                    .child("and all of its requests?"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("delete-col-cancel")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_xs()
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_delete_collection = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("delete-col-confirm")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::danger())
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .hover(|s| s.bg(theme::danger_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this
                                    .active_overview
                                    .as_ref()
                                    .is_some_and(|ov| ov.read(cx).collection_id() == collection_id)
                                {
                                    this.active_overview = None;
                                    this._overview_subscription = None;
                                }
                                this.sidebar.update(cx, |s, cx| {
                                    s.delete_collection_item(collection_id.clone(), cx);
                                });
                                this.pending_delete_collection = None;
                                this.needs_center_focus = true;
                                cx.notify();
                            }))
                            .child("Delete"),
                    ),
            );

        div()
            .id("delete-col-backdrop")
            .key_context("ConfirmDeleteModal")
            .track_focus(&self.confirm_modal_focus)
            .on_action(cx.listener(Self::confirm_delete_modal))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pending_delete_collection = None;
                    this.needs_center_focus = true;
                    cx.notify();
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn render_update_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let updater = self.updater_state.read(cx);
        if updater.is_dismissed() {
            return None;
        }
        let current = env!("CARGO_PKG_VERSION");
        let (title, body, action_el) = match updater.status() {
            UpdateStatus::Available(release) => (
                format!("Update available: v{}", release.version),
                format!("Current version: v{current} ({})", release.asset.name),
                Some(
                    div()
                        .id("update-download-btn")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(theme::accent_primary())
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .hover(|s| s.bg(theme::accent_primary_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.updater_state.update(cx, |u, cx| u.download_update(cx));
                        }))
                        .child("Update")
                        .into_any_element(),
                ),
            ),
            UpdateStatus::Downloading(release) => (
                format!("Downloading v{}...", release.version),
                release.asset.name.clone(),
                None,
            ),
            UpdateStatus::Downloaded { release, path } => (
                format!("Downloaded v{}", release.version),
                format!("Saved to {}", path.display()),
                None,
            ),
            UpdateStatus::Error { release, message } => (
                release
                    .as_ref()
                    .map(|r| format!("Update failed (v{})", r.version))
                    .unwrap_or_else(|| "Update failed".to_string()),
                message.clone(),
                release.as_ref().map(|_| {
                    div()
                        .id("update-retry-btn")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(theme::accent_primary())
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.updater_state.update(cx, |u, cx| u.download_update(cx));
                        }))
                        .child("Retry")
                        .into_any_element()
                }),
            ),
            UpdateStatus::Idle | UpdateStatus::Checking | UpdateStatus::UpToDate => {
                return None;
            }
        };

        let mut card = div()
            .id("update-toast")
            .absolute()
            .right(px(16.0))
            .bottom(px(16.0))
            .w(px(320.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(14.0))
            .rounded(px(10.0))
            .bg(theme::bg_elevated())
            .border_1()
            .border_color(theme::accent_primary())
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_primary())
                            .child(title),
                    )
                    .child(
                        div()
                            .id("update-dismiss-btn")
                            .w(px(20.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.updater_state.update(cx, |u, cx| u.dismiss(cx));
                            }))
                            .child(icon(IconName::Close, 12.0, theme::text_muted())),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child(body),
            );

        if let Some(btn) = action_el {
            card = card.child(div().flex().flex_row().justify_end().child(btn));
        }

        Some(card.into_any_element())
    }

    fn render_welcome_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let shortcut_row = |id: &'static str, label: &'static str, keys: &'static str| {
            div()
                .id(SharedString::from(id))
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(12.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .text_xs()
                .child(div().text_color(theme::text_muted()).child(label))
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_default())
                        .font_family(theme::mono_font())
                        .text_color(theme::text_primary())
                        .child(keys),
                )
        };

        let center_content = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(24.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(44.0))
                            .h(px(44.0))
                            .rounded(px(12.0))
                            .bg(theme::accent_primary())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::bg_app())
                            .child("R"),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_primary())
                            .child("Rustman"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Fast, local HTTP & API client"),
                    ),
            )
            .child(
                div()
                    .w(px(320.0))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        shortcut_row("welcome-new-req", "New Request", "Ctrl + N")
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_request_tab(&NewRequestTab, window, cx);
                            })),
                    )
                    .child(
                        shortcut_row("welcome-import", "Import cURL / Collection", "Ctrl + O")
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_curl_import(&OpenCurlImport, window, cx);
                            })),
                    )
                    .child(
                        shortcut_row("welcome-search", "Search Requests", "Ctrl + F")
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_sidebar_search(&FocusSidebarSearch, window, cx);
                            })),
                    ),
            );

        let footer = div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .text_xs()
            .text_color(theme::text_muted())
            .child(env!("CARGO_PKG_VERSION"))
            .child(
                div()
                    .id("welcome-repo-link")
                    .cursor_pointer()
                    .text_color(theme::text_muted())
                    .hover(|s| s.text_color(theme::text_primary()).underline())
                    .on_click(|_, _, cx| {
                        cx.open_url("https://github.com/lorenzolpandolfo/rustman");
                    })
                    .child("Repository"),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(24.0))
            .child(center_content)
            .child(footer)
            .into_any_element()
    }

    #[cfg(test)]
    pub fn request_state(&self) -> &Entity<RequestState> {
        &self.request_state
    }

    #[cfg(test)]
    pub fn collections_state(&self) -> &Entity<CollectionsState> {
        &self.collections_state
    }

    #[cfg(test)]
    pub fn history_state(&self) -> &Entity<HistoryState> {
        &self.history_state
    }

    #[cfg(test)]
    pub fn variables_state(&self) -> &Entity<VariablesState> {
        &self.variables_state
    }

    #[cfg(test)]
    pub fn tabs_state(&self) -> &Entity<TabsState> {
        &self.tabs_state
    }

    #[cfg(test)]
    pub fn sidebar(&self) -> &Entity<SidebarView> {
        &self.sidebar
    }

    #[cfg(test)]
    pub fn runner_state(&self) -> &Entity<RunnerState> {
        &self.runner_state
    }

    #[cfg(test)]
    pub fn curl_modal(&self) -> Option<&Entity<CurlImportModalView>> {
        self.curl_modal.as_ref()
    }

    #[cfg(test)]
    pub fn variables_modal(&self) -> Option<&Entity<VariablesModalView>> {
        self.variables_modal.as_ref()
    }

    #[cfg(test)]
    pub fn editor_height(&self) -> f32 {
        self.editor_height
    }

    #[cfg(test)]
    pub fn active_overview(&self) -> Option<&Entity<CollectionOverviewView>> {
        self.active_overview.as_ref()
    }

    #[cfg(test)]
    pub fn ui_rem_size(&self) -> f32 {
        self.ui_rem_size
    }

    #[cfg(test)]
    pub fn response_panel(&self) -> &Entity<ResponsePanelView> {
        &self.response_panel
    }

    #[cfg(test)]
    pub fn request_editor(&self) -> &Entity<RequestEditorView> {
        &self.request_editor
    }

    #[cfg(test)]
    pub fn has_response_value_context_menu(&self) -> bool {
        self.response_value_context_menu.is_some()
    }

    #[cfg(test)]
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
    }

    #[cfg(test)]
    pub fn is_showing_welcome(&self, cx: &App) -> bool {
        self.runner_view.is_none()
            && self.history_detail.is_none()
            && self.active_overview.is_none()
            && self.tabs_state.read(cx).tabs().is_empty()
    }

    #[cfg(test)]
    pub fn collection_vars_panel(&self) -> &Entity<CollectionVarsPanelView> {
        &self.collection_vars_panel
    }

    #[cfg(test)]
    pub fn is_collection_vars_panel_visible(&self, cx: &App) -> bool {
        self.active_collection_var_count(cx) > 0 && !self.vars_panel_dismissed
    }

    #[cfg(test)]
    pub fn is_center_focused(&self, window: &Window) -> bool {
        self.center_focus_handle.is_focused(window)
    }

    #[cfg(test)]
    pub fn has_pending_delete_var(&self) -> bool {
        self.pending_delete_var.is_some()
    }

    #[cfg(test)]
    pub fn has_pending_delete_request(&self) -> bool {
        self.pending_delete_request.is_some()
    }

    #[cfg(test)]
    pub fn has_pending_delete_collection(&self) -> bool {
        self.pending_delete_collection.is_some()
    }

    #[cfg(test)]
    pub fn confirm_pending_delete_request(&mut self, cx: &mut Context<Self>) {
        self.execute_pending_delete_modal(cx);
    }

    #[cfg(test)]
    pub fn confirm_pending_delete_var(&mut self, cx: &mut Context<Self>) {
        if let Some((col_id, var_id, _)) = self.pending_delete_var.take() {
            self.collections_state.update(cx, |cols, cx| {
                cols.remove_collection_variable(&col_id, &var_id, cx);
            });
            cx.notify();
        }
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_confirm_modal_focus {
            self.needs_confirm_modal_focus = false;
            window.focus(&self.confirm_modal_focus, cx);
        } else if self.needs_url_focus {
            self.needs_url_focus = false;
            self.request_editor.update(cx, |editor, cx| {
                editor.focus_url_input(window, cx);
            });
        } else if self.needs_center_focus || window.focused(cx).is_none() {
            self.needs_center_focus = false;
            self.last_uncontained_focus = None;
            window.focus(&self.center_focus_handle, cx);
        } else if let Some(focused) = window.focused(cx) {
            if self.focus_handle.contains_focused(window, cx) {
                self.last_uncontained_focus = None;
            } else if self.last_uncontained_focus.as_ref() == Some(&focused) {
                self.last_uncontained_focus = None;
                window.focus(&self.center_focus_handle, cx);
            } else {
                self.last_uncontained_focus = Some(focused);
            }
        }
        let viewport = window.viewport_size();
        if (f32::from(window.rem_size()) - self.ui_rem_size).abs() > f32::EPSILON {
            window.set_rem_size(px(self.ui_rem_size));
        }
        let is_client_decorations =
            matches!(window.window_decorations(), gpui::Decorations::Client { .. });
        let window_controls = window.window_controls();
        let is_maximized = window.is_maximized();
        let round_window = theme::should_round_window(window);
        window.set_client_corner_radii(Corners::all(if round_window {
            px(12.0)
        } else {
            px(0.0)
        }));

        let active_col_var_count = self.active_collection_var_count(cx);
        let show_vars_panel = active_col_var_count > 0 && !self.vars_panel_dismissed;
        let has_open_tabs = !self.tabs_state.read(cx).tabs().is_empty();
        let ui_scale = self.ui_rem_size / DEFAULT_UI_REM_SIZE;

        let resize_handle = div()
            .id("editor-resize-handle")
            .h(px(8.0))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeUpDown)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_resize_start))
            .child(
                div()
                    .w(px(40.0))
                    .h(px(3.0))
                    .rounded(px(2.0))
                    .bg(if self.is_resizing {
                        theme::accent_primary()
                    } else {
                        theme::border_default()
                    }),
            );

        let sidebar_resize_handle = div()
            .id("sidebar-resize-handle")
            .w(px(8.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_sidebar_resize_start))
            .child(
                div()
                    .w(px(3.0))
                    .h(px(36.0))
                    .rounded(px(2.0))
                    .bg(if self.is_resizing_sidebar {
                        theme::accent_primary()
                    } else {
                        theme::border_default()
                    }),
            );

        let brand_drag = div()
            .id("titlebar-drag-area")
            .window_control_area(WindowControlArea::Drag)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .flex_1()
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if !this.focus_handle.contains_focused(window, cx) {
                        window.focus(&this.center_focus_handle, cx);
                    }
                    if event.click_count >= 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                }),
            )
            .child(
                div()
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(6.0))
                    .bg(theme::accent_postman())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::bg_app())
                    .child("R"),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Rustman"),
            );

        let mut right_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0));

        if active_col_var_count > 0 && self.vars_panel_dismissed {
            right_controls = right_controls.child(
                div()
                    .id("reopen-collection-vars-panel")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .hover(|style| style.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.vars_panel_dismissed = false;
                        cx.notify();
                    }))
                    .child(icon(IconName::Sliders, 12.0, theme::accent_primary()))
                    .child(format!("Vars ({active_col_var_count})")),
            );
        }

        right_controls = right_controls
            .child(
                div()
                    .id("open-variables-modal")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .hover(|style| style.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_variables_modal(cx);
                    }))
                    .child(icon(IconName::Sliders, 12.0, theme::accent_primary()))
                    .child("Variables"),
            )
            .child(
                div()
                    .id("open-curl-import")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .hover(|style| style.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_curl_import(&OpenCurlImport, window, cx);
                    }))
                    .child(icon(IconName::Upload, 12.0, theme::accent_primary()))
                    .child("Import")
                    .child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme::bg_input())
                            .text_color(theme::text_muted())
                            .child("Ctrl+O"),
                    ),
            );

        if is_client_decorations {
            let mut os_btns = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .pl(px(8.0))
                .border_l_1()
                .border_color(theme::border_default());

            if window_controls.minimize {
                os_btns = os_btns.child(
                    div()
                        .id("win-min")
                        .window_control_area(WindowControlArea::Min)
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .on_click(|_, window, _| window.minimize_window())
                        .child(icon(IconName::Minimize, 13.0, theme::text_muted())),
                );
            }
            if window_controls.maximize {
                os_btns = os_btns.child(
                    div()
                        .id("win-max")
                        .window_control_area(WindowControlArea::Max)
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .on_click(|_, window, _| window.zoom_window())
                        .child(icon(
                            if is_maximized {
                                IconName::Restore
                            } else {
                                IconName::Maximize
                            },
                            12.0,
                            theme::text_muted(),
                        )),
                );
            }
            os_btns = os_btns.child(
                div()
                    .id("win-close")
                    .window_control_area(WindowControlArea::Close)
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::danger()))
                    .on_click(|_, window, _| window.remove_window())
                    .child(icon(IconName::Close, 13.0, theme::text_muted())),
            );
            right_controls = right_controls.child(os_btns);
        }

        let top_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .min_h(rems(2.5))
            .flex_shrink_0()
            .px(px(12.0))
            .pt(px(6.0))
            .pb(px(2.0))
            .child(brand_drag)
            .child(right_controls);

        let right_pane = if let Some(runner) = &self.runner_view {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.request_tabs.clone())
                .child(runner.clone())
                .into_any_element()
        } else if let Some(detail) = &self.history_detail {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.request_tabs.clone())
                .child(detail.clone())
                .into_any_element()
        } else if let Some(overview) = &self.active_overview {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.request_tabs.clone())
                .child(overview.clone())
                .into_any_element()
        } else if !has_open_tabs {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.render_welcome_screen(cx))
                .into_any_element()
        } else if self.request_editor.read(cx).layout_mode() == RequestLayoutMode::SideBySide {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.request_tabs.clone())
                .child(self.request_editor.clone())
                .into_any_element()
        } else {
            let request_island = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.request_tabs.clone())
                .child(self.request_editor.clone());

            let response_island = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_default())
                .overflow_hidden()
                .child(self.response_panel.clone());

            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(request_island)
                .child(resize_handle)
                .child(response_island)
                .into_any_element()
        };

        let sidebar_island = div()
            .w(px(self.sidebar_width * ui_scale))
            .flex_shrink_0()
            .h_full()
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .overflow_hidden()
            .child(self.sidebar.clone());

        let right_pane = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .track_focus(&self.center_focus_handle)
            .child(right_pane);

        let mut workspace = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(8.0))
            .pt(px(4.0))
            .pb(px(8.0))
            .child(sidebar_island)
            .child(sidebar_resize_handle)
            .child(right_pane);

        if show_vars_panel {
            workspace = workspace.child(
                div()
                    .ml(px(8.0))
                    .w(rems(16.0))
                    .flex_shrink_0()
                    .h_full()
                    .rounded(px(12.0))
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border_default())
                    .overflow_hidden()
                    .child(self.collection_vars_panel.clone()),
            );
        }

        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font_family(theme::ui_font())
            .key_context("MainView")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::new_request_tab))
            .on_action(cx.listener(Self::open_curl_import))
            .on_action(cx.listener(Self::close_modal))
            .on_action(cx.listener(Self::send_request))
            .on_action(cx.listener(Self::save_request))
            .on_action(cx.listener(Self::rename_active_request))
            .on_action(cx.listener(Self::duplicate_active_request))
            .on_action(cx.listener(Self::delete_active_request))
            .on_action(cx.listener(Self::focus_sidebar_search))
            .on_action(cx.listener(Self::close_active_tab))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::prev_tab))
            .on_action(cx.listener(Self::global_zoom_in))
            .on_action(cx.listener(Self::global_zoom_out))
            .on_action(cx.listener(Self::global_zoom_reset))
            .on_action(cx.listener(Self::confirm_delete_modal))
            .on_action(cx.listener(Self::toggle_variables_shortcut))
            .on_action(cx.listener(Self::close_vars_panel_shortcut))
            .on_action(cx.listener(Self::workspace_undo))
            .on_action(cx.listener(Self::workspace_redo))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus_handle.contains_focused(window, cx) {
                        window.focus(&this.focus_handle, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(Self::on_resize_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_resize_end))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_resize_end))
            .bg(theme::bg_app())
            .text_color(theme::text_primary())
            .child(top_bar)
            .child(workspace);

        if round_window {
            root = root
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .border_color(theme::border_default());
        }

        if let Some((pos, target)) = self.context_menu.clone() {
            root = root.child(self.render_context_menu(pos, target, viewport, cx));
        }

        if let Some((pos, tab_id)) = self.tab_context_menu.clone() {
            root = root.child(self.render_tab_context_menu(pos, tab_id, viewport, cx));
        }

        if let Some(req) = self.response_value_context_menu.clone() {
            root = root.child(self.render_response_value_context_menu(req, viewport, cx));
        }

        if let Some(modal) = &self.variables_modal {
            root = root.child(modal.clone());
        }

        if let Some(modal) = &self.curl_modal {
            root = root.child(modal.clone());
        }

        if let Some((col_id, var_id, var_key)) = self.pending_delete_var.clone() {
            root = root.child(self.render_delete_var_modal(col_id, var_id, var_key, cx));
        }

        if let Some((col_id, req_id, req_name)) = self.pending_delete_request.clone() {
            root = root.child(self.render_delete_request_modal(col_id, req_id, req_name, cx));
        }

        if let Some((col_id, col_name)) = self.pending_delete_collection.clone() {
            root = root.child(self.render_delete_collection_modal(col_id, col_name, cx));
        }

        if let Some(toast) = self.render_update_toast(cx) {
            root = root.child(toast);
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use gpui::{EntityInputHandler, TestAppContext, VisualTestContext};

    use super::*;
    use crate::models::auth::AuthConfig;
    use crate::models::collection::Collection;
    use crate::models::http::{
        HttpHeader, HttpMethod, HttpRequestData, HttpResponseData, RequestBody, RequestBodyKind,
        RequestError,
    };
    use crate::models::variable::Variable;
    use crate::services::http::{HttpService, HttpTransport};
    use crate::services::storage::{StorageBackend, StorageError, StorageService};

    struct FakeTransport {
        captured: Arc<Mutex<Vec<HttpRequestData>>>,
    }

    impl HttpTransport for FakeTransport {
        fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError> {
            self.captured.lock().unwrap().push(request);
            Ok(HttpResponseData {
                status: 200,
                status_text: "OK".to_string(),
                headers: vec![HttpHeader {
                    name: "content-type".to_string(),
                    value: "application/json".to_string(),
                }],
                body_bytes: br#"{"message":"hi"}"#.to_vec(),
                body_text: r#"{"message":"hi"}"#.to_string(),
                duration_ms: 8,
                size_bytes: 16,
            })
        }
    }

    #[derive(Clone, Default)]
    struct FakeStorage {
        data: Arc<Mutex<HashMap<String, Collection>>>,
        globals: Arc<Mutex<Vec<Variable>>>,
        settings: Arc<Mutex<crate::models::settings::AppSettings>>,
        history_index: Arc<Mutex<Vec<crate::models::history::HistorySummary>>>,
        history_entries: Arc<Mutex<HashMap<String, HistoryEntry>>>,
    }

    impl StorageBackend for FakeStorage {
        fn load_collections(&self) -> Result<Vec<Collection>, StorageError> {
            Ok(self.data.lock().unwrap().values().cloned().collect())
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
            Ok(self.globals.lock().unwrap().clone())
        }

        fn save_globals(&self, vars: &[Variable]) -> Result<(), StorageError> {
            *self.globals.lock().unwrap() = vars.to_vec();
            Ok(())
        }

        fn load_settings(&self) -> Result<crate::models::settings::AppSettings, StorageError> {
            Ok(self.settings.lock().unwrap().clone())
        }

        fn save_settings(
            &self,
            settings: &crate::models::settings::AppSettings,
        ) -> Result<(), StorageError> {
            *self.settings.lock().unwrap() = settings.clone();
            Ok(())
        }

        fn load_history_index(
            &self,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            Ok(self.history_index.lock().unwrap().clone())
        }

        fn load_history_entry(&self, entry_id: &str) -> Result<Option<HistoryEntry>, StorageError> {
            Ok(self.history_entries.lock().unwrap().get(entry_id).cloned())
        }

        fn save_history_entry(
            &self,
            entry: &HistoryEntry,
            max_entries: usize,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            self.history_entries
                .lock()
                .unwrap()
                .insert(entry.summary.id.clone(), entry.clone());
            let mut idx = self.history_index.lock().unwrap();
            idx.retain(|item| item.id != entry.summary.id);
            idx.insert(0, entry.summary.clone());
            idx.truncate(max_entries);
            Ok(idx.clone())
        }

        fn delete_history_entry(
            &self,
            entry_id: &str,
        ) -> Result<Vec<crate::models::history::HistorySummary>, StorageError> {
            self.history_entries.lock().unwrap().remove(entry_id);
            let mut idx = self.history_index.lock().unwrap();
            idx.retain(|item| item.id != entry_id);
            Ok(idx.clone())
        }

        fn clear_history(&self) -> Result<(), StorageError> {
            self.history_entries.lock().unwrap().clear();
            self.history_index.lock().unwrap().clear();
            Ok(())
        }
    }

    struct NoopUpdateBackend;

    impl crate::services::updater::UpdateBackend for NoopUpdateBackend {
        fn fetch_latest_release(
            &self,
        ) -> Result<Option<crate::services::updater::ReleaseInfo>, String> {
            Ok(None)
        }

        fn download_asset(
            &self,
            _: &crate::services::updater::ReleaseAsset,
            _: &std::path::Path,
        ) -> Result<PathBuf, String> {
            Err("noop".to_string())
        }
    }

    async fn open_test_window(
        cx: &mut TestAppContext,
    ) -> (gpui::WindowHandle<MainView>, FakeStorage) {
        let storage = FakeStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));
        cx.set_global(crate::services::updater::UpdaterService::new(Arc::new(
            NoopUpdateBackend,
        )));
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    let cols = cx.new(|_| CollectionsState::new());
                    let hist = cx.new(|_| HistoryState::new());
                    let vars = cx.new(|_| VariablesState::new());
                    let settings = cx.new(|_| SettingsState::new());
                    settings.update(cx, |s, cx| s.load(cx));
                    let tabs = cx.new(|_| TabsState::new());
                    let state = cx.new(|_| RequestState::new());
                    let updater = cx.new(|_| UpdaterState::new());
                    cx.new(|cx| {
                        MainView::new(cols, hist, vars, settings, tabs, state, updater, cx)
                    })
                })
            })
            .await
            .unwrap();
        (window, storage)
    }

    #[gpui::test]
    fn register_workspace_key_bindings_parses_all_shortcuts(cx: &mut TestAppContext) {
        cx.update(register_workspace_key_bindings);
    }

    #[gpui::test]
    async fn main_view_sends_request_and_updates_state(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured: captured.clone(),
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.new_request_tab(&NewRequestTab, window, cx);
        });
        let state = main_view.read_with(&vcx, |view, _| view.request_state().clone());

        state.update(&mut vcx, |s, cx| {
            s.set_method(HttpMethod::Put, cx);
            s.set_url("https://api.example.com/resource".to_string(), cx);
        });
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.send_request(&SendRequest, window, cx);
        });

        vcx.run_until_parked();

        state.read_with(&vcx, |s, _| {
            assert!(!s.is_loading());
            assert!(s.error().is_none());
            let resp = s.response().unwrap();
            assert_eq!(resp.status, 200);
            assert_eq!(resp.body_text, r#"{"message":"hi"}"#);
        });

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Put);
        assert_eq!(requests[0].url, "https://api.example.com/resource");
    }

    #[gpui::test]
    async fn main_view_syncs_params_and_filters_headers_on_send(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured: captured.clone(),
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.new_request_tab(&NewRequestTab, window, cx);
        });
        let state = main_view.read_with(&vcx, |view, _| view.request_state().clone());

        state.update(&mut vcx, |s, cx| {
            s.set_url("https://api.example.com/items".to_string(), cx);
            let p = s.add_query_param(cx);
            s.update_query_param_key(&p, "env".to_string(), cx);
            s.update_query_param_value(&p, "local".to_string(), cx);

            let enabled_h = s.add_header(cx);
            s.update_header_key(&enabled_h, "X-Enabled".to_string(), cx);
            s.update_header_value(&enabled_h, "yes".to_string(), cx);

            let disabled_h = s.add_header(cx);
            s.update_header_key(&disabled_h, "X-Disabled".to_string(), cx);
            s.update_header_value(&disabled_h, "no".to_string(), cx);
            s.toggle_header(&disabled_h, cx);

            s.send(cx);
        });

        vcx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, "https://api.example.com/items?env=local");
        assert_eq!(
            requests[0].headers,
            vec![HttpHeader {
                name: "X-Enabled".to_string(),
                value: "yes".to_string(),
            }]
        );
    }

    #[gpui::test]
    async fn main_view_sends_graphql_body(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured: captured.clone(),
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.new_request_tab(&NewRequestTab, window, cx);
        });
        let state = main_view.read_with(&vcx, |view, _| view.request_state().clone());

        state.update(&mut vcx, |s, cx| {
            s.set_method(HttpMethod::Post, cx);
            s.set_url("https://api.example.com/graphql".to_string(), cx);
            s.set_body_kind(RequestBodyKind::GraphQL, cx);
            s.set_graphql_query("query { me { id } }".to_string(), cx);
            s.set_graphql_variables(r#"{"active":true}"#.to_string(), cx);
            s.send(cx);
        });

        vcx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].body,
            RequestBody::GraphQL {
                query: "query { me { id } }".to_string(),
                variables: r#"{"active":true}"#.to_string(),
            }
        );
    }

    #[gpui::test]
    async fn curl_import_modal_opens_imports_and_closes(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.open_curl_import(&OpenCurlImport, window, cx);
            assert!(view.curl_modal().is_some());
        });

        let modal = main_view.read_with(&vcx, |view, _| view.curl_modal().unwrap().clone());
        modal.update(&mut vcx, |m, cx| {
            m.set_text_for_import(
                r#"curl -X POST https://api.example.com/login -H "Content-Type: application/json" -d '{"user":"bob"}'"#.to_string(),
                cx,
            );
            m.import(cx);
        });

        main_view.read_with(&vcx, |view, cx| {
            assert!(view.curl_modal().is_none());
            let state = view.request_state().read(cx);
            assert_eq!(state.method(), HttpMethod::Post);
            assert_eq!(state.url(), "https://api.example.com/login");
            assert_eq!(state.body_kind(), RequestBodyKind::Raw);
        });

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.open_curl_import(&OpenCurlImport, window, cx);
            assert!(view.curl_modal().is_some());
            view.close_modal(&CloseModal, window, cx);
            assert!(view.curl_modal().is_none());
        });
    }

    #[gpui::test]
    async fn main_view_clamps_editor_resize_height(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update(&mut vcx, |view, cx| {
            view.set_editor_height(400.0, cx);
            assert_eq!(view.editor_height(), 400.0);
            view.set_editor_height(40.0, cx);
            assert_eq!(view.editor_height(), MIN_EDITOR_HEIGHT);
            view.set_editor_height(900.0, cx);
            assert_eq!(view.editor_height(), MAX_EDITOR_HEIGHT);
        });
    }

    #[gpui::test]
    async fn main_view_saves_duplicates_and_opens_overview(cx: &mut TestAppContext) {
        let (window, storage) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, req) = main_view.read_with(&vcx, |v, _| {
            (v.collections_state().clone(), v.request_state().clone())
        });

        let saved = cols.update(&mut vcx, |c, cx| {
            let col_id = c.create_collection("Backend".to_string(), cx);
            let folder_id = c
                .create_folder(&col_id, None, "Users".to_string(), cx)
                .unwrap();
            let item = c
                .create_request(&col_id, Some(&folder_id), "Draft".to_string(), cx)
                .unwrap();
            (col_id, item)
        });

        let tabs = main_view.read_with(&vcx, |view, _| view.tabs_state().clone());
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(saved.0.clone()), &saved.1, &req, cx);
        });
        req.update(&mut vcx, |r, cx| {
            r.set_request_name("Get User".to_string(), cx);
            r.set_method(HttpMethod::Patch, cx);
            r.set_url("https://api.example.com/users/1".to_string(), cx);
            assert!(r.is_dirty());
        });

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.save_request(&SaveRequest, window, cx);
        });
        vcx.run_until_parked();

        req.read_with(&vcx, |r, _| assert!(!r.is_dirty()));
        let persisted = storage.load_collections().unwrap();
        let found = persisted[0].find_request(&saved.1.id).unwrap();
        assert_eq!(found.name, "Get User");

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.duplicate_active_request(&DuplicateActiveRequest, window, cx);
        });
        vcx.run_until_parked();

        req.read_with(&vcx, |r, _| assert_eq!(r.request_name(), "Get User Copy"));

        main_view.update(&mut vcx, |view, cx| {
            view.open_collection_overview(saved.0.clone(), cx);
            assert!(view.active_overview().is_some());
        });
    }

    #[gpui::test]
    async fn main_view_resolves_variables_and_inherited_bearer_on_send(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured: captured.clone(),
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, vars, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.variables_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });

        vars.update(&mut vcx, |v, cx| {
            let b = v.add_global(cx);
            v.update_global_key(&b, "base_url".to_string(), cx);
            v.update_global_value(&b, "https://global.invalid".to_string(), cx);
            let t = v.add_global(cx);
            v.update_global_key(&t, "auth_token".to_string(), cx);
            v.update_global_value(&t, "secret-jwt".to_string(), cx);
        });

        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("API".to_string(), cx);
            let cv = c.add_collection_variable(&cid, cx).unwrap();
            c.update_collection_variable_key(&cid, &cv, "base_url".to_string(), cx);
            c.update_collection_variable_value(&cid, &cv, "https://col.example.com".to_string(), cx);
            c.set_collection_auth(
                &cid,
                AuthConfig::Bearer {
                    token: "{{auth_token}}".to_string(),
                },
                cx,
            );
            let fid = c.create_folder(&cid, None, "V1".to_string(), cx).unwrap();
            let item = c
                .create_request(&cid, Some(&fid), "Me".to_string(), cx)
                .unwrap();
            (cid, item)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id), &saved, &req, cx);
        });
        req.update(&mut vcx, |r, cx| {
            r.set_url("{{base_url}}/me".to_string(), cx);
        });
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.send_request(&SendRequest, window, cx);
        });
        vcx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, "https://col.example.com/me");
        assert!(
            requests[0]
                .headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == "Bearer secret-jwt")
        );
    }

    #[gpui::test]
    async fn main_view_records_and_reopens_history_entry(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured,
        })));

        let (window, storage) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (hist, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.history_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.new_request_tab(&NewRequestTab, window, cx);
        });
        req.update(&mut vcx, |r, cx| {
            r.set_request_name("Check Status".to_string(), cx);
            r.set_method(HttpMethod::Post, cx);
            r.set_url("https://api.example.com/status".to_string(), cx);
        });
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.send_request(&SendRequest, window, cx);
        });
        vcx.run_until_parked();

        let entry_id = hist.read_with(&vcx, |h, _| {
            assert_eq!(h.entries().len(), 1);
            assert_eq!(h.entries()[0].status, Some(200));
            assert_eq!(h.entries()[0].url, "https://api.example.com/status");
            h.entries()[0].id.clone()
        });
        assert_eq!(storage.load_history_index().unwrap().len(), 1);

        main_view.update(&mut vcx, |view, cx| {
            view.open_history_detail(entry_id.clone(), cx);
        });
        vcx.run_until_parked();

        let loaded = hist.read_with(&vcx, |h, _| h.selected_entry().cloned().unwrap());
        assert_eq!(loaded.summary.id, entry_id);
        assert_eq!(loaded.response.as_ref().unwrap().status, 200);

        tabs.update(&mut vcx, |t, cx| {
            t.open_history_entry(&loaded, &req, cx);
        });
        req.read_with(&vcx, |r, _| {
            assert_eq!(r.request_name(), "Check Status");
            assert_eq!(r.method(), HttpMethod::Post);
            assert_eq!(r.url(), "https://api.example.com/status");
            assert_eq!(r.response().unwrap().status, 200);
        });
    }

    #[gpui::test]
    async fn main_view_tab_shortcuts_and_search_enter_open_first_match(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, sidebar) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.sidebar().clone(),
            )
        });

        let (col_id, r1, r2) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Core".to_string(), cx);
            let a = c.create_request(&cid, None, "List Users".to_string(), cx).unwrap();
            let b = c.create_request(&cid, None, "Delete User".to_string(), cx).unwrap();
            (cid, a, b)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &r1, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(Some(col_id.clone()), &r2, &req, cx);
            t.pin_active_tab(cx);
        });
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.next_tab(&NextTab, window, cx);
        });
        req.read_with(&vcx, |r, _| assert_eq!(r.request_name(), "List Users"));

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.prev_tab(&PrevTab, window, cx);
        });
        req.read_with(&vcx, |r, _| assert_eq!(r.request_name(), "Delete User"));

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.close_active_tab(&CloseActiveTab, window, cx);
        });
        tabs.read_with(&vcx, |t, _| assert_eq!(t.tabs().len(), 1));

        let search_input = sidebar.read_with(&vcx, |s, _| s.search_input().clone());
        search_input.update_in(&mut vcx, |input, window, cx| {
            input.set_text("del", cx);
            input.replace_text_in_range(None, "", window, cx);
        });
        sidebar.update(&mut vcx, |s, cx| {
            s.open_first_search_match(cx);
        });
        req.read_with(&vcx, |r, _| assert_eq!(r.request_name(), "Delete User"));
        tabs.read_with(&vcx, |t, _| assert_eq!(t.tabs().len(), 2));
    }

    #[gpui::test]
    async fn main_view_imports_postman_with_scripts_and_runs_folder(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured: captured.clone(),
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, hist, vars, runner) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.history_state().clone(),
                v.variables_state().clone(),
                v.runner_state().clone(),
            )
        });

        let postman_json = r#"{
            "info": { "name": "Imported Flow" },
            "variable": [{ "key": "host", "value": "https://flow.local" }],
            "item": [{
                "name": "Onboarding",
                "item": [
                    {
                        "name": "Step One",
                        "event": [{ "listen": "test", "script": { "exec": ["pm.test('ok', () => {});"] } }],
                        "request": { "method": "POST", "url": "{{host}}/step-1" }
                    },
                    {
                        "name": "Step Two",
                        "request": { "method": "GET", "url": "{{host}}/step-2" }
                    }
                ]
            }]
        }"#;

        let col_id = cols
            .update(&mut vcx, |c, cx| c.import_collection_from_json(postman_json, cx))
            .unwrap();
        let (collection, folder_id) = cols.read_with(&vcx, |c, _| {
            let col = c.collection(&col_id).unwrap().clone();
            let crate::models::collection::CollectionNode::Folder(folder) = &col.items[0] else {
                panic!("expected folder");
            };
            let crate::models::collection::CollectionNode::Request(step1) = &folder.items[0] else {
                panic!("expected step 1");
            };
            assert_eq!(step1.request.scripts.post_response, "pm.test('ok', () => {});");
            (col.clone(), folder.id.clone())
        });

        main_view.update(&mut vcx, |view, cx| {
            view.open_runner(col_id.clone(), Some(folder_id.clone()), cx);
        });
        let globals = vars.read_with(&vcx, |v, _| v.globals().to_vec());
        runner.update(&mut vcx, |r, cx| {
            r.start_run(collection, Some(folder_id), globals, cx);
        });
        vcx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url, "https://flow.local/step-1");
        assert_eq!(requests[1].url, "https://flow.local/step-2");

        runner.read_with(&vcx, |r, _| {
            assert_eq!(r.passed_count(), 2);
            assert_eq!(r.failed_count(), 0);
        });
        hist.read_with(&vcx, |h, _| {
            assert_eq!(h.entries().len(), 2);
        });
    }

    #[gpui::test]
    async fn main_view_runs_imported_postman_collection_with_js_scripts_end_to_end(
        cx: &mut TestAppContext,
    ) {
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let base_url = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/login"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({ "token": "live-jwt-42" })),
                )
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/me"))
                .and(header("authorization", "Bearer live-jwt-42"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({ "user": "alice" })),
                )
                .mount(&server)
                .await;
            let uri = server.uri();
            std::mem::forget(server);
            uri
        });

        let http_service = HttpService::default_reqwest().unwrap();
        cx.set_global(http_service);

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, vars, runner) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.variables_state().clone(),
                v.runner_state().clone(),
            )
        });

        let postman_json = format!(
            r#"{{
                "info": {{ "name": "Live JS Flow" }},
                "auth": {{
                    "type": "bearer",
                    "bearer": [{{ "key": "token", "value": "{{{{auth_token}}}}" }}]
                }},
                "variable": [{{ "key": "baseUrl", "value": "{base_url}" }}],
                "item": [{{
                    "name": "Auth Suite",
                    "item": [
                        {{
                            "name": "Login",
                            "event": [{{
                                "listen": "test",
                                "script": {{
                                    "exec": [
                                        "const body = pm.response.json();",
                                        "pm.collectionVariables.set('auth_token', body.token);",
                                        "pm.test('has token', () => pm.expect(body.token).to.eql('live-jwt-42'));"
                                    ]
                                }}
                            }}],
                            "request": {{
                                "method": "POST",
                                "url": "{{{{baseUrl}}}}/login"
                            }}
                        }},
                        {{
                            "name": "Me",
                            "event": [{{
                                "listen": "test",
                                "script": {{
                                    "exec": [
                                        "pm.test('alice loaded', () => pm.expect(pm.response.json().user).to.eql('alice'));"
                                    ]
                                }}
                            }}],
                            "request": {{
                                "method": "GET",
                                "url": "{{{{baseUrl}}}}/me"
                            }}
                        }}
                    ]
                }}]
            }}"#
        );

        let col_id = cols
            .update(&mut vcx, |c, cx| c.import_collection_from_json(&postman_json, cx))
            .unwrap();
        let (collection, folder_id) = cols.read_with(&vcx, |c, _| {
            let col = c.collection(&col_id).unwrap().clone();
            let crate::models::collection::CollectionNode::Folder(folder) = &col.items[0] else {
                panic!("expected folder");
            };
            (col.clone(), folder.id.clone())
        });

        let globals = vars.read_with(&vcx, |v, _| v.globals().to_vec());
        runner.update(&mut vcx, |r, cx| {
            r.start_run(collection, Some(folder_id), globals, cx);
        });
        vcx.run_until_parked();

        runner.read_with(&vcx, |r, _| {
            assert_eq!(r.passed_count(), 2);
            assert_eq!(r.failed_count(), 0);
            assert_eq!(r.results()[0].script_report.passed_tests(), 1);
            assert_eq!(r.results()[1].script_report.passed_tests(), 1);
        });

        cols.read_with(&vcx, |c, _| {
            let col_vars = c.collection_variables(&col_id);
            let tok = col_vars.iter().find(|v| v.key == "auth_token").unwrap();
            assert_eq!(tok.value, "live-jwt-42");
        });
    }

    #[gpui::test]
    async fn main_view_copy_as_curl_fills_credentials_and_pins_preview_on_send(
        cx: &mut TestAppContext,
    ) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(FakeTransport {
            captured,
        })));

        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });

        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("SecAPI".to_string(), cx);
            c.set_collection_auth(
                &cid,
                AuthConfig::Bearer {
                    token: "my-live-jwt".to_string(),
                },
                cx,
            );
            let item = c.create_request(&cid, None, "Profile".to_string(), cx).unwrap();
            (cid, item)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &saved, &req, cx);
            assert!(t.tabs()[0].is_preview);
        });

        main_view.update(&mut vcx, |view, cx| {
            view.copy_saved_request_as_curl(Some(&col_id), &saved.id, cx);
        });
        let copied = vcx.update(|_, cx| cx.read_from_clipboard().and_then(|i| i.text()).unwrap());
        assert!(copied.contains("Authorization: Bearer my-live-jwt"));

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.send_request(&SendRequest, window, cx);
        });
        vcx.run_until_parked();

        tabs.read_with(&vcx, |t, _| {
            assert!(!t.tabs()[0].is_preview);
        });
    }

    #[gpui::test]
    async fn global_zoom_scales_and_clamps_rem_size(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update_in(&mut vcx, |view, window, cx| {
            assert_eq!(view.ui_rem_size(), 16.0);
            view.global_zoom_in(&GlobalZoomIn, window, cx);
            assert_eq!(view.ui_rem_size(), 17.0);
            assert_eq!(f32::from(window.rem_size()), 17.0);

            for _ in 0..20 {
                view.global_zoom_in(&GlobalZoomIn, window, cx);
            }
            assert_eq!(view.ui_rem_size(), 24.0);
            assert_eq!(f32::from(window.rem_size()), 24.0);

            view.global_zoom_reset(&GlobalZoomReset, window, cx);
            assert_eq!(view.ui_rem_size(), 16.0);
            assert_eq!(f32::from(window.rem_size()), 16.0);

            for _ in 0..20 {
                view.global_zoom_out(&GlobalZoomOut, window, cx);
            }
            assert_eq!(view.ui_rem_size(), 11.0);
            assert_eq!(f32::from(window.rem_size()), 11.0);
        });
    }

    #[gpui::test]
    async fn single_line_zoom_propagates_to_global_scale(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        main_view.update_in(&mut vcx, |view, window, cx| {
            view.new_request_tab(&NewRequestTab, window, cx);
        });
        vcx.run_until_parked();
        let url_input = main_view.read_with(&vcx, |v, cx| {
            v.request_editor().read(cx).url_input().clone()
        });

        url_input.update_in(&mut vcx, |input, window, cx| {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("ctrl-=");
        vcx.run_until_parked();

        main_view.read_with(&vcx, |view, _| {
            assert_eq!(view.ui_rem_size(), 17.0);
        });
    }

    #[gpui::test]
    async fn response_value_context_menu_opens_and_closes_on_escape(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let resp_panel = main_view.read_with(&vcx, |v, _| v.response_panel().clone());

        assert!(!main_view.read_with(&vcx, |v, _| v.has_response_value_context_menu()));
        resp_panel.update(&mut vcx, |_, cx| {
            cx.emit(ResponsePanelEvent::OpenValueContextMenu(
                ResponseContextMenuRequest {
                    position: gpui::point(px(120.0), px(200.0)),
                    copy_value: Some("secret-token".to_string()),
                    copy_object: None,
                    copy_key: None,
                    copy_selection: None,
                },
            ));
        });
        assert!(main_view.read_with(&vcx, |v, _| v.has_response_value_context_menu()));

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.close_modal(&CloseModal, window, cx);
        });
        assert!(!main_view.read_with(&vcx, |v, _| v.has_response_value_context_menu()));
    }

    #[gpui::test]
    async fn welcome_screen_shows_when_no_tabs_and_hides_on_ctrl_n(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update_in(&mut vcx, |view, window, cx| {
            let focus = view.focus_handle(cx);
            window.focus(&focus, cx);
        });
        assert!(main_view.read_with(&vcx, |v, cx| v.is_showing_welcome(cx)));

        vcx.simulate_keystrokes("ctrl-n");
        vcx.run_until_parked();

        main_view.read_with(&vcx, |v, cx| {
            assert!(!v.is_showing_welcome(cx));
            assert_eq!(v.tabs_state().read(cx).tabs().len(), 1);
        });
    }

    #[gpui::test]
    async fn sidebar_resize_clamps_width(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update(&mut vcx, |view, cx| {
            assert_eq!(view.sidebar_width(), DEFAULT_SIDEBAR_WIDTH);
            view.set_sidebar_width(50.0, cx);
            assert_eq!(view.sidebar_width(), MIN_SIDEBAR_WIDTH);
            view.set_sidebar_width(999.0, cx);
            assert_eq!(view.sidebar_width(), MAX_SIDEBAR_WIDTH);
            view.set_sidebar_width(320.0, cx);
            assert_eq!(view.sidebar_width(), 320.0);
        });
    }

    #[gpui::test]
    async fn ctrl_enter_in_curl_modal_imports_request(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.open_curl_import(&OpenCurlImport, window, cx);
        });
        vcx.run_until_parked();

        let modal = main_view
            .read_with(&vcx, |v, _| v.curl_modal().cloned())
            .expect("curl modal should be open");
        modal.update(&mut vcx, |m, cx| {
            m.set_text_for_import(
                "curl -X POST https://api.example.com/users -d '{\"a\":1}'".to_string(),
                cx,
            );
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("ctrl-enter");
        vcx.run_until_parked();

        main_view.read_with(&vcx, |v, cx| {
            assert!(v.curl_modal().is_none());
            assert!(!v.is_showing_welcome(cx));
            assert_eq!(v.tabs_state().read(cx).tabs().len(), 1);
            let req = v.request_state().read(cx);
            assert_eq!(req.method(), HttpMethod::Post);
            assert_eq!(req.url(), "https://api.example.com/users");
        });
    }

    #[gpui::test]
    async fn selecting_post_without_params_opens_body_tab(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
            )
        });

        let (col_id, post_no_params, post_with_params) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Api".to_string(), cx);
            let mut r1 = c.create_request(&cid, None, "CreateUser".to_string(), cx).unwrap();
            r1.request.method = HttpMethod::Post;
            r1.request.url = "https://api.example.com/users".to_string();
            let mut r2 = c.create_request(&cid, None, "SearchUsers".to_string(), cx).unwrap();
            r2.request.method = HttpMethod::Post;
            r2.request.url = "https://api.example.com/users?role=admin".to_string();
            r2.request.query_params = vec![crate::models::http::KeyValueItem::new(
                "p1".to_string(),
                "role".to_string(),
                "admin".to_string(),
            )];
            (cid, r1, r2)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &post_no_params, &req, cx);
        });
        vcx.run_until_parked();
        assert!(editor.read_with(&vcx, |e, _| e.is_body_tab_active()));

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id), &post_with_params, &req, cx);
        });
        vcx.run_until_parked();
        assert!(editor.read_with(&vcx, |e, _| e.is_params_tab_active()));
    }

    #[gpui::test]
    async fn sidebar_search_cycles_results_with_tab_and_arrows(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, sidebar, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.sidebar().clone(),
                v.request_state().clone(),
            )
        });

        cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Test".to_string(), cx);
            c.create_request(&cid, None, "Item One".to_string(), cx);
            c.create_request(&cid, None, "Item Two".to_string(), cx);
            c.create_request(&cid, None, "Item Three".to_string(), cx);
        });

        sidebar.update_in(&mut vcx, |s, window, cx| {
            s.search_input()
                .update(cx, |input, cx| input.set_text("Item", cx));
            s.focus_search(window, cx);
        });
        vcx.run_until_parked();

        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(req.read_with(&vcx, |r, _| r.request_name().to_string()), "Item Three");

        sidebar.update_in(&mut vcx, |s, window, cx| s.focus_search(window, cx));
        vcx.run_until_parked();
        vcx.simulate_keystrokes("shift-tab");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(req.read_with(&vcx, |r, _| r.request_name().to_string()), "Item Two");

        sidebar.update_in(&mut vcx, |s, window, cx| s.focus_search(window, cx));
        vcx.run_until_parked();
        vcx.simulate_keystrokes("left");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("left");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(req.read_with(&vcx, |r, _| r.request_name().to_string()), "Item Three");
        assert_eq!(
            sidebar.read_with(&vcx, |s, cx| s.search_input().read(cx).text().to_string()),
            "Item"
        );
    }

    #[gpui::test]
    async fn collection_vars_panel_shows_when_defined_and_can_close(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, panel) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.collection_vars_panel().clone(),
            )
        });

        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("VarsCol".to_string(), cx);
            let saved = c.create_request(&cid, None, "Ping".to_string(), cx).unwrap();
            (cid, saved)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &saved, &req, cx);
        });
        vcx.run_until_parked();
        assert!(!main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));

        cols.update(&mut vcx, |c, cx| {
            c.add_collection_variable(&col_id, cx);
        });
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));

        panel.update(&mut vcx, |_, cx| {
            cx.emit(CollectionVarsPanelEvent::Close);
        });
        vcx.run_until_parked();
        assert!(!main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));
    }

    #[gpui::test]
    async fn shortcuts_work_after_window_loses_focus(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let sidebar = main_view.read_with(&vcx, |v, _| v.sidebar().clone());

        vcx.update(|window, cx| window.blur(cx));
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-n");
        vcx.run_until_parked();
        assert_eq!(
            main_view.read_with(&vcx, |v, cx| v.tabs_state().read(cx).tabs().len()),
            1
        );

        vcx.update(|window, cx| window.blur(cx));
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-o");
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, _| v.curl_modal().is_some()));

        main_view.update_in(&mut vcx, |view, window, cx| {
            view.close_modal(&CloseModal, window, cx);
        });
        vcx.update(|window, cx| window.blur(cx));
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        assert!(vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));
    }

    #[gpui::test]
    async fn escape_from_sidebar_search_moves_focus_to_center(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let sidebar = main_view.read_with(&vcx, |v, _| v.sidebar().clone());

        sidebar.update_in(&mut vcx, |s, window, cx| {
            s.focus_search(window, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));

        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));
        assert!(vcx.update(|window, cx| main_view.read(cx).is_center_focused(window)));
    }

    #[gpui::test]
    async fn collection_var_delete_requests_confirmation_and_removes_on_confirm(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, panel) = main_view.read_with(&vcx, |v, _| {
            (v.collections_state().clone(), v.collection_vars_panel().clone())
        });

        let (col_id, var_id) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Api".to_string(), cx);
            let vid = c.add_collection_variable(&cid, cx).unwrap();
            c.update_collection_variable_key(&cid, &vid, "BASE_URL".to_string(), cx);
            (cid, vid)
        });

        panel.update(&mut vcx, |_, cx| {
            cx.emit(CollectionVarsPanelEvent::RequestDeleteVariable {
                collection_id: col_id.clone(),
                variable_id: var_id,
                variable_key: "BASE_URL".to_string(),
            });
        });
        assert!(main_view.read_with(&vcx, |v, _| v.has_pending_delete_var()));
        assert_eq!(cols.read_with(&vcx, |c, _| c.collection_variables(&col_id).len()), 1);

        main_view.update(&mut vcx, |v, cx| v.confirm_pending_delete_var(cx));
        assert!(!main_view.read_with(&vcx, |v, _| v.has_pending_delete_var()));
        assert!(cols.read_with(&vcx, |c, _| c.collection_variables(&col_id).is_empty()));
    }

    #[test]
    fn clamp_menu_position_keeps_menus_inside_viewport() {
        let viewport = gpui::size(px(800.0), px(600.0));
        let ok = clamp_menu_position(gpui::point(px(100.0), px(120.0)), 220.0, 200.0, viewport);
        assert_eq!(f32::from(ok.x), 100.0);
        assert_eq!(f32::from(ok.y), 120.0);

        let flipped =
            clamp_menu_position(gpui::point(px(790.0), px(590.0)), 220.0, 200.0, viewport);
        assert!(f32::from(flipped.x) + 220.0 <= 800.0);
        assert!(f32::from(flipped.y) + 200.0 <= 600.0);
        assert!(f32::from(flipped.x) >= 8.0);
        assert!(f32::from(flipped.y) >= 8.0);
    }

    #[gpui::test]
    async fn ctrl_n_ctrl_w_ctrl_n_creates_new_tab_every_time(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();

        vcx.simulate_keystrokes("ctrl-n");
        vcx.run_until_parked();
        assert_eq!(
            main_view.read_with(&vcx, |v, cx| v.tabs_state().read(cx).tabs().len()),
            1
        );

        vcx.simulate_keystrokes("ctrl-w");
        vcx.run_until_parked();
        assert_eq!(
            main_view.read_with(&vcx, |v, cx| v.tabs_state().read(cx).tabs().len()),
            0
        );

        vcx.simulate_keystrokes("ctrl-n");
        vcx.run_until_parked();
        assert_eq!(
            main_view.read_with(&vcx, |v, cx| v.tabs_state().read(cx).tabs().len()),
            1
        );
    }

    #[gpui::test]
    async fn ctrl_o_works_from_sidebar_search_and_other_focused_inputs(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let sidebar = main_view.read_with(&vcx, |v, _| v.sidebar().clone());

        sidebar.update_in(&mut vcx, |s, window, cx| s.focus_search(window, cx));
        vcx.run_until_parked();
        vcx.simulate_keystrokes("ctrl-o");
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, _| v.curl_modal().is_some()));
    }

    #[gpui::test]
    async fn ctrl_delete_opens_confirmation_and_deletes_saved_request(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });

        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("DelCol".to_string(), cx);
            let saved = c.create_request(&cid, None, "ToDelete".to_string(), cx).unwrap();
            (cid, saved)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &saved, &req, cx);
        });
        vcx.run_until_parked();
        main_view.update_in(&mut vcx, |v, window, cx| {
            let focus = v.focus_handle(cx);
            window.focus(&focus, cx);
        });

        vcx.simulate_keystrokes("ctrl-delete");
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, _| v.has_pending_delete_request()));
        assert!(
            cols.read_with(&vcx, |c, _| c
                .collection(&col_id)
                .unwrap()
                .contains_request(&saved.id))
        );

        main_view.update(&mut vcx, |v, cx| v.confirm_pending_delete_request(cx));
        vcx.run_until_parked();
        assert!(!main_view.read_with(&vcx, |v, _| v.has_pending_delete_request()));
        assert!(
            !cols.read_with(&vcx, |c, _| c
                .collection(&col_id)
                .unwrap()
                .contains_request(&saved.id))
        );
    }

    #[gpui::test]
    async fn cross_collection_move_updates_open_tab_and_active_request(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, sidebar) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.sidebar().clone(),
            )
        });

        let (col_a, col_b, saved) = cols.update(&mut vcx, |c, cx| {
            let a = c.create_collection("ColA".to_string(), cx);
            let b = c.create_collection("ColB".to_string(), cx);
            let item = c.create_request(&a, None, "Portable".to_string(), cx).unwrap();
            (a, b, item)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_a.clone()), &saved, &req, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            req.read_with(&vcx, |r, _| r.active_collection_id().map(ToOwned::to_owned)),
            Some(col_a.clone())
        );

        let moved = cols.update(&mut vcx, |c, cx| {
            c.move_node_between_collections_to_root(&col_a, &saved.id, &col_b, cx)
        });
        assert_eq!(moved, vec![saved.id.clone()]);
        sidebar.update(&mut vcx, |_, cx| {
            cx.emit(SidebarEvent::MovedRequestsToCollection {
                request_ids: moved,
                new_collection_id: Some(col_b.clone()),
            });
        });
        vcx.run_until_parked();

        assert_eq!(
            req.read_with(&vcx, |r, _| r.active_collection_id().map(ToOwned::to_owned)),
            Some(col_b.clone())
        );
        assert_eq!(
            tabs.read_with(&vcx, |t, _| t.tabs()[0].collection_id.clone()),
            Some(col_b)
        );
    }

    #[gpui::test]
    async fn save_is_ignored_on_collection_tab_and_modals_toggle(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });
        let col_id = cols.update(&mut vcx, |c, cx| c.create_collection("Docs".to_string(), cx));
        tabs.update(&mut vcx, |t, cx| {
            t.open_collection_tab(col_id.clone(), "Docs".to_string(), &req, cx);
        });
        main_view.update_in(&mut vcx, |v, window, cx| {
            v.open_collection_overview(col_id.clone(), cx);
            v.save_request(&SaveRequest, window, cx);
        });
        vcx.run_until_parked();
        assert!(cols.read_with(&vcx, |c, _| c.collection(&col_id).unwrap().items.is_empty()));

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.open_curl_import(&OpenCurlImport, window, cx);
            assert!(v.curl_modal().is_some());
            v.open_curl_import(&OpenCurlImport, window, cx);
            assert!(v.curl_modal().is_none());

            v.open_variables_modal(cx);
            assert!(v.variables_modal.is_some());
            v.open_variables_modal(cx);
            assert!(v.variables_modal.is_none());
        });
    }

    #[gpui::test]
    async fn enter_confirms_delete_request_and_collection_modals(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let cols = main_view.read_with(&vcx, |v, _| v.collections_state().clone());
        let (col_id, req_id) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Temp".to_string(), cx);
            let r = c.create_request(&cid, None, "Bye".to_string(), cx).unwrap();
            (cid, r.id)
        });

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.pending_delete_request = Some((Some(col_id.clone()), req_id.clone(), "Bye".to_string()));
            v.confirm_delete_modal(&ConfirmDeleteModal, window, cx);
        });
        vcx.run_until_parked();
        assert!(!cols.read_with(&vcx, |c, _| c.collection(&col_id).unwrap().contains_request(&req_id)));

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.pending_delete_collection = Some((col_id.clone(), "Temp".to_string()));
            assert!(v.has_pending_delete_collection());
            v.confirm_delete_modal(&ConfirmDeleteModal, window, cx);
        });
        vcx.run_until_parked();
        assert!(cols.read_with(&vcx, |c, _| c.collection(&col_id).is_none()));
    }

    #[gpui::test]
    async fn collection_click_toggles_collapse_only_when_already_open(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, sidebar) = main_view.read_with(&vcx, |v, _| {
            (v.collections_state().clone(), v.sidebar().clone())
        });
        let col_id = cols.update(&mut vcx, |c, cx| c.create_collection("Alpha".to_string(), cx));

        sidebar.update(&mut vcx, |_, cx| {
            cx.emit(SidebarEvent::OpenCollectionOverview(col_id.clone()));
        });
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, cx| {
            v.active_overview().is_some_and(|ov| ov.read(cx).collection_id() == col_id)
        }));
        assert!(!sidebar.read_with(&vcx, |s, _| s.is_collapsed(&col_id)));

        sidebar.update(&mut vcx, |_, cx| {
            cx.emit(SidebarEvent::OpenCollectionOverview(col_id.clone()));
        });
        vcx.run_until_parked();
        assert!(sidebar.read_with(&vcx, |s, _| s.is_collapsed(&col_id)));

        sidebar.update(&mut vcx, |_, cx| {
            cx.emit(SidebarEvent::OpenCollectionOverview(col_id.clone()));
        });
        vcx.run_until_parked();
        assert!(!sidebar.read_with(&vcx, |s, _| s.is_collapsed(&col_id)));
    }

    #[gpui::test]
    async fn unified_import_modal_accepts_json_collection_and_curl(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, req) = main_view.read_with(&vcx, |v, _| {
            (v.collections_state().clone(), v.request_state().clone())
        });

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.open_curl_import(&OpenCurlImport, window, cx);
        });
        let modal = main_view.read_with(&vcx, |v, _| v.curl_modal().unwrap().clone());
        modal.update(&mut vcx, |m, cx| {
            m.set_text_for_import(
                r#"{"info":{"name":"Unified"},"item":[{"name":"Ping","request":{"method":"GET","url":"https://example.com/ping"}}]}"#.to_string(),
                cx,
            );
            m.import(cx);
        });
        vcx.run_until_parked();
        assert_eq!(cols.read_with(&vcx, |c, _| c.collections().len()), 1);
        assert_eq!(cols.read_with(&vcx, |c, _| c.collections()[0].name.clone()), "Unified");

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.open_curl_import(&OpenCurlImport, window, cx);
        });
        let modal = main_view.read_with(&vcx, |v, _| v.curl_modal().unwrap().clone());
        modal.update(&mut vcx, |m, cx| {
            m.set_text_for_import("curl -X POST https://example.com/submit".to_string(), cx);
            m.import(cx);
        });
        vcx.run_until_parked();
        assert_eq!(req.read_with(&vcx, |r, _| r.method()), HttpMethod::Post);
        assert_eq!(req.read_with(&vcx, |r, _| r.url().to_string()), "https://example.com/submit");
    }

    #[gpui::test]
    async fn ctrl_delete_then_enter_keystroke_deletes_request(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });
        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("KeyDel".to_string(), cx);
            let r = c.create_request(&cid, None, "Gone".to_string(), cx).unwrap();
            (cid, r)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &saved, &req, cx);
        });
        vcx.run_until_parked();
        main_view.update_in(&mut vcx, |v, window, cx| {
            window.focus(&v.center_focus_handle, cx);
        });
        vcx.refresh().unwrap();

        vcx.simulate_keystrokes("ctrl-delete");
        vcx.run_until_parked();
        vcx.refresh().unwrap();
        assert!(main_view.read_with(&vcx, |v, _| v.has_pending_delete_request()));

        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(!main_view.read_with(&vcx, |v, _| v.has_pending_delete_request()));
        assert!(
            !cols.read_with(&vcx, |c, _| c
                .collection(&col_id)
                .unwrap()
                .contains_request(&saved.id))
        );
    }

    #[gpui::test]
    async fn ctrl_v_respects_text_input_and_toggles_vars_panel_then_modal(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
            )
        });
        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Vars".to_string(), cx);
            let vid = c.add_collection_variable(&cid, cx).unwrap();
            c.update_collection_variable_key(&cid, &vid, "HOST".to_string(), cx);
            let r = c.create_request(&cid, None, "Get".to_string(), cx).unwrap();
            (cid, r)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id), &saved, &req, cx);
        });
        main_view.update(&mut vcx, |v, cx| {
            v.vars_panel_dismissed = true;
            cx.notify();
        });
        vcx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("https://pasted.example".to_string()));
        });

        editor.update_in(&mut vcx, |ed, window, cx| {
            ed.focus_url_input(window, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-v");
        vcx.run_until_parked();
        assert_eq!(
            req.read_with(&vcx, |r, _| r.url().to_string()),
            "https://pasted.example"
        );
        assert!(main_view.read_with(&vcx, |v, _| v.variables_modal.is_none()));
        assert!(!main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));

        main_view.update_in(&mut vcx, |v, window, cx| {
            window.focus(&v.center_focus_handle, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-v");
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));
        assert!(main_view.read_with(&vcx, |v, _| v.variables_modal.is_none()));

        vcx.simulate_keystrokes("ctrl-v");
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, _| v.variables_modal.is_some()));
    }

    #[gpui::test]
    async fn search_enter_clears_query_focuses_url_and_pin_and_folders_and_layout_work(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, sidebar, tabs, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.sidebar().clone(),
                v.tabs_state().clone(),
                v.request_editor().clone(),
            )
        });
        let (col_id, folder_id, sub_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("Api".to_string(), cx);
            let fid = c.create_folder(&cid, None, "Root".to_string(), cx).unwrap();
            let sid = c.create_folder(&cid, Some(&fid), "Sub".to_string(), cx).unwrap();
            let r = c.create_request(&cid, Some(&sid), "Needle".to_string(), cx).unwrap();
            (cid, fid, sid, r)
        });

        sidebar.update(&mut vcx, |s, cx| {
            assert!(s.has_folders(&col_id, cx));
            assert!(s.has_any_expanded_folder(&col_id, cx));
            s.set_all_folders_collapsed(&col_id, true, cx);
            assert!(s.is_collapsed(&folder_id));
            assert!(s.is_collapsed(&sub_id));
            assert!(!s.has_any_expanded_folder(&col_id, cx));
            s.set_all_folders_collapsed(&col_id, false, cx);
            assert!(!s.is_collapsed(&folder_id));
            assert!(!s.is_collapsed(&sub_id));
        });

        sidebar.update(&mut vcx, |s, cx| {
            s.search_input().update(cx, |input, cx| {
                input.set_text("Needle", cx);
            });
            s.open_selected_search_match(cx);
        });
        vcx.run_until_parked();
        vcx.refresh().unwrap();

        assert_eq!(
            sidebar.read_with(&vcx, |s, cx| s.search_input().read(cx).text().to_string()),
            "Needle"
        );
        assert!(vcx.update(|window, cx| {
            editor.read(cx).url_input().read(cx).focus_handle(cx).is_focused(window)
        }));
        assert!(tabs.read_with(&vcx, |t, _| t.active_tab().unwrap().is_preview));

        sidebar.update(&mut vcx, |_, cx| {
            cx.emit(SidebarEvent::OpenSavedRequest {
                collection_id: Some(col_id.clone()),
                request: saved,
                pin: true,
                focus_url: false,
            });
        });
        vcx.run_until_parked();
        assert!(!tabs.read_with(&vcx, |t, _| t.active_tab().unwrap().is_preview));

        editor.update(&mut vcx, |ed, cx| {
            assert_eq!(ed.layout_mode(), RequestLayoutMode::SideBySide);
            ed.toggle_layout_mode(cx);
            assert_eq!(ed.layout_mode(), RequestLayoutMode::Stacked);
        });
    }

    #[gpui::test]
    async fn ctrl_shift_v_closes_right_vars_panel(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });
        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("VarsPanel".to_string(), cx);
            c.add_collection_variable(&cid, cx);
            let r = c.create_request(&cid, None, "Ping".to_string(), cx).unwrap();
            (cid, r)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id), &saved, &req, cx);
        });
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));

        main_view.update_in(&mut vcx, |v, window, cx| {
            window.focus(&v.center_focus_handle, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-shift-v");
        vcx.run_until_parked();
        assert!(!main_view.read_with(&vcx, |v, cx| v.is_collection_vars_panel_visible(cx)));
    }

    #[gpui::test]
    async fn ctrl_f_activates_local_find_in_body_and_response_without_sidebar_search(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            crate::views::response_panel::register_response_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, editor, response_panel, sidebar) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
                v.response_panel().clone(),
                v.sidebar().clone(),
            )
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_new_tab(&req, cx);
        });
        req.update(&mut vcx, |r, cx| {
            r.set_method(HttpMethod::Post, cx);
            r.set_body_kind(crate::models::http::RequestBodyKind::Raw, cx);
            r.set_raw_content("{\"needle\": \"one\", \"other\": \"needle\"}".to_string(), cx);
            let body = "{\"alpha\": \"foo\", \"beta\": \"foo\"}".to_string();
            r.set_response_for_test(
                crate::models::http::HttpResponseData {
                    status: 200,
                    status_text: "OK".to_string(),
                    headers: vec![],
                    body_bytes: body.as_bytes().to_vec(),
                    size_bytes: body.len(),
                    body_text: body,
                    duration_ms: 10,
                },
                cx,
            );
        });
        editor.update(&mut vcx, |ed, cx| ed.set_active_tab_for_test(2, cx));
        vcx.run_until_parked();
        vcx.refresh().unwrap();

        let raw_input = editor.read_with(&vcx, |ed, cx| ed.body_editor().read(cx).raw_input().clone());
        raw_input.update_in(&mut vcx, |input, window, cx| {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        assert!(raw_input.read_with(&vcx, |input, _| input.is_find_bar_open()));
        assert!(!vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));

        response_panel.update_in(&mut vcx, |panel, window, cx| {
            let focus = panel.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        vcx.refresh().unwrap();
        assert!(response_panel.read_with(&vcx, |p, _| p.is_find_bar_open()));
        assert!(!vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));

        let find_input = response_panel
            .read_with(&vcx, |p, _| p.find_input().unwrap().clone());
        find_input.update(&mut vcx, |input, cx| {
            input.set_text("foo", cx);
            cx.emit(crate::views::text_input::TextInputEvent::Changed("foo".to_string()));
        });
        vcx.run_until_parked();
        assert_eq!(response_panel.read_with(&vcx, |p, _| p.find_match_count()), 2);

        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!response_panel.read_with(&vcx, |p, _| p.is_find_bar_open()));

        main_view.update_in(&mut vcx, |v, window, cx| {
            window.focus(&v.center_focus_handle, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        assert!(vcx.update(|window, cx| sidebar.read(cx).is_search_focused(window, cx)));
    }

    #[gpui::test]
    async fn beautify_sets_visual_feedback_flag_on_valid_json(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
            )
        });
        tabs.update(&mut vcx, |t, cx| t.open_new_tab(&req, cx));
        req.update(&mut vcx, |r, cx| {
            r.set_body_kind(crate::models::http::RequestBodyKind::Raw, cx);
            r.set_raw_content("{\"a\":1}".to_string(), cx);
        });
        let body_editor = editor.read_with(&vcx, |ed, _| ed.body_editor().clone());
        body_editor.update(&mut vcx, |be, cx| {
            assert!(!be.is_beautified_raw());
            be.trigger_beautify_raw_for_test(cx);
            assert!(be.is_beautified_raw());
        });
    }

    #[gpui::test]
    async fn headers_add_row_focuses_new_header_key_input(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
            )
        });
        tabs.update(&mut vcx, |t, cx| t.open_new_tab(&req, cx));
        editor.update(&mut vcx, |ed, cx| ed.set_active_tab_for_test(1, cx));
        let headers_editor = editor.read_with(&vcx, |ed, _| ed.headers_editor().clone());
        headers_editor.update(&mut vcx, |he, cx| {
            he.add_row_for_test(cx);
        });
        vcx.run_until_parked();
        vcx.refresh().unwrap();

        let new_id = req.read_with(&vcx, |r, _| r.headers().last().unwrap().id.clone());
        let key_focus = headers_editor
            .read_with(&vcx, |he, cx| he.row_key_focus_handle(&new_id, cx))
            .unwrap();
        assert!(vcx.update(|window, _| key_focus.is_focused(window)));
    }

    #[gpui::test]
    async fn variables_modal_defaults_to_collection_and_right_panel_add_opens_modal_with_focused_new_var(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, panel) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.collection_vars_panel().clone(),
            )
        });
        let (col_id, saved) = cols.update(&mut vcx, |c, cx| {
            let cid = c.create_collection("VarModal".to_string(), cx);
            c.add_collection_variable(&cid, cx);
            let r = c.create_request(&cid, None, "Req".to_string(), cx).unwrap();
            (cid, r)
        });
        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_id.clone()), &saved, &req, cx);
        });
        vcx.run_until_parked();

        main_view.update(&mut vcx, |v, cx| v.open_variables_modal(cx));
        let modal = main_view.read_with(&vcx, |v, _| v.variables_modal().unwrap().clone());
        assert!(modal.read_with(&vcx, |m, _| m.is_collection_scope()));
        main_view.update(&mut vcx, |v, cx| v.open_variables_modal(cx));
        assert!(main_view.read_with(&vcx, |v, _| v.variables_modal().is_none()));

        panel.update(&mut vcx, |_, cx| {
            cx.emit(CollectionVarsPanelEvent::AddVariable(col_id.clone()));
        });
        vcx.run_until_parked();
        vcx.refresh().unwrap();

        assert_eq!(cols.read_with(&vcx, |c, _| c.collection_variables(&col_id).len()), 2);
        let modal = main_view.read_with(&vcx, |v, _| v.variables_modal().unwrap().clone());
        assert!(modal.read_with(&vcx, |m, _| m.is_collection_scope()));
        let new_var_id = cols.read_with(&vcx, |c, _| c.collection_variables(&col_id)[1].id.clone());
        let key_focus = modal
            .read_with(&vcx, |m, cx| m.row_key_focus_handle(&new_var_id, cx))
            .unwrap();
        assert!(vcx.update(|window, _| key_focus.is_focused(window)));
    }

    #[gpui::test]
    async fn ctrl_f_selects_existing_find_text_and_ctrl_h_focuses_replace_input(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::views::text_input::register_key_bindings(cx);
            crate::views::response_panel::register_response_key_bindings(cx);
            register_workspace_key_bindings(cx);
        });
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, editor, response_panel) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
                v.response_panel().clone(),
            )
        });
        tabs.update(&mut vcx, |t, cx| t.open_new_tab(&req, cx));
        req.update(&mut vcx, |r, cx| {
            r.set_body_kind(crate::models::http::RequestBodyKind::Raw, cx);
            r.set_raw_content("{\"hello\": \"world\"}".to_string(), cx);
            let body = "{\"hello\": \"world\"}".to_string();
            r.set_response_for_test(
                crate::models::http::HttpResponseData {
                    status: 200,
                    status_text: "OK".to_string(),
                    headers: vec![],
                    body_bytes: body.as_bytes().to_vec(),
                    size_bytes: body.len(),
                    body_text: body,
                    duration_ms: 5,
                },
                cx,
            );
        });
        editor.update(&mut vcx, |ed, cx| ed.set_active_tab_for_test(2, cx));
        vcx.run_until_parked();
        vcx.refresh().unwrap();

        let raw_input = editor.read_with(&vcx, |ed, cx| ed.body_editor().read(cx).raw_input().clone());
        raw_input.update_in(&mut vcx, |input, window, cx| {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        vcx.refresh().unwrap();
        let body_find = raw_input.read_with(&vcx, |input, _| input.find_input().unwrap().clone());
        body_find.update(&mut vcx, |input, cx| input.set_text("hello", cx));

        raw_input.update_in(&mut vcx, |input, window, cx| {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        assert_eq!(body_find.read_with(&vcx, |input, _| input.selected_range()), 0..5);

        raw_input.update_in(&mut vcx, |input, window, cx| {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-h");
        vcx.run_until_parked();
        vcx.refresh().unwrap();
        assert!(raw_input.read_with(&vcx, |input, _| input.is_replace_bar_open()));
        let replace_focus = raw_input
            .read_with(&vcx, |input, cx| input.replace_input().unwrap().read(cx).focus_handle(cx));
        assert!(vcx.update(|window, _| replace_focus.is_focused(window)));

        response_panel.update_in(&mut vcx, |panel, window, cx| {
            let focus = panel.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        vcx.refresh().unwrap();
        let resp_find = response_panel.read_with(&vcx, |p, _| p.find_input().unwrap().clone());
        resp_find.update(&mut vcx, |input, cx| input.set_text("world", cx));

        response_panel.update_in(&mut vcx, |panel, window, cx| {
            let focus = panel.focus_handle(cx);
            window.focus(&focus, cx);
        });
        vcx.refresh().unwrap();
        vcx.simulate_keystrokes("ctrl-f");
        vcx.run_until_parked();
        assert_eq!(resp_find.read_with(&vcx, |input, _| input.selected_range()), 0..5);
    }

    #[gpui::test]
    async fn variables_modal_selects_active_collection_from_collection_tab_and_request_tab(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
            )
        });
        let (col_a, col_b, req_b) = cols.update(&mut vcx, |c, cx| {
            let a = c.create_collection("Alpha".to_string(), cx);
            let b = c.create_collection("Beta".to_string(), cx);
            let r = c.create_request(&b, None, "InBeta".to_string(), cx).unwrap();
            (a, b, r)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_collection_tab(col_b.clone(), "Beta".to_string(), &req, cx);
        });
        main_view.update(&mut vcx, |v, cx| {
            v.open_collection_overview(col_b.clone(), cx);
            v.open_variables_modal(cx);
        });
        let modal = main_view.read_with(&vcx, |v, _| v.variables_modal().unwrap().clone());
        assert_eq!(
            modal.read_with(&vcx, |m, _| m.selected_collection_id().map(ToOwned::to_owned)),
            Some(col_b.clone())
        );
        main_view.update(&mut vcx, |v, cx| v.open_variables_modal(cx));

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_b.clone()), &req_b, &req, cx);
        });
        main_view.update(&mut vcx, |v, cx| {
            v.active_overview = None;
            v.open_variables_modal(cx);
        });
        let modal = main_view.read_with(&vcx, |v, _| v.variables_modal().unwrap().clone());
        assert_eq!(
            modal.read_with(&vcx, |m, _| m.selected_collection_id().map(ToOwned::to_owned)),
            Some(col_b)
        );
        assert_ne!(
            modal.read_with(&vcx, |m, _| m.selected_collection_id().map(ToOwned::to_owned)),
            Some(col_a)
        );
    }

    #[gpui::test]
    async fn ctrl_n_inherits_collection_context_shows_breadcrumb_and_saves_to_root_otherwise(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (cols, tabs, req, editor) = main_view.read_with(&vcx, |v, _| {
            (
                v.collections_state().clone(),
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
            )
        });

        main_view.update_in(&mut vcx, |v, window, cx| {
            v.new_request_tab(&NewRequestTab, window, cx);
        });
        assert_eq!(
            editor.read_with(&vcx, |ed, cx| ed.breadcrumb_segments_for_test(cx)),
            vec!["Unsaved", "Untitled Request"]
        );
        main_view.update_in(&mut vcx, |v, window, cx| {
            v.save_request(&SaveRequest, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(cols.read_with(&vcx, |c, _| c.root_requests().len()), 1);
        assert!(cols.read_with(&vcx, |c, _| c.collections().is_empty()));
        assert_eq!(
            editor.read_with(&vcx, |ed, cx| ed.breadcrumb_segments_for_test(cx)),
            vec!["Untitled Request"]
        );

        let (col_a, col_b, req_b) = cols.update(&mut vcx, |c, cx| {
            let a = c.create_collection("FirstCol".to_string(), cx);
            let b = c.create_collection("SecondCol".to_string(), cx);
            let r = c.create_request(&b, None, "ExistingB".to_string(), cx).unwrap();
            (a, b, r)
        });

        tabs.update(&mut vcx, |t, cx| {
            t.open_collection_tab(col_b.clone(), "SecondCol".to_string(), &req, cx);
        });
        main_view.update_in(&mut vcx, |v, window, cx| {
            v.open_collection_overview(col_b.clone(), cx);
            v.new_request_tab(&NewRequestTab, window, cx);
        });
        assert_eq!(
            editor.read_with(&vcx, |ed, cx| ed.breadcrumb_segments_for_test(cx)),
            vec!["SecondCol", "Untitled Request"]
        );
        main_view.update_in(&mut vcx, |v, window, cx| {
            v.save_request(&SaveRequest, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(cols.read_with(&vcx, |c, _| c.collection(&col_a).unwrap().items.len()), 0);
        assert_eq!(cols.read_with(&vcx, |c, _| c.collection(&col_b).unwrap().items.len()), 2);

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(Some(col_b.clone()), &req_b, &req, cx);
        });
        main_view.update_in(&mut vcx, |v, window, cx| {
            v.new_request_tab(&NewRequestTab, window, cx);
            v.save_request(&SaveRequest, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(cols.read_with(&vcx, |c, _| c.collection(&col_a).unwrap().items.len()), 0);
        assert_eq!(cols.read_with(&vcx, |c, _| c.collection(&col_b).unwrap().items.len()), 3);
        assert_eq!(cols.read_with(&vcx, |c, _| c.root_requests().len()), 1);
    }

    #[gpui::test]
    async fn response_copy_button_and_field_click_and_context_menu_copy_values_and_objects(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, panel) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.response_panel().clone(),
            )
        });
        let raw_json = r#"{"name":"Alice","user":{"id":1},"tags":["a","b"]}"#.to_string();
        tabs.update(&mut vcx, |t, cx| t.open_new_tab(&req, cx));
        req.update(&mut vcx, |r, cx| {
            r.set_response_for_test(
                crate::models::http::HttpResponseData {
                    status: 200,
                    status_text: "OK".to_string(),
                    headers: vec![],
                    body_bytes: raw_json.as_bytes().to_vec(),
                    size_bytes: raw_json.len(),
                    body_text: raw_json,
                    duration_ms: 12,
                },
                cx,
            );
        });
        vcx.run_until_parked();

        panel.update(&mut vcx, |p, cx| {
            assert!(!p.is_copied_body());
            p.trigger_copy_body_for_test(cx);
            assert!(p.is_copied_body());
        });

        let formatted = panel.read_with(&vcx, |p, _| p.formatted_body_for_test().to_string());
        let name_key_off = formatted.find("\"name\"").unwrap() + 1;
        let alice_val_off = formatted.find("\"Alice\"").unwrap() + 1;
        let user_key_off = formatted.find("\"user\"").unwrap() + 1;

        panel.update(&mut vcx, |p, cx| {
            assert!(p.click_copy_at_offset(name_key_off, cx));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("Alice")
            );
            assert_eq!(p.copied_toast(), Some("Copied \"name\""));

            assert!(p.click_copy_at_offset(user_key_off, cx));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("{\n  \"id\": 1\n}")
            );

            assert!(p.click_copy_at_offset(alice_val_off, cx));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("Alice")
            );
        });

        let name_menu = panel
            .read_with(&vcx, |p, _| {
                p.context_menu_for_offset(name_key_off, gpui::point(px(10.0), px(10.0)))
            })
            .unwrap();
        assert_eq!(name_menu.copy_value.as_deref(), Some("Alice"));
        assert_eq!(name_menu.copy_key.as_deref(), Some("name"));
        assert!(name_menu.copy_object.is_some());

        let user_menu = panel
            .read_with(&vcx, |p, _| {
                p.context_menu_for_offset(user_key_off, gpui::point(px(10.0), px(10.0)))
            })
            .unwrap();
        assert_eq!(user_menu.copy_object.as_deref(), Some("{\n  \"id\": 1\n}"));
        assert_eq!(user_menu.copy_key.as_deref(), Some("user"));

        let initial_lines = panel.read_with(&vcx, |p, _| p.visible_line_count());
        panel.update(&mut vcx, |p, cx| {
            p.toggle_fold_line_for_test(0, cx);
            assert_eq!(p.folded_line_count(), 1);
            assert_eq!(p.visible_line_count(), 1);
            p.toggle_fold_line_for_test(0, cx);
            assert_eq!(p.visible_line_count(), initial_lines);
        });

        panel.update_in(&mut vcx, |p, window, cx| {
            p.select_all_and_copy_for_test(window, cx);
            assert_eq!(p.selected_text().as_deref(), Some(formatted.as_str()));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some(formatted.as_str())
            );
        });
    }

    #[gpui::test]
    async fn copied_toast_visible_in_both_modes_and_body_context_menu_works(
        cx: &mut TestAppContext,
    ) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let (tabs, req, editor, panel) = main_view.read_with(&vcx, |v, _| {
            (
                v.tabs_state().clone(),
                v.request_state().clone(),
                v.request_editor().clone(),
                v.response_panel().clone(),
            )
        });
        let raw_json = "{\n  \"name\": \"Alice\",\n  \"meta\": {\n    \"ok\": true\n  }\n}".to_string();
        tabs.update(&mut vcx, |t, cx| t.open_new_tab(&req, cx));
        req.update(&mut vcx, |r, cx| {
            r.set_body_kind(crate::models::http::RequestBodyKind::Raw, cx);
            r.set_raw_content(raw_json.clone(), cx);
            r.set_response_for_test(
                crate::models::http::HttpResponseData {
                    status: 200,
                    status_text: "OK".to_string(),
                    headers: vec![],
                    body_bytes: raw_json.as_bytes().to_vec(),
                    size_bytes: raw_json.len(),
                    body_text: raw_json.clone(),
                    duration_ms: 8,
                },
                cx,
            );
        });
        vcx.run_until_parked();

        let body_editor = editor.read_with(&vcx, |ed, _| ed.body_editor().clone());
        let raw_input = body_editor.read_with(&vcx, |be, _| be.raw_input().clone());
        assert!(body_editor.read_with(&vcx, |be, _| be.is_side_by_side()));

        let name_off = raw_json.find("\"name\"").unwrap() + 1;
        let meta_off = raw_json.find("\"meta\"").unwrap() + 1;

        panel.update(&mut vcx, |p, cx| {
            assert!(p.click_copy_at_offset(name_off, cx));
            assert!(p.copied_toast().is_some());
        });

        editor.update(&mut vcx, |ed, cx| ed.toggle_layout_mode(cx));
        assert!(!body_editor.read_with(&vcx, |be, _| be.is_side_by_side()));
        assert!(panel.read_with(&vcx, |p, _| p.copied_toast().is_some()));

        let body_name_menu = raw_input
            .read_with(&vcx, |input, _| input.json_context_menu_for_offset(name_off))
            .unwrap();
        assert_eq!(body_name_menu.copy_value.as_deref(), Some("Alice"));
        assert_eq!(body_name_menu.copy_key.as_deref(), Some("name"));
        assert!(body_name_menu.copy_object.is_some());

        let body_meta_menu = raw_input
            .read_with(&vcx, |input, _| input.json_context_menu_for_offset(meta_off))
            .unwrap();
        assert_eq!(body_meta_menu.copy_object.as_deref(), Some("{\n  \"ok\": true\n}"));
        assert_eq!(body_meta_menu.copy_key.as_deref(), Some("meta"));

        assert!(!main_view.read_with(&vcx, |v, _| v.has_response_value_context_menu()));
        body_editor.update(&mut vcx, |_, cx| {
            cx.emit(crate::views::body_editor::BodyEditorEvent::OpenJsonContextMenu {
                position: gpui::point(px(40.0), px(80.0)),
                copy: body_name_menu,
            });
        });
        vcx.run_until_parked();
        assert!(main_view.read_with(&vcx, |v, _| v.has_response_value_context_menu()));
    }

    #[gpui::test]
    async fn layout_mode_persists_across_reopen(cx: &mut TestAppContext) {
        let (window, storage) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let editor = main_view.read_with(&vcx, |v, _| v.request_editor().clone());

        assert_eq!(
            editor.read_with(&vcx, |ed, _| ed.layout_mode()),
            RequestLayoutMode::SideBySide
        );

        editor.update(&mut vcx, |ed, cx| ed.toggle_layout_mode(cx));
        vcx.run_until_parked();

        assert_eq!(
            editor.read_with(&vcx, |ed, _| ed.layout_mode()),
            RequestLayoutMode::Stacked
        );
        assert_eq!(
            storage.load_settings().unwrap().layout_mode,
            RequestLayoutMode::Stacked
        );

        let window2 = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    let cols = cx.new(|_| CollectionsState::new());
                    let hist = cx.new(|_| HistoryState::new());
                    let vars = cx.new(|_| VariablesState::new());
                    let settings = cx.new(|_| SettingsState::new());
                    settings.update(cx, |s, cx| s.load(cx));
                    let tabs = cx.new(|_| TabsState::new());
                    let state = cx.new(|_| RequestState::new());
                    let updater = cx.new(|_| UpdaterState::new());
                    cx.new(|cx| {
                        MainView::new(cols, hist, vars, settings, tabs, state, updater, cx)
                    })
                })
            })
            .await
            .unwrap();
        let mut vcx2 = VisualTestContext::from_window(window2.into(), cx);
        vcx2.run_until_parked();
        let main_view2 = window2.root(&mut vcx2).unwrap();
        let editor2 = main_view2.read_with(&vcx2, |v, _| v.request_editor().clone());
        let body_editor2 = editor2.read_with(&vcx2, |ed, _| ed.body_editor().clone());

        assert_eq!(
            editor2.read_with(&vcx2, |ed, _| ed.layout_mode()),
            RequestLayoutMode::Stacked
        );
        assert!(!body_editor2.read_with(&vcx2, |be, _| be.is_side_by_side()));
    }

    #[gpui::test]
    async fn collection_overview_add_variable_focuses_new_input(cx: &mut TestAppContext) {
        let (window, _) = open_test_window(cx).await;
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let main_view = window.root(&mut vcx).unwrap();
        let cols = main_view.read_with(&vcx, |v, _| v.collections_state().clone());

        let col_id = cols.update(&mut vcx, |c, cx| c.create_collection("Focus Test".to_string(), cx));
        vcx.run_until_parked();

        main_view.update_in(&mut vcx, |v, _window, cx| {
            v.open_collection_overview(col_id.clone(), cx);
        });
        vcx.run_until_parked();

        let overview = main_view
            .read_with(&vcx, |v, _| v.active_overview().cloned())
            .unwrap();
        overview.update(&mut vcx, |ov, cx| {
            ov.show_variables_section_for_test(cx);
            ov.add_variable_for_test(cx);
        });
        vcx.run_until_parked();

        let new_var_id = cols
            .read_with(&vcx, |c, _| c.collection_variables(&col_id))
            .last()
            .unwrap()
            .id
            .clone();
        let is_focused = vcx.update(|window, cx| {
            overview
                .read(cx)
                .var_row_key_focus_handle(&new_var_id, cx)
                .is_some_and(|handle| handle.is_focused(window))
        });
        assert!(is_focused);
    }
}
