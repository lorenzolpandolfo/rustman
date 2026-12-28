use std::time::Duration;

use gpui::{
    App, ClipboardItem, Context, CursorStyle, Entity, EventEmitter, Focusable, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Subscription, Task,
    Window, div, prelude::*, px, relative, rems,
};

use crate::components::button::{Button, ButtonVariant};
use crate::components::icons::{IconName, icon};
use crate::components::method_badge::MethodBadge;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::auth::AuthConfig;
use crate::models::http::{HttpMethod, RequestBodyKind};
use crate::services::code_editor;
use crate::services::curl;
use crate::services::variables::{self, EffectiveAuth};
use crate::state::collections::CollectionsState;
use crate::state::request::RequestState;
use crate::state::settings::SettingsState;
use crate::state::variables::VariablesState;
use crate::views::auth_editor::AuthEditorView;
use crate::views::body_editor::{BodyEditorEvent, BodyEditorView};
use crate::views::key_value_editor::{KeyValueEditorView, KeyValueKind};
use crate::views::response_panel::ResponsePanelView;
use crate::views::script_editor::ScriptEditorView;
use crate::views::text_input::{TextInputEvent, TextInputView};
use crate::views::var_autocomplete::render_var_autocomplete_popup;

pub use crate::models::settings::RequestLayoutMode;

#[derive(Debug, Clone, PartialEq)]
pub enum RequestEditorEvent {
    OpenCollectionOverview(String),
    OpenJsonContextMenu {
        position: Point<Pixels>,
        copy: code_editor::JsonCopyContext,
    },
}

impl EventEmitter<RequestEditorEvent> for RequestEditorView {}

