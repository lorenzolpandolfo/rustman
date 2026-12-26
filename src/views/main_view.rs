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
use crate::state::tabs::{TabKind, TabsState};
use crate::state::variables::VariablesState;
use crate::views::collection_overview::{CollectionOverviewEvent, CollectionOverviewView};
use crate::views::collection_vars_panel::{CollectionVarsPanelEvent, CollectionVarsPanelView};
use crate::views::curl_import_modal::{
    ConfirmCurlImport, CurlImportModalEvent, CurlImportModalView,
};
use crate::views::history_detail::{HistoryDetailEvent, HistoryDetailView};
use crate::views::request_editor::RequestEditorView;
use crate::views::request_tabs::{RequestTabsEvent, RequestTabsView};
use crate::views::response_panel::{ResponsePanelEvent, ResponsePanelView};
use crate::views::runner_view::{RunnerView, RunnerViewEvent};
use crate::views::sidebar::{SidebarContextTarget, SidebarEvent, SidebarView};
use crate::views::variables_modal::{VariablesModalEvent, VariablesModalView};

const DEFAULT_EDITOR_HEIGHT: f32 = 260.0;
const MIN_EDITOR_HEIGHT: f32 = 120.0;
const MAX_EDITOR_HEIGHT: f32 = 620.0;
const DEFAULT_SIDEBAR_WIDTH: f32 = 260.0;
const MIN_SIDEBAR_WIDTH: f32 = 180.0;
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
        GlobalZoomReset
    ]
);

