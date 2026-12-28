use std::collections::{HashMap, HashSet};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyBinding, MouseButton, Render, SharedString,
    Subscription, Window, actions, div, prelude::*, px,
};

use crate::components::key_value_row::KeyValueRow;
use crate::components::theme;
use crate::models::http::KeyValueItem;
use crate::services::variables;
use crate::state::collections::CollectionsState;
use crate::state::request::RequestState;
use crate::state::variables::VariablesState;
use crate::views::text_input::{TextInputEvent, TextInputView};
use crate::views::var_autocomplete::render_var_autocomplete_popup;

actions!(
    headers_editor,
    [DeleteFocusedHeaderRow, BlurHeaderInput]
);

pub fn register_headers_key_bindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("delete", DeleteFocusedHeaderRow, Some("HeadersEditor")),
        KeyBinding::new("escape", BlurHeaderInput, Some("HeadersEditor")),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyValueKind {
    QueryParams,
    Headers,
    FormUrlEncoded,
}

impl KeyValueKind {
    fn key_placeholder(self) -> &'static str {
        match self {
            Self::QueryParams => "Parameter",
            Self::Headers => "Header",
            Self::FormUrlEncoded => "Key",
        }
    }

    fn value_placeholder(self) -> &'static str {
        "Value"
    }

    fn empty_message(self) -> &'static str {
        match self {
            Self::QueryParams => "No query parameters yet",
            Self::Headers => "No headers yet",
            Self::FormUrlEncoded => "No form fields yet",
        }
    }

    fn id_prefix(self) -> &'static str {
        match self {
            Self::QueryParams => "param",
            Self::Headers => "header",
            Self::FormUrlEncoded => "urlencoded",
        }
    }
}

struct RowInputs {
    key_input: Entity<TextInputView>,
    value_input: Entity<TextInputView>,
    _subscriptions: Vec<Subscription>,
}

pub struct KeyValueEditorView {
    request_state: Entity<RequestState>,
    var_sources: Option<(Entity<CollectionsState>, Entity<VariablesState>)>,
    kind: KeyValueKind,
    focus_handle: FocusHandle,
    active_row_id: Option<String>,
    pending_focus: Option<FocusHandle>,
    rows: HashMap<String, RowInputs>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for KeyValueEditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl KeyValueEditorView {
    pub fn new(
        request_state: Entity<RequestState>,
        kind: KeyValueKind,
        var_sources: Option<(Entity<CollectionsState>, Entity<VariablesState>)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(&request_state, |this, _, cx| {
            this.sync_rows(cx);
            this.sync_header_variables(cx);
            cx.notify();
        }));
        if let Some((cols, vars)) = &var_sources {
            subscriptions.push(cx.observe(cols, |this, _, cx| {
                this.sync_header_variables(cx);
                cx.notify();
            }));
            subscriptions.push(cx.observe(vars, |this, _, cx| {
                this.sync_header_variables(cx);
                cx.notify();
            }));
        }

        let mut view = Self {
            request_state,
            var_sources,
            kind,
            focus_handle: cx.focus_handle(),
            active_row_id: None,
            pending_focus: None,
            rows: HashMap::new(),
            _subscriptions: subscriptions,
        };
        view.sync_rows(cx);
        view.sync_header_variables(cx);
        view
    }

