use std::collections::{HashMap, HashSet};

use gpui::{Context, Entity, Render, SharedString, Subscription, Window, div, prelude::*, px};

use crate::components::key_value_row::KeyValueRow;
use crate::components::theme;
use crate::models::http::KeyValueItem;
use crate::state::request::RequestState;
use crate::views::text_input::{TextInputEvent, TextInputView};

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
    kind: KeyValueKind,
    rows: HashMap<String, RowInputs>,
    _observer: Subscription,
}

impl KeyValueEditorView {
    pub fn new(
        request_state: Entity<RequestState>,
        kind: KeyValueKind,
        cx: &mut Context<Self>,
    ) -> Self {
        let observer = cx.observe(&request_state, |this, _, cx| {
            this.sync_rows(cx);
            cx.notify();
        });

        let mut view = Self {
            request_state,
            kind,
            rows: HashMap::new(),
            _observer: observer,
        };
        view.sync_rows(cx);
        view
    }

    fn items<'a>(&self, state: &'a RequestState) -> &'a [KeyValueItem] {
        match self.kind {
            KeyValueKind::QueryParams => state.query_params(),
            KeyValueKind::Headers => state.headers(),
            KeyValueKind::FormUrlEncoded => state.url_encoded_items(),
        }
    }

    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        let items = {
            let state = self.request_state.read(cx);
            self.items(state).to_vec()
        };
        let active_ids: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
        self.rows.retain(|id, _| active_ids.contains(id));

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
                let row = self.create_row_inputs(&item, cx);
                self.rows.insert(item.id, row);
            }
        }
    }

    fn create_row_inputs(&self, item: &KeyValueItem, cx: &mut Context<Self>) -> RowInputs {
        let key_placeholder = self.kind.key_placeholder();
        let value_placeholder = self.kind.value_placeholder();
        let initial_key = item.key.clone();
        let initial_value = item.value.clone();

        let key_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact(key_placeholder, cx);
            input.enable_monospace(cx);
            if !initial_key.is_empty() {
                input.set_text(initial_key, cx);
            }
            input
        });

        let value_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact(value_placeholder, cx);
            input.enable_monospace(cx);
            if !initial_value.is_empty() {
                input.set_text(initial_value, cx);
            }
            input
        });

        let kind = self.kind;
        let state_for_key = self.request_state.clone();
        let id_for_key = item.id.clone();
        let key_sub = cx.subscribe(&key_input, move |_, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                let id = id_for_key.clone();
                state_for_key.update(cx, |state, cx| match kind {
                    KeyValueKind::QueryParams => state.update_query_param_key(&id, value, cx),
                    KeyValueKind::Headers => state.update_header_key(&id, value, cx),
                    KeyValueKind::FormUrlEncoded => state.update_url_encoded_key(&id, value, cx),
                });
            }
            TextInputEvent::Submitted(_) => {
                state_for_key.update(cx, |state, cx| {
                    state.send(cx);
                });
            }
            _ => {}
        });

        let state_for_val = self.request_state.clone();
        let id_for_val = item.id.clone();
        let val_sub = cx.subscribe(&value_input, move |_, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                let id = id_for_val.clone();
                state_for_val.update(cx, |state, cx| match kind {
                    KeyValueKind::QueryParams => state.update_query_param_value(&id, value, cx),
                    KeyValueKind::Headers => state.update_header_value(&id, value, cx),
                    KeyValueKind::FormUrlEncoded => state.update_url_encoded_value(&id, value, cx),
                });
            }
            TextInputEvent::Submitted(_) => {
                state_for_val.update(cx, |state, cx| {
                    state.send(cx);
                });
            }
            _ => {}
        });

        RowInputs {
            key_input,
            value_input,
            _subscriptions: vec![key_sub, val_sub],
        }
    }

    fn add_row(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        self.request_state.update(cx, |state, cx| match kind {
            KeyValueKind::QueryParams => {
                state.add_query_param(cx);
            }
            KeyValueKind::Headers => {
                state.add_header(cx);
            }
            KeyValueKind::FormUrlEncoded => {
                state.add_url_encoded_item(cx);
            }
        });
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = {
            let state = self.request_state.read(cx);
            self.items(state).to_vec()
        };
        let prefix = self.kind.id_prefix();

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
                let view_for_toggle = cx.entity().clone();
                let view_for_remove = cx.entity().clone();

                list = list.child(
                    KeyValueRow::new(
                        row_id,
                        item.enabled,
                        row_inputs.key_input.clone().into_any_element(),
                        row_inputs.value_input.clone().into_any_element(),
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
                    }),
                );
            }

            list.into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_app())
            .child(header)
            .child(body)
    }
}