pub fn register_workspace_key_bindings(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("escape", CloseModal, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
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
        KeyBinding::new("cmd-f", FocusSidebarSearch, None),
        KeyBinding::new("cmd-w", CloseActiveTab, None),
        KeyBinding::new("cmd-=", GlobalZoomIn, None),
        KeyBinding::new("cmd-+", GlobalZoomIn, None),
        KeyBinding::new("cmd-shift-=", GlobalZoomIn, None),
        KeyBinding::new("cmd--", GlobalZoomOut, None),
        KeyBinding::new("cmd-0", GlobalZoomReset, None),
        KeyBinding::new("cmd-enter", SendRequest, None),
        KeyBinding::new("cmd-enter", ConfirmCurlImport, Some("CurlImportModal")),
    ]);

    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-n", NewRequestTab, None),
        KeyBinding::new("ctrl-o", OpenCurlImport, None),
        KeyBinding::new("ctrl-s", SaveRequest, None),
        KeyBinding::new("ctrl-e", RenameActiveRequest, None),
        KeyBinding::new("ctrl-d", DuplicateActiveRequest, None),
        KeyBinding::new("ctrl-delete", DeleteActiveRequest, None),
        KeyBinding::new("ctrl-f", FocusSidebarSearch, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("ctrl-=", GlobalZoomIn, None),
        KeyBinding::new("ctrl-+", GlobalZoomIn, None),
        KeyBinding::new("ctrl-shift-=", GlobalZoomIn, None),
        KeyBinding::new("ctrl--", GlobalZoomOut, None),
        KeyBinding::new("ctrl-0", GlobalZoomReset, None),
        KeyBinding::new("ctrl-enter", SendRequest, None),
        KeyBinding::new("ctrl-enter", ConfirmCurlImport, Some("CurlImportModal")),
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
    collections_state: Entity<CollectionsState>,
    history_state: Entity<HistoryState>,
    variables_state: Entity<VariablesState>,
    tabs_state: Entity<TabsState>,
    request_state: Entity<RequestState>,
    runner_state: Entity<RunnerState>,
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
    response_value_context_menu: Option<(Point<Pixels>, String)>,
    curl_modal: Option<Entity<CurlImportModalView>>,
    variables_modal: Option<Entity<VariablesModalView>>,
    pending_delete_var: Option<(String, String, String)>,
    pending_delete_request: Option<(String, String, String)>,
    needs_center_focus: bool,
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
        tabs_state: Entity<TabsState>,
        request_state: Entity<RequestState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar_cols = collections_state.clone();
        let sidebar_hist = history_state.clone();
        let sidebar_req = request_state.clone();
        let sidebar = cx.new(|cx| SidebarView::new(sidebar_cols, sidebar_hist, sidebar_req, cx));

        let tabs_for_bar = tabs_state.clone();
        let req_for_bar = request_state.clone();
        let request_tabs = cx.new(|cx| RequestTabsView::new(tabs_for_bar, req_for_bar, cx));

        let editor_cols = collections_state.clone();
        let editor_vars = variables_state.clone();
        let editor_req = request_state.clone();
        let request_editor =
            cx.new(|cx| RequestEditorView::new(editor_cols, editor_vars, editor_req, cx));

        let response_state = request_state.clone();
        let response_panel = cx.new(|cx| ResponsePanelView::new(response_state, cx));

        let vars_cols = collections_state.clone();
        let collection_vars_panel = cx.new(|cx| CollectionVarsPanelView::new(vars_cols, cx));
        let vars_panel_sub =
            cx.subscribe(&collection_vars_panel, |this, _, event, cx| match event {
                CollectionVarsPanelEvent::Close => {
                    this.vars_panel_dismissed = true;
                    cx.notify();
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
                });
                cx.notify();
            }
            SidebarEvent::SelectHistoryEntry(entry_id) => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = None;
                this.close_runner_view(cx);
                this.open_history_detail(entry_id.clone(), cx);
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
                    tabs.sync_moved_requests(&ids, &cid, cx);
                });
                this.request_state.update(cx, |req, cx| {
                    req.sync_moved_collection(&ids, &cid, cx);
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
            ResponsePanelEvent::OpenValueContextMenu { position, value } => {
                this.context_menu = None;
                this.tab_context_menu = None;
                this.response_value_context_menu = Some((*position, value.clone()));
                cx.notify();
            }
        });

        Self {
            focus_handle: cx.focus_handle(),
            center_focus_handle: cx.focus_handle(),
            collections_state,
            history_state,
            variables_state,
            tabs_state,
            request_state,
            runner_state,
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
            needs_center_focus: false,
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
                cols_obs,
                req_obs,
                tabs_obs,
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
        if self.tabs_state.read(cx).tabs().is_empty() {
            return None;
        }
        self.request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned)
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
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        self.active_overview = None;
        self._overview_subscription = None;
        self.close_history_detail(cx);
        self.close_runner_view(cx);
        let req = self.request_state.clone();
        self.tabs_state
            .update(cx, |tabs, cx| tabs.open_new_tab(&req, cx));
        self.sync_collection_vars_panel(cx);
        self.request_editor.update(cx, |editor, cx| {
            editor.focus_url_input(window, cx);
        });
        cx.notify();
    }

    fn sync_view_with_active_tab(&mut self, cx: &mut Context<Self>) {
        let collection_id = self
            .tabs_state
            .read(cx)
            .active_tab()
            .and_then(|tab| match &tab.kind {
                TabKind::Collection { collection_id } => Some(collection_id.clone()),
                TabKind::Request => None,
            });
        if let Some(cid) = collection_id {
            self.open_collection_overview(cid, cx);
        } else {
            self.active_overview = None;
            self._overview_subscription = None;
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
                    this.close_history_detail(cx);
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
            return;
        }
        let active_col = self
            .request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned);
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

    fn open_curl_import(&mut self, _: &OpenCurlImport, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.tab_context_menu = None;
        self.response_value_context_menu = None;
        if self.curl_modal.is_some() {
            return;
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
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.curl_modal.is_some()
            || self.variables_modal.is_some()
            || self.pending_delete_var.is_some()
            || self.pending_delete_request.is_some()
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
        if let (Some(cid), Some(rid)) = (col_id, req_id) {
            self.context_menu = None;
            self.tab_context_menu = None;
            self.response_value_context_menu = None;
            self.pending_delete_request = Some((cid, rid, req_name));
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
        let req_state = self.request_state.clone();
        self.collections_state.update(cx, |cols, cx| {
            cols.save_current_request(&req_state, cx);
        });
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
        if let (Some(col_id), Some(req_id)) = (col_id, req_id) {
            self.sidebar.update(cx, |s, cx| {
                s.duplicate_and_open_request(col_id, req_id, cx);
            });
        }
    }

    fn copy_saved_request_as_curl(
        &self,
        collection_id: &str,
        request_id: &str,
        cx: &mut Context<Self>,
    ) {
        let cols = self.collections_state.read(cx);
        let Some(col) = cols.collection(collection_id) else {
            return;
        };
        let Some(saved) = col.find_request(request_id) else {
            return;
        };
        let globals = self.variables_state.read(cx).globals().to_vec();
        let ancestors = col.ancestor_auths_for_request(request_id);
        let raw = variables::build_raw_request(&saved.request);
        let resolved = variables::finalize_request_for_send(
            &raw,
            &saved.request.auth,
            &globals,
            &col.variables,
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
        collection_id: String,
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
                cols.update(cx, |c, cx| {
                    c.export_request_to_path(&collection_id, &request_id, path, cx);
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
        position: Point<Pixels>,
        value: String,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let clamped = clamp_menu_position(position, 170.0, 44.0, viewport);
        let card = div()
            .id("response-value-context-menu")
            .absolute()
            .left(clamped.x)
            .top(clamped.y)
            .min_w(px(160.0))
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.menu_item(
                "ctx-resp-copy-value",
                "Copy value",
                None,
                false,
                move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    this.response_value_context_menu = None;
                },
                cx,
            ));

        div()
            .id("response-value-context-menu-backdrop")
            .absolute()
            .inset_0()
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
            SidebarContextTarget::Collection { .. } => 240.0,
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
                            this.copy_saved_request_as_curl(&c_curl, &r_curl, cx);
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
                    ))
                    .child(self.menu_item(
                        "ctx-req-export-col",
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
                                    c3.clone(),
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
                                s.delete_node_item(c5.clone(), f5.clone(), cx);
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
                                s.start_rename_target(c3.clone(), None, n3.clone(), window, cx);
                            });
                        },
                        cx,
                    ))
                    .child(divider())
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
                            if this
                                .active_overview
                                .as_ref()
                                .is_some_and(|ov| ov.read(cx).collection_id() == c5)
                            {
                                this.active_overview = None;
                            }
                            this.sidebar.update(cx, |s, cx| {
                                s.delete_collection_item(c5.clone(), cx);
                            });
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
                            this.open_history_detail(id_inspect.clone(), cx);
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
                            if this.history_state.read(cx).selected_id() == Some(id_del.as_str()) {
                                this.close_history_detail(cx);
                            }
                            this.history_state
                                .update(cx, |h, cx| h.delete_entry(&id_del, cx));
                        },
                        cx,
                    ));
            }
        }

        div()
            .id("context-menu-backdrop")
            .absolute()
            .inset_0()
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
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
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
        collection_id: String,
        request_id: String,
        request_name: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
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

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(24.0))
            .p(px(24.0))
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
                    )
                    .child(shortcut_row("welcome-send", "Send Request", "Ctrl + Enter")),
            )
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
    pub fn confirm_pending_delete_request(&mut self, cx: &mut Context<Self>) {
        if let Some((col_id, req_id, _)) = self.pending_delete_request.take() {
            self.sidebar.update(cx, |s, cx| {
                s.delete_node_item(col_id, req_id, cx);
            });
            self.needs_center_focus = true;
            cx.notify();
        }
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
        if self.needs_center_focus || window.focused(cx).is_none() {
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

        if let Some((pos, value)) = self.response_value_context_menu.clone() {
            root = root.child(self.render_response_value_context_menu(pos, value, viewport, cx));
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

    async fn open_test_window(
        cx: &mut TestAppContext,
    ) -> (gpui::WindowHandle<MainView>, FakeStorage) {
        let storage = FakeStorage::default();
        cx.set_global(StorageService::new(Arc::new(storage.clone())));
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    let cols = cx.new(|_| CollectionsState::new());
                    let hist = cx.new(|_| HistoryState::new());
                    let vars = cx.new(|_| VariablesState::new());
                    let tabs = cx.new(|_| TabsState::new());
                    let state = cx.new(|_| RequestState::new());
                    cx.new(|cx| MainView::new(cols, hist, vars, tabs, state, cx))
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

        req.update(&mut vcx, |r, cx| {
            r.load_saved_request(saved.0.clone(), &saved.1, cx);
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
            t.open_saved_request(col_id, &saved, &req, cx);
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
            t.open_saved_request(col_id.clone(), &r1, &req, cx);
            t.pin_active_tab(cx);
            t.open_saved_request(col_id.clone(), &r2, &req, cx);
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
            t.open_saved_request(col_id.clone(), &saved, &req, cx);
            assert!(t.tabs()[0].is_preview);
        });

        main_view.update(&mut vcx, |view, cx| {
            view.copy_saved_request_as_curl(&col_id, &saved.id, cx);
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
            cx.emit(ResponsePanelEvent::OpenValueContextMenu {
                position: gpui::point(px(120.0), px(200.0)),
                value: "secret-token".to_string(),
            });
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
            t.open_saved_request(col_id.clone(), &post_no_params, &req, cx);
        });
        vcx.run_until_parked();
        assert!(editor.read_with(&vcx, |e, _| e.is_body_tab_active()));

        tabs.update(&mut vcx, |t, cx| {
            t.open_saved_request(col_id, &post_with_params, &req, cx);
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
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(req.read_with(&vcx, |r, _| r.request_name().to_string()), "Item One");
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
            t.open_saved_request(col_id.clone(), &saved, &req, cx);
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
            t.open_saved_request(col_id.clone(), &saved, &req, cx);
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
            t.open_saved_request(col_a.clone(), &saved, &req, cx);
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
                new_collection_id: col_b.clone(),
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
}