fn default_tab_for_request(method: HttpMethod, active_param_count: usize) -> RequestTab {
    if method == HttpMethod::Post && active_param_count == 0 {
        RequestTab::Body
    } else {
        RequestTab::Params
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestTab {
    Params,
    Headers,
    Body,
    Auth,
    Scripts,
}

pub struct RequestEditorView {
    collections_state: Entity<CollectionsState>,
    variables_state: Entity<VariablesState>,
    settings_state: Entity<SettingsState>,
    request_state: Entity<RequestState>,
    response_panel: Entity<ResponsePanelView>,
    url_input: Entity<TextInputView>,
    params_editor: Entity<KeyValueEditorView>,
    headers_editor: Entity<KeyValueEditorView>,
    body_editor: Entity<BodyEditorView>,
    auth_editor: Entity<AuthEditorView>,
    script_editor: Entity<ScriptEditorView>,
    active_tab: RequestTab,
    last_load_generation: u64,
    method_dropdown_open: bool,
    copied_curl: bool,
    copied_curl_reset_task: Option<Task<()>>,
    saved_feedback: bool,
    saved_reset_task: Option<Task<()>>,
    editor_height: f32,
    layout_mode: RequestLayoutMode,
    split_ratio: f32,
    is_resizing_split: bool,
    split_origin_x: Pixels,
    split_origin_ratio: f32,
    _subscriptions: Vec<Subscription>,
}

impl RequestEditorView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        variables_state: Entity<VariablesState>,
        settings_state: Entity<SettingsState>,
        request_state: Entity<RequestState>,
        response_panel: Entity<ResponsePanelView>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (initial_url, initial_method, initial_param_count, initial_load_gen) = {
            let state = request_state.read(cx);
            (
                state.url().to_string(),
                state.method(),
                state.active_query_param_count(),
                state.load_generation(),
            )
        };
        let url_input = cx.new(|cx| {
            let mut input = TextInputView::new_borderless("Enter URL or paste cURL (Ctrl+O)", cx);
            input.enable_monospace(cx);
            input.enable_variable_highlighting(cx);
            if !initial_url.is_empty() {
                input.set_text(initial_url, cx);
            }
            input
        });

        let params_state = request_state.clone();
        let params_editor = cx
            .new(|cx| KeyValueEditorView::new(params_state, KeyValueKind::QueryParams, None, cx));
        let headers_state = request_state.clone();
        let headers_cols = collections_state.clone();
        let headers_vars = variables_state.clone();
        let headers_editor = cx.new(|cx| {
            KeyValueEditorView::new(
                headers_state,
                KeyValueKind::Headers,
                Some((headers_cols, headers_vars)),
                cx,
            )
        });
        let body_state = request_state.clone();
        let body_editor = cx.new(|cx| BodyEditorView::new(body_state, cx));
        let body_sub = cx.subscribe(&body_editor, |_, _, event, cx| match event {
            BodyEditorEvent::OpenJsonContextMenu { position, copy } => {
                cx.emit(RequestEditorEvent::OpenJsonContextMenu {
                    position: *position,
                    copy: copy.clone(),
                });
            }
        });
        let initial_layout_mode = settings_state.read(cx).layout_mode();
        body_editor.update(cx, |b, cx| {
            b.set_side_by_side(initial_layout_mode == RequestLayoutMode::SideBySide, cx)
        });
        let auth_cols = collections_state.clone();
        let auth_vars = variables_state.clone();
        let auth_req = request_state.clone();
        let auth_editor = cx.new(|cx| AuthEditorView::new(auth_cols, auth_vars, auth_req, cx));
        let script_req = request_state.clone();
        let script_editor = cx.new(|cx| ScriptEditorView::new(script_req, cx));

        let state_observer = cx.observe(&request_state, |this, state, cx| {
            let (state_url, method, param_count, load_gen, is_dirty) = {
                let s = state.read(cx);
                (
                    s.url().to_string(),
                    s.method(),
                    s.active_query_param_count(),
                    s.load_generation(),
                    s.is_dirty(),
                )
            };
            if load_gen != this.last_load_generation {
                this.last_load_generation = load_gen;
                this.active_tab = default_tab_for_request(method, param_count);
                this.saved_feedback = false;
                this.saved_reset_task = None;
                this.copied_curl = false;
                this.copied_curl_reset_task = None;
            } else if is_dirty {
                this.saved_feedback = false;
                this.saved_reset_task = None;
            }
            if this.url_input.read(cx).text() != state_url {
                this.url_input.update(cx, |input, cx| {
                    input.set_text(state_url, cx);
                });
            }
            this.sync_url_variables(cx);
            cx.notify();
        });

        let vars_observer = cx.observe(&variables_state, |this, _, cx| {
            this.sync_url_variables(cx);
            cx.notify();
        });
        let settings_observer = cx.observe(&settings_state, |this, settings, cx| {
            let mode = settings.read(cx).layout_mode();
            this.layout_mode = mode;
            this.body_editor
                .update(cx, |b, cx| b.set_side_by_side(mode == RequestLayoutMode::SideBySide, cx));
            cx.notify();
        });
        let cols_observer = cx.observe(&collections_state, |this, _, cx| {
            this.sync_url_variables(cx);
            cx.notify();
        });
        let url_observer = cx.observe(&url_input, |_, _, cx| cx.notify());

        let state_for_input = request_state.clone();
        let cols_for_input = collections_state.clone();
        let vars_for_input = variables_state.clone();
        let input_sub = cx.subscribe(&url_input, move |_, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                state_for_input.update(cx, |state, cx| {
                    state.set_url(value, cx);
                });
            }
            TextInputEvent::Submitted(value) => {
                let value = value.clone();
                let (col_id, req_id) = {
                    let s = state_for_input.read(cx);
                    (
                        s.active_collection_id().map(ToOwned::to_owned),
                        s.active_request_id().map(ToOwned::to_owned),
                    )
                };
                let globals = vars_for_input.read(cx).globals().to_vec();
                let (col_vars, ancestors, ancestor_scripts) = if let Some(cid) = &col_id {
                    let c = cols_for_input.read(cx);
                    let anc = req_id
                        .as_deref()
                        .map(|rid| c.ancestor_auths_for_request(cid, rid))
                        .unwrap_or_default();
                    let scripts = req_id
                        .as_deref()
                        .map(|rid| c.ancestor_scripts_for_request(cid, rid))
                        .unwrap_or_default();
                    (c.collection_variables(cid), anc, scripts)
                } else {
                    (Vec::new(), Vec::new(), Vec::new())
                };
                state_for_input.update(cx, |state, cx| {
                    state.set_url(value, cx);
                    state.send_with_scripts(
                        &globals,
                        &col_vars,
                        &ancestors,
                        &ancestor_scripts,
                        cx,
                    );
                });
            }
            _ => {}
        });

        let view = Self {
            collections_state,
            variables_state,
            settings_state,
            request_state,
            response_panel,
            url_input,
            params_editor,
            headers_editor,
            body_editor,
            auth_editor,
            script_editor,
            active_tab: default_tab_for_request(initial_method, initial_param_count),
            last_load_generation: initial_load_gen,
            method_dropdown_open: false,
            copied_curl: false,
            copied_curl_reset_task: None,
            saved_feedback: false,
            saved_reset_task: None,
            editor_height: 260.0,
            layout_mode: initial_layout_mode,
            split_ratio: 0.5,
            is_resizing_split: false,
            split_origin_x: px(0.0),
            split_origin_ratio: 0.5,
            _subscriptions: vec![
                state_observer,
                vars_observer,
                settings_observer,
                cols_observer,
                url_observer,
                input_sub,
                body_sub,
            ],
        };
        view.sync_url_variables(cx);
        view
    }

    fn sync_url_variables(&self, cx: &mut Context<Self>) {
        let globals = self.variables_state.read(cx).globals().to_vec();
        let col_id = self
            .request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned);
        let col_vars = col_id
            .as_deref()
            .map(|cid| self.collections_state.read(cx).collection_variables(cid))
            .unwrap_or_default();
        let suggestions = variables::collect_variable_suggestions(&globals, &col_vars, "");
        self.url_input.update(cx, |input, cx| {
            input.set_variable_suggestions(suggestions, cx);
        });
    }

    pub fn set_editor_height(&mut self, height: f32, cx: &mut Context<Self>) {
        let clamped = height.clamp(120.0, 620.0);
        if (self.editor_height - clamped).abs() > f32::EPSILON {
            self.editor_height = clamped;
            cx.notify();
        }
    }

    fn set_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_tab = match index {
            0 => RequestTab::Params,
            1 => RequestTab::Headers,
            2 => RequestTab::Body,
            3 => RequestTab::Auth,
            _ => RequestTab::Scripts,
        };
        cx.notify();
    }

    fn toggle_dropdown(&mut self, cx: &mut Context<Self>) {
        self.method_dropdown_open = !self.method_dropdown_open;
        cx.notify();
    }

    fn select_method(&mut self, method: HttpMethod, cx: &mut Context<Self>) {
        self.method_dropdown_open = false;
        self.request_state.update(cx, |state, cx| {
            state.set_method(method, cx);
        });
        cx.notify();
    }

    pub fn layout_mode(&self) -> RequestLayoutMode {
        self.layout_mode
    }

    pub fn toggle_layout_mode(&mut self, cx: &mut Context<Self>) {
        self.settings_state
            .update(cx, |s, cx| s.toggle_layout_mode(cx));
        self.layout_mode = self.settings_state.read(cx).layout_mode();
        let is_side_by_side = self.layout_mode == RequestLayoutMode::SideBySide;
        self.body_editor
            .update(cx, |b, cx| b.set_side_by_side(is_side_by_side, cx));
        cx.notify();
    }

    fn on_split_resize_start(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_resizing_split = true;
        self.split_origin_x = event.position.x;
        self.split_origin_ratio = self.split_ratio;
        cx.notify();
    }

    fn on_split_resize_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_resizing_split {
            return;
        }
        let est_width = (f32::from(window.viewport_size().width) - 280.0).max(400.0);
        let delta_ratio = f32::from(event.position.x - self.split_origin_x) / est_width;
        let next = (self.split_origin_ratio + delta_ratio).clamp(0.25, 0.75);
        if (next - self.split_ratio).abs() > 0.001 {
            self.split_ratio = next;
            cx.notify();
        }
    }

    fn on_split_resize_end(
        &mut self,
        _: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_resizing_split {
            self.is_resizing_split = false;
            cx.notify();
        }
    }

    fn copy_as_curl(&mut self, cx: &mut Context<Self>) {
        let (def, col_id, req_id) = {
            let s = self.request_state.read(cx);
            (
                s.to_definition(),
                s.active_collection_id().map(ToOwned::to_owned),
                s.active_request_id().map(ToOwned::to_owned),
            )
        };
        let globals = self.variables_state.read(cx).globals().to_vec();
        let (col_vars, ancestors) = if let Some(cid) = &col_id {
            let cols = self.collections_state.read(cx);
            let anc = req_id
                .as_deref()
                .map(|rid| cols.ancestor_auths_for_request(cid, rid))
                .unwrap_or_default();
            (cols.collection_variables(cid), anc)
        } else {
            (Vec::new(), Vec::new())
        };
        let raw = variables::build_raw_request(&def);
        let resolved =
            variables::finalize_request_for_send(&raw, &def.auth, &globals, &col_vars, &ancestors);
        let cmd = curl::generate_curl(&resolved);
        cx.write_to_clipboard(ClipboardItem::new_string(cmd));
        self.copied_curl = true;
        self.copied_curl_reset_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |view, cx| {
                view.copied_curl = false;
                view.copied_curl_reset_task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn send_or_cancel(&mut self, cx: &mut Context<Self>) {
        let (is_loading, col_id, req_id) = {
            let s = self.request_state.read(cx);
            (
                s.is_loading(),
                s.active_collection_id().map(ToOwned::to_owned),
                s.active_request_id().map(ToOwned::to_owned),
            )
        };
        if is_loading {
            self.request_state.update(cx, |state, cx| state.cancel(cx));
            return;
        }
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

    #[cfg(test)]
    pub fn set_active_tab_for_test(&mut self, index: usize, cx: &mut Context<Self>) {
        self.set_tab(index, cx);
    }

    #[cfg(test)]
    pub fn url_input(&self) -> &Entity<TextInputView> {
        &self.url_input
    }

    #[cfg(test)]
    pub fn body_editor(&self) -> &Entity<BodyEditorView> {
        &self.body_editor
    }

    #[cfg(test)]
    pub fn headers_editor(&self) -> &Entity<KeyValueEditorView> {
        &self.headers_editor
    }

    fn breadcrumb_segments(&self, cx: &App) -> (bool, Vec<String>) {
        let state = self.request_state.read(cx);
        let col_id = state.active_collection_id();
        let req_id = state.active_request_id();
        let req_name = state.request_name().to_string();
        let cols = self.collections_state.read(cx);
        match (col_id, req_id) {
            (Some(cid), Some(rid)) => {
                let path = cols.request_breadcrumb(cid, rid);
                if path.is_empty() {
                    (false, vec![req_name])
                } else {
                    (true, path)
                }
            }
            (Some(cid), None) => {
                if let Some(col) = cols.collection(cid) {
                    (true, vec![col.name.clone(), req_name])
                } else {
                    (false, vec!["Unsaved".to_string(), req_name])
                }
            }
            (None, Some(_)) => (false, vec![req_name]),
            (None, None) => (false, vec!["Unsaved".to_string(), req_name]),
        }
    }

    #[cfg(test)]
    pub fn breadcrumb_segments_for_test(&self, cx: &App) -> Vec<String> {
        self.breadcrumb_segments(cx).1
    }

    #[cfg(test)]
    pub fn is_body_tab_active(&self) -> bool {
        self.active_tab == RequestTab::Body
    }

    #[cfg(test)]
    pub fn is_params_tab_active(&self) -> bool {
        self.active_tab == RequestTab::Params
    }

    pub fn mark_saved_feedback(&mut self, cx: &mut Context<Self>) {
        self.saved_feedback = true;
        self.saved_reset_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |view, cx| {
                view.saved_feedback = false;
                view.saved_reset_task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub fn focus_url_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.url_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }
}

impl Render for RequestEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (method, is_loading, is_dirty, param_count, header_count, body_kind) = {
            let state = self.request_state.read(cx);
            (
                state.method(),
                state.is_loading(),
                state.is_dirty(),
                state.active_query_param_count(),
                state.active_header_count(),
                state.body_kind(),
            )
        };

        let col_id = self
            .request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned);
        let (has_collection_root, segments) = self.breadcrumb_segments(cx);

        let mut breadcrumb = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(2.0))
            .px(px(4.0))
            .py(px(3.0))
            .rounded(px(8.0))
            .bg(theme::bg_input())
            .border_1()
            .border_color(theme::border_default())
            .min_w_0();

        let seg_count = segments.len();
        for (idx, segment) in segments.into_iter().enumerate() {
            if idx > 0 {
                breadcrumb =
                    breadcrumb.child(icon(IconName::ChevronRight, 11.0, theme::gutter_text()));
            }
            let is_last = idx + 1 == seg_count;
            if is_last {
                breadcrumb = breadcrumb.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(theme::bg_elevated())
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child(segment)
                        .when(is_dirty, |row| {
                            row.child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded(px(3.0))
                                    .bg(theme::accent_primary()),
                            )
                        }),
                );
            } else {
                let mut crumb = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .text_xs()
                    .text_color(theme::text_muted());
                if idx == 0 && has_collection_root {
                    let target_col = col_id.clone().unwrap_or_default();
                    breadcrumb = breadcrumb.child(
                        crumb
                            .id("breadcrumb-collection")
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(theme::bg_elevated())
                                    .text_color(theme::text_primary())
                            })
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(RequestEditorEvent::OpenCollectionOverview(
                                    target_col.clone(),
                                ));
                            }))
                            .child(icon(IconName::BookOpen, 11.0, theme::text_muted()))
                            .child(segment),
                    );
                } else {
                    if idx > 0 {
                        crumb = crumb.child(icon(IconName::Folder, 11.0, theme::text_muted()));
                    }
                    breadcrumb = breadcrumb.child(crumb.child(segment));
                }
            }
        }

        let title_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .pb(px(4.0))
            .border_b_1()
            .border_color(theme::border_default())
            .child(div().flex_1().min_w_0().flex().items_center().child(breadcrumb))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("toggle-request-layout-btn")
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .w(px(28.0))
                            .h(px(26.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .hover(|style| style.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_layout_mode(cx);
                            }))
                            .child(icon(
                                match self.layout_mode {
                                    RequestLayoutMode::SideBySide => IconName::Rows,
                                    RequestLayoutMode::Stacked => IconName::Columns,
                                },
                                13.0,
                                theme::text_muted(),
                            )),
                    )
                    .child(
                        div()
                            .id("copy-curl-btn")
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
                            .border_color(if self.copied_curl {
                                theme::accent_primary()
                            } else {
                                theme::border_default()
                            })
                            .text_xs()
                            .text_color(theme::text_primary())
                            .hover(|style| style.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_as_curl(cx);
                            }))
                            .child(icon(
                                if self.copied_curl {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                },
                                12.0,
                                if self.copied_curl {
                                    theme::accent_primary()
                                } else {
                                    theme::text_muted()
                                },
                            ))
                            .child(if self.copied_curl {
                                "Copied"
                            } else {
                                "Copy cURL"
                            }),
                    )
                    .child(
                        div()
                            .id("save-request-btn")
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
                            .border_color(if self.saved_feedback || is_dirty {
                                theme::accent_primary()
                            } else {
                                theme::border_default()
                            })
                            .text_xs()
                            .text_color(theme::text_primary())
                            .hover(|style| style.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let req_state = this.request_state.clone();
                                this.collections_state.update(cx, |cols, cx| {
                                    cols.save_current_request(&req_state, cx);
                                });
                                this.mark_saved_feedback(cx);
                            }))
                            .child(icon(
                                if self.saved_feedback {
                                    IconName::Check
                                } else {
                                    IconName::Save
                                },
                                12.0,
                                if self.saved_feedback {
                                    theme::accent_primary()
                                } else {
                                    theme::text_muted()
                                },
                            ))
                            .child(if self.saved_feedback { "Saved" } else { "Save" })
                            .child(
                                div()
                                    .text_color(theme::text_muted())
                                    .child("Ctrl+S"),
                            ),
                    ),
            );

        let mut container = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(14.0))
            .bg(theme::bg_surface())
            .child(title_row);
        if self.layout_mode == RequestLayoutMode::SideBySide {
            container = container
                .flex_1()
                .min_h_0()
                .h_full()
                .on_mouse_move(cx.listener(Self::on_split_resize_move))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::on_split_resize_end))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_split_resize_end));
        }

        let unified_url_group = div()
            .flex()
            .flex_row()
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h(rems(2.25))
            .rounded(px(8.0))
            .bg(theme::bg_input())
            .border_1()
            .border_color(if self.method_dropdown_open {
                theme::border_focused()
            } else {
                theme::border_default()
            })
            .overflow_hidden()
            .child(
                div()
                    .id("method-selector")
                    .flex()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .min_w(px(100.0))
                    .rounded_l(px(7.0))
                    .bg(theme::bg_elevated())
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::border_default()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_dropdown(cx);
                    }))
                    .child(MethodBadge::new(method))
                    .child(icon(
                        if self.method_dropdown_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        },
                        13.0,
                        theme::text_muted(),
                    )),
            )
            .child(div().w(px(1.0)).flex_shrink_0().bg(theme::border_default()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .px(px(8.0))
                    .child(self.url_input.clone()),
            );

        let bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(unified_url_group)
            .child(
                Button::new("send-cancel-button", if is_loading { "Cancel" } else { "Send" })
                    .variant(if is_loading {
                        ButtonVariant::Danger
                    } else {
                        ButtonVariant::Primary
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send_or_cancel(cx);
                    })),
            );

        let mut bar_wrapper = div().relative().child(bar);
        if let Some(popup) = render_var_autocomplete_popup(
            "url",
            40.0,
            100.0,
            self.url_input.clone(),
            window,
            cx,
        ) {
            bar_wrapper = bar_wrapper.child(popup);
        }

        container = container.child(bar_wrapper);

        if self.method_dropdown_open {
            let mut options = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(theme::border_default());

            for option in HttpMethod::all().iter().copied() {
                let is_selected = option == method;
                options = options.child(
                    div()
                        .id(("method-option", option as usize))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if is_selected {
                            theme::bg_input()
                        } else {
                            theme::bg_elevated()
                        })
                        .border_1()
                        .border_color(if is_selected {
                            theme::border_focused()
                        } else {
                            theme::border_default()
                        })
                        .hover(|style| style.bg(theme::bg_input()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_method(option, cx);
                        }))
                        .child(MethodBadge::new(option)),
                );
            }

            container = container.child(options);
        }

        let params_label = if param_count > 0 {
            format!("Params ({param_count})").into()
        } else {
            "Params".into()
        };
        let headers_label = if header_count > 0 {
            format!("Headers ({header_count})").into()
        } else {
            "Headers".into()
        };
        let body_label = if body_kind != RequestBodyKind::None {
            format!("Body ({})", body_kind.as_str()).into()
        } else {
            "Body".into()
        };
        let has_bearer = {
            let req = self.request_state.read(cx);
            match req.auth() {
                AuthConfig::Bearer { .. } => true,
                AuthConfig::None => false,
                AuthConfig::Inherit => {
                    if let (Some(cid), Some(rid)) =
                        (req.active_collection_id(), req.active_request_id())
                    {
                        let anc = self
                            .collections_state
                            .read(cx)
                            .ancestor_auths_for_request(cid, rid);
                        matches!(
                            variables::resolve_effective_auth(&anc, &AuthConfig::Inherit).auth,
                            EffectiveAuth::Bearer(_)
                        )
                    } else {
                        false
                    }
                }
            }
        };
        let auth_label = if has_bearer {
            "Auth •".into()
        } else {
            "Auth".into()
        };
        let scripts_label = if self.request_state.read(cx).scripts().is_empty() {
            "Scripts".into()
        } else {
            "Scripts •".into()
        };
        let active_index = match self.active_tab {
            RequestTab::Params => 0,
            RequestTab::Headers => 1,
            RequestTab::Body => 2,
            RequestTab::Auth => 3,
            RequestTab::Scripts => 4,
        };
        let view = cx.entity().clone();
        let tab_bar = TabBar::new(
            vec![
                params_label,
                headers_label,
                body_label,
                auth_label,
                scripts_label,
            ],
            active_index,
        )
        .on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| {
                this.set_tab(idx, cx);
            });
        });

        let active_editor = match self.active_tab {
            RequestTab::Params => self.params_editor.clone().into_any_element(),
            RequestTab::Headers => self.headers_editor.clone().into_any_element(),
            RequestTab::Body => self.body_editor.clone().into_any_element(),
            RequestTab::Auth => self.auth_editor.clone().into_any_element(),
            RequestTab::Scripts => self.script_editor.clone().into_any_element(),
        };

        match self.layout_mode {
            RequestLayoutMode::SideBySide => {
                let left_box = div()
                    .flex()
                    .flex_col()
                    .w(relative(self.split_ratio))
                    .min_w(px(260.0))
                    .h_full()
                    .min_h_0()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme::border_default())
                    .overflow_hidden()
                    .child(tab_bar)
                    .child(div().flex_1().min_h_0().child(active_editor));

                let split_handle = div()
                    .id("req-resp-split-handle")
                    .w(px(8.0))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_split_resize_start))
                    .child(
                        div()
                            .w(px(3.0))
                            .h(px(36.0))
                            .rounded(px(2.0))
                            .bg(if self.is_resizing_split {
                                theme::accent_primary()
                            } else {
                                theme::border_default()
                            }),
                    );

                let right_box = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(260.0))
                    .h_full()
                    .min_h_0()
                    .rounded(px(8.0))
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border_default())
                    .overflow_hidden()
                    .child(self.response_panel.clone());

                container.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(left_box)
                        .child(split_handle)
                        .child(right_box),
                )
            }
            RequestLayoutMode::Stacked => container.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme::border_default())
                    .overflow_hidden()
                    .child(tab_bar)
                    .child(div().h(px(self.editor_height)).child(active_editor)),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::views::var_autocomplete::format_autocomplete_value_preview;

    #[test]
    fn formats_autocomplete_value_preview_to_single_line_max_15_chars() {
        assert_eq!(format_autocomplete_value_preview("short"), "short");
        assert_eq!(
            format_autocomplete_value_preview("123456789012345"),
            "123456789012345"
        );
        let truncated = format_autocomplete_value_preview("1234567890123456");
        assert_eq!(truncated, "12345678901234…");
        assert_eq!(truncated.chars().count(), 15);
        assert_eq!(
            format_autocomplete_value_preview("line1\nline2\r\nline3"),
            "line1 line2  l…"
        );
    }
}