    fn items<'a>(&self, state: &'a RequestState) -> &'a [KeyValueItem] {
        match self.kind {
            KeyValueKind::QueryParams => state.query_params(),
            KeyValueKind::Headers => state.headers(),
            KeyValueKind::FormUrlEncoded => state.url_encoded_items(),
        }
    }

    fn current_variable_suggestions(
        &self,
        cx: &App,
    ) -> Vec<crate::services::variables::VariableSuggestion> {
        let Some((cols, vars)) = &self.var_sources else {
            return Vec::new();
        };
        let globals = vars.read(cx).globals().to_vec();
        let col_id = self
            .request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned);
        let col_vars = col_id
            .as_deref()
            .map(|cid| cols.read(cx).collection_variables(cid))
            .unwrap_or_default();
        variables::collect_variable_suggestions(&globals, &col_vars, "")
    }

    fn sync_header_variables(&self, cx: &mut Context<Self>) {
        if self.kind != KeyValueKind::Headers || self.var_sources.is_none() {
            return;
        }
        let suggestions = self.current_variable_suggestions(cx);
        for row in self.rows.values() {
            let s = suggestions.clone();
            row.value_input.update(cx, |input, cx| {
                input.set_variable_suggestions(s, cx);
            });
        }
    }

    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        let items = {
            let state = self.request_state.read(cx);
            self.items(state).to_vec()
        };
        let active_ids: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
        self.rows.retain(|id, _| active_ids.contains(id));
        if self
            .active_row_id
            .as_deref()
            .is_some_and(|id| !active_ids.contains(id))
        {
            self.active_row_id = None;
        }

        let suggestions = if self.kind == KeyValueKind::Headers && self.var_sources.is_some() {
            self.current_variable_suggestions(cx)
        } else {
            Vec::new()
        };

        for item in items {
            if let Some(row) = self.rows.get(&item.id) {
                let current_key = row.key_input.read(cx).text().to_string();
                if current_key != item.key {
                    row.key_input.update(cx, |input, cx| {
                        input.set_text(item.key.clone(), cx);
                    });
                }
                let current_value = row.value_input.read(cx).text().to_string();
                if current_value != item.value {
                    row.value_input.update(cx, |input, cx| {
                        input.set_text(item.value.clone(), cx);
                    });
                }
            } else {
                let row = self.create_row_inputs(&item, &suggestions, cx);
                self.rows.insert(item.id, row);
            }
        }
    }

    fn focus_adjacent_field(
        &mut self,
        row_id: &str,
        is_value: bool,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let ordered_ids: Vec<String> = self
            .items(self.request_state.read(cx))
            .iter()
            .map(|item| item.id.clone())
            .collect();
        let Some(pos) = ordered_ids.iter().position(|id| id == row_id) else {
            return;
        };
        let target = match (is_value, forward) {
            (false, true) => self.rows.get(row_id).map(|r| (row_id.to_string(), r.value_input.read(cx).focus_handle(cx))),
            (true, false) => self.rows.get(row_id).map(|r| (row_id.to_string(), r.key_input.read(cx).focus_handle(cx))),
            (true, true) => ordered_ids
                .get(pos + 1)
                .and_then(|next_id| self.rows.get(next_id).map(|r| (next_id.clone(), r.key_input.read(cx).focus_handle(cx)))),
            (false, false) => pos
                .checked_sub(1)
                .and_then(|prev_idx| ordered_ids.get(prev_idx))
                .and_then(|prev_id| self.rows.get(prev_id).map(|r| (prev_id.clone(), r.value_input.read(cx).focus_handle(cx)))),
        };
        if let Some((next_row_id, handle)) = target {
            self.active_row_id = Some(next_row_id);
            self.pending_focus = Some(handle);
            cx.notify();
        }
    }

    fn create_row_inputs(
        &self,
        item: &KeyValueItem,
        suggestions: &[crate::services::variables::VariableSuggestion],
        cx: &mut Context<Self>,
    ) -> RowInputs {
        let key_placeholder = self.kind.key_placeholder();
        let value_placeholder = self.kind.value_placeholder();
        let initial_key = item.key.clone();
        let initial_value = item.value.clone();
        let is_headers = self.kind == KeyValueKind::Headers;
        let has_var_sources = is_headers && self.var_sources.is_some();
        let suggestions_owned = suggestions.to_vec();

        let key_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact(key_placeholder, cx);
            input.enable_monospace(cx);
            if is_headers {
                input.enable_tab_navigation(cx);
            }
            if !initial_key.is_empty() {
                input.set_text(initial_key, cx);
            }
            input
        });

        let value_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact(value_placeholder, cx);
            input.enable_monospace(cx);
            if is_headers {
                input.enable_tab_navigation(cx);
            }
            if has_var_sources {
                input.enable_variable_highlighting(cx);
                input.set_variable_suggestions(suggestions_owned, cx);
            }
            if !initial_value.is_empty() {
                input.set_text(initial_value, cx);
            }
            input
        });

        let kind = self.kind;
        let id_for_key = item.id.clone();
        let key_sub = cx.subscribe(&key_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                let id = id_for_key.clone();
                this.active_row_id = Some(id.clone());
                this.request_state.update(cx, |state, cx| match kind {
                    KeyValueKind::QueryParams => state.update_query_param_key(&id, value, cx),
                    KeyValueKind::Headers => state.update_header_key(&id, value, cx),
                    KeyValueKind::FormUrlEncoded => state.update_url_encoded_key(&id, value, cx),
                });
            }
            TextInputEvent::Submitted(_) => {
                this.request_state.update(cx, |state, cx| {
                    state.send(cx);
                });
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_field(&id_for_key, false, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_field(&id_for_key, false, false, cx);
            }
            _ => {}
        });

        let id_for_val = item.id.clone();
        let val_sub = cx.subscribe(&value_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                let id = id_for_val.clone();
                this.active_row_id = Some(id.clone());
                this.request_state.update(cx, |state, cx| match kind {
                    KeyValueKind::QueryParams => state.update_query_param_value(&id, value, cx),
                    KeyValueKind::Headers => state.update_header_value(&id, value, cx),
                    KeyValueKind::FormUrlEncoded => state.update_url_encoded_value(&id, value, cx),
                });
            }
            TextInputEvent::Submitted(_) => {
                this.request_state.update(cx, |state, cx| {
                    state.send(cx);
                });
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_field(&id_for_val, true, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_field(&id_for_val, true, false, cx);
            }
            _ => {}
        });

        let mut subscriptions = vec![key_sub, val_sub];
        if is_headers {
            subscriptions.push(cx.observe(&value_input, |_, _, cx| cx.notify()));
        }

        RowInputs {
            key_input,
            value_input,
            _subscriptions: subscriptions,
        }
    }

    fn is_any_child_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.rows.values().any(|r| {
            r.key_input.read(cx).focus_handle(cx).is_focused(window)
                || r.value_input.read(cx).focus_handle(cx).is_focused(window)
        })
    }

    fn focused_row_id(&self, window: &Window, cx: &App) -> Option<String> {
        for (id, r) in &self.rows {
            if r.key_input.read(cx).focus_handle(cx).is_focused(window)
                || r.value_input.read(cx).focus_handle(cx).is_focused(window)
            {
                return Some(id.clone());
            }
        }
        self.active_row_id.clone()
    }

    fn on_delete_header_action(
        &mut self,
        _: &DeleteFocusedHeaderRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind != KeyValueKind::Headers || self.is_any_child_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        let Some(target_id) = self.active_row_id.clone() else {
            return;
        };
        let ordered: Vec<String> = self
            .items(self.request_state.read(cx))
            .iter()
            .map(|i| i.id.clone())
            .collect();
        let next_active = ordered.iter().position(|id| id == &target_id).and_then(|pos| {
            if pos + 1 < ordered.len() {
                Some(ordered[pos + 1].clone())
            } else {
                pos.checked_sub(1).map(|p| ordered[p].clone())
            }
        });
        self.remove_row(&target_id, cx);
        self.active_row_id = next_active;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn on_blur_header_input(
        &mut self,
        _: &BlurHeaderInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind == KeyValueKind::Headers && self.is_any_child_input_focused(window, cx) {
            self.active_row_id = self.focused_row_id(window, cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn add_row(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        let new_id = self.request_state.update(cx, |state, cx| match kind {
            KeyValueKind::QueryParams => state.add_query_param(cx),
            KeyValueKind::Headers => state.add_header(cx),
            KeyValueKind::FormUrlEncoded => state.add_url_encoded_item(cx),
        });
        if self.kind == KeyValueKind::Headers {
            self.active_row_id = Some(new_id.clone());
            self.sync_rows(cx);
            self.pending_focus = self
                .rows
                .get(&new_id)
                .map(|r| r.key_input.read(cx).focus_handle(cx));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn add_row_for_test(&mut self, cx: &mut Context<Self>) {
        self.add_row(cx);
    }

    #[cfg(test)]
    pub fn row_key_focus_handle(&self, id: &str, cx: &App) -> Option<FocusHandle> {
        self.rows
            .get(id)
            .map(|r| r.key_input.read(cx).focus_handle(cx))
    }

    fn toggle_row(&mut self, id: &str, cx: &mut Context<Self>) {
        let kind = self.kind;
        self.request_state.update(cx, |state, cx| match kind {
            KeyValueKind::QueryParams => state.toggle_query_param(id, cx),
            KeyValueKind::Headers => state.toggle_header(id, cx),
            KeyValueKind::FormUrlEncoded => state.toggle_url_encoded_item(id, cx),
        });
    }

    fn remove_row(&mut self, id: &str, cx: &mut Context<Self>) {
        let kind = self.kind;
        self.request_state.update(cx, |state, cx| match kind {
            KeyValueKind::QueryParams => state.remove_query_param(id, cx),
            KeyValueKind::Headers => state.remove_header(id, cx),
            KeyValueKind::FormUrlEncoded => state.remove_url_encoded_item(id, cx),
        });
    }
}

impl Render for KeyValueEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(handle) = self.pending_focus.take() {
            window.focus(&handle, cx);
        }
        let items = {
            let state = self.request_state.read(cx);
            self.items(state).to_vec()
        };
        let prefix = self.kind.id_prefix();
        let is_headers = self.kind == KeyValueKind::Headers;
        let container_focused = is_headers && self.focus_handle.is_focused(window);

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme::border_default())
            .text_xs()
            .text_color(theme::text_muted())
            .child(div().w(px(20.0)).flex_shrink_0())
            .child(div().flex_1().child("Key"))
            .child(div().flex_1().child("Value"))
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-add")))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_color(theme::text_primary())
                    .hover(|style| style.bg(theme::border_default()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.add_row(cx);
                    }))
                    .child("+ Add"),
            );

        let body = if items.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child(self.kind.empty_message())
                .into_any_element()
        } else {
            let mut list = div()
                .id(SharedString::from(format!("{prefix}-scroll")))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0));

            for item in items {
                let Some(row_inputs) = self.rows.get(&item.id) else {
                    continue;
                };
                let row_id = SharedString::from(format!("{prefix}-{}", item.id));
                let toggle_id = item.id.clone();
                let remove_id = item.id.clone();
                let select_id = item.id.clone();
                let is_active_row = is_headers
                    && container_focused
                    && self.active_row_id.as_deref() == Some(item.id.as_str());
                let view_for_toggle = cx.entity().clone();
                let view_for_remove = cx.entity().clone();

                let mut value_wrap = div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(row_inputs.value_input.clone());
                if is_headers
                    && let Some(popup) = render_var_autocomplete_popup(
                        format!("hdr-{}", item.id),
                        34.0,
                        0.0,
                        row_inputs.value_input.clone(),
                        window,
                        cx,
                    )
                {
                    value_wrap = value_wrap.child(popup);
                }

                let row = KeyValueRow::new(
                    row_id,
                    item.enabled,
                    row_inputs.key_input.clone().into_any_element(),
                    value_wrap.into_any_element(),
                )
                .on_toggle(move |_, _, cx| {
                    let id = toggle_id.clone();
                    view_for_toggle.update(cx, |this, cx| {
                        this.toggle_row(&id, cx);
                    });
                })
                .on_remove(move |_, _, cx| {
                    let id = remove_id.clone();
                    view_for_remove.update(cx, |this, cx| {
                        this.remove_row(&id, cx);
                    });
                });

                let mut row_wrap = div()
                    .rounded(px(6.0))
                    .px(px(2.0))
                    .py(px(1.0));
                if is_active_row {
                    row_wrap = row_wrap
                        .bg(theme::active_field_bg())
                        .border_1()
                        .border_color(theme::accent_primary());
                } else {
                    row_wrap = row_wrap
                        .border_1()
                        .border_color(gpui::rgba(0x00000000));
                }
                if is_headers {
                    row_wrap = row_wrap.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.active_row_id = Some(select_id.clone());
                            if !this.is_any_child_input_focused(window, cx) {
                                window.focus(&this.focus_handle, cx);
                            }
                            cx.notify();
                        }),
                    );
                }
                list = list.child(row_wrap.child(row));
            }

            list.into_any_element()
        };

        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_app())
            .child(header)
            .child(body);

        if is_headers {
            root.id("headers-editor-root")
                .key_context("HeadersEditor")
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(Self::on_delete_header_action))
                .on_action(cx.listener(Self::on_blur_header_input))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        if !this.is_any_child_input_focused(window, cx) {
                            window.focus(&this.focus_handle, cx);
                        }
                    }),
                )
                .into_any_element()
        } else {
            root.into_any_element()
        }
    }
}
