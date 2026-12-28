use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use gpui::{
    Context, Entity, EventEmitter, PathPromptOptions, Pixels, Point, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::theme;
use crate::models::http::{FormDataField, FormDataFieldType, RawContentType, RequestBodyKind};
use crate::services::code_editor;
use crate::state::request::RequestState;
use crate::views::key_value_editor::{KeyValueEditorView, KeyValueKind};
use crate::views::text_input::{CodeMode, TextInputEvent, TextInputView};

#[derive(Debug, Clone, PartialEq)]
pub enum BodyEditorEvent {
    OpenJsonContextMenu {
        position: Point<Pixels>,
        copy: code_editor::JsonCopyContext,
    },
}

impl EventEmitter<BodyEditorEvent> for BodyEditorView {}

struct FormDataRowInputs {
    key_input: Entity<TextInputView>,
    value_input: Entity<TextInputView>,
    _subscriptions: Vec<Subscription>,
}

pub struct BodyEditorView {
    request_state: Entity<RequestState>,
    raw_input: Entity<TextInputView>,
    graphql_query_input: Entity<TextInputView>,
    graphql_vars_input: Entity<TextInputView>,
    url_encoded_editor: Entity<KeyValueEditorView>,
    form_data_rows: HashMap<String, FormDataRowInputs>,
    beautified_raw: bool,
    beautified_raw_task: Option<Task<()>>,
    beautified_gql_vars: bool,
    beautified_gql_vars_task: Option<Task<()>>,
    side_by_side: bool,
    _subscriptions: Vec<Subscription>,
}

impl BodyEditorView {
    pub fn new(request_state: Entity<RequestState>, cx: &mut Context<Self>) -> Self {
        let (raw_text, raw_ct, gql_query, gql_vars) = {
            let state = request_state.read(cx);
            (
                state.raw_content().to_string(),
                state.raw_content_type(),
                state.graphql_query().to_string(),
                state.graphql_variables().to_string(),
            )
        };

        let raw_mode = if raw_ct == RawContentType::Json {
            CodeMode::Json
        } else {
            CodeMode::Plain
        };
        let raw_input = cx.new(|cx| {
            let mut input = TextInputView::new_code("Enter request body...", raw_mode, cx);
            if !raw_text.is_empty() {
                input.set_text(raw_text, cx);
            }
            input
        });
        let graphql_query_input = cx.new(|cx| {
            let mut input = TextInputView::new_code("query { ... }", CodeMode::Plain, cx);
            if !gql_query.is_empty() {
                input.set_text(gql_query, cx);
            }
            input
        });
        let graphql_vars_input = cx.new(|cx| {
            let mut input = TextInputView::new_code(r#"{"id": "1"}"#, CodeMode::Json, cx);
            if !gql_vars.is_empty() {
                input.set_text(gql_vars, cx);
            }
            input
        });

        let url_encoded_state = request_state.clone();
        let url_encoded_editor = cx.new(|cx| {
            KeyValueEditorView::new(url_encoded_state, KeyValueKind::FormUrlEncoded, None, cx)
        });

        let observer = cx.observe(&request_state, |this, _, cx| {
            this.sync_inputs(cx);
            cx.notify();
        });

        let raw_state = request_state.clone();
        let raw_sub = cx.subscribe(&raw_input, move |_, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                raw_state.update(cx, |state, cx| state.set_raw_content(value, cx));
            }
            TextInputEvent::OpenJsonContextMenu { position, copy } => {
                cx.emit(BodyEditorEvent::OpenJsonContextMenu {
                    position: *position,
                    copy: copy.clone(),
                });
            }
            _ => {}
        });

        let query_state = request_state.clone();
        let query_sub = cx.subscribe(&graphql_query_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(value) = event {
                let value = value.clone();
                query_state.update(cx, |state, cx| state.set_graphql_query(value, cx));
            }
        });

        let vars_state = request_state.clone();
        let vars_sub = cx.subscribe(&graphql_vars_input, move |_, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                vars_state.update(cx, |state, cx| state.set_graphql_variables(value, cx));
            }
            TextInputEvent::OpenJsonContextMenu { position, copy } => {
                cx.emit(BodyEditorEvent::OpenJsonContextMenu {
                    position: *position,
                    copy: copy.clone(),
                });
            }
            _ => {}
        });

        let mut view = Self {
            request_state,
            raw_input,
            graphql_query_input,
            graphql_vars_input,
            url_encoded_editor,
            form_data_rows: HashMap::new(),
            beautified_raw: false,
            beautified_raw_task: None,
            beautified_gql_vars: false,
            beautified_gql_vars_task: None,
            side_by_side: true,
            _subscriptions: vec![observer, raw_sub, query_sub, vars_sub],
        };
        view.sync_inputs(cx);
        view
    }

    pub fn set_side_by_side(&mut self, side_by_side: bool, cx: &mut Context<Self>) {
        if self.side_by_side != side_by_side {
            self.side_by_side = side_by_side;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn is_side_by_side(&self) -> bool {
        self.side_by_side
    }

    fn beautify_raw(&mut self, cx: &mut Context<Self>) {
        let ok = self
            .request_state
            .update(cx, |state, cx| state.beautify_raw_json(cx));
        if ok {
            self.beautified_raw = true;
            self.beautified_raw_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1800))
                    .await;
                this.update(cx, |view, cx| {
                    view.beautified_raw = false;
                    view.beautified_raw_task = None;
                    cx.notify();
                })
                .ok();
            }));
            cx.notify();
        }
    }

    fn beautify_gql_vars(&mut self, cx: &mut Context<Self>) {
        let ok = self
            .request_state
            .update(cx, |state, cx| state.beautify_graphql_variables_json(cx));
        if ok {
            self.beautified_gql_vars = true;
            self.beautified_gql_vars_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1800))
                    .await;
                this.update(cx, |view, cx| {
                    view.beautified_gql_vars = false;
                    view.beautified_gql_vars_task = None;
                    cx.notify();
                })
                .ok();
            }));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn is_beautified_raw(&self) -> bool {
        self.beautified_raw
    }

    #[cfg(test)]
    pub fn raw_input(&self) -> &Entity<TextInputView> {
        &self.raw_input
    }

    #[cfg(test)]
    pub fn trigger_beautify_raw_for_test(&mut self, cx: &mut Context<Self>) {
        self.beautify_raw(cx);
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let (raw_text, raw_ct, gql_query, gql_vars, fields) = {
            let state = self.request_state.read(cx);
            (
                state.raw_content().to_string(),
                state.raw_content_type(),
                state.graphql_query().to_string(),
                state.graphql_variables().to_string(),
                state.form_data_fields().to_vec(),
            )
        };

        let raw_mode = if raw_ct == RawContentType::Json {
            CodeMode::Json
        } else {
            CodeMode::Plain
        };
        self.raw_input.update(cx, |input, cx| {
            input.set_code_mode(raw_mode, cx);
        });

        if self.raw_input.read(cx).text() != raw_text {
            self.raw_input.update(cx, |input, cx| {
                input.set_text(raw_text, cx);
            });
        }
        if self.graphql_query_input.read(cx).text() != gql_query {
            self.graphql_query_input.update(cx, |input, cx| {
                input.set_text(gql_query, cx);
            });
        }
        if self.graphql_vars_input.read(cx).text() != gql_vars {
            self.graphql_vars_input.update(cx, |input, cx| {
                input.set_text(gql_vars, cx);
            });
        }

        let active_ids: HashSet<String> = fields.iter().map(|f| f.id.clone()).collect();
        self.form_data_rows.retain(|id, _| active_ids.contains(id));

        for field in fields {
            if let Some(row) = self.form_data_rows.get(&field.id) {
                if row.key_input.read(cx).text() != field.key {
                    row.key_input.update(cx, |input, cx| {
                        input.set_text(field.key.clone(), cx);
                    });
                }
                if field.field_type == FormDataFieldType::Text
                    && row.value_input.read(cx).text() != field.value
                {
                    row.value_input.update(cx, |input, cx| {
                        input.set_text(field.value.clone(), cx);
                    });
                }
            } else {
                let row = self.create_form_data_row(&field, cx);
                self.form_data_rows.insert(field.id, row);
            }
        }
    }

    fn create_form_data_row(
        &self,
        field: &FormDataField,
        cx: &mut Context<Self>,
    ) -> FormDataRowInputs {
        let initial_key = field.key.clone();
        let initial_value = if field.field_type == FormDataFieldType::Text {
            field.value.clone()
        } else {
            String::new()
        };

        let key_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Field", cx);
            if !initial_key.is_empty() {
                input.set_text(initial_key, cx);
            }
            input
        });
        let value_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Value", cx);
            if !initial_value.is_empty() {
                input.set_text(initial_value, cx);
            }
            input
        });

        let state_for_key = self.request_state.clone();
        let id_for_key = field.id.clone();
        let key_sub = cx.subscribe(&key_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(value) = event {
                let value = value.clone();
                let id = id_for_key.clone();
                state_for_key.update(cx, |state, cx| state.update_form_data_key(&id, value, cx));
            }
        });

        let state_for_val = self.request_state.clone();
        let id_for_val = field.id.clone();
        let val_sub = cx.subscribe(&value_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(value) = event {
                let value = value.clone();
                let id = id_for_val.clone();
                state_for_val
                    .update(cx, |state, cx| state.update_form_data_value(&id, value, cx));
            }
        });

        FormDataRowInputs {
            key_input,
            value_input,
            _subscriptions: vec![key_sub, val_sub],
        }
    }

    fn pick_binary_file(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select binary file".into()),
        });
        let state = self.request_state.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(path) = paths.into_iter().next()
            {
                state.update(cx, |state, cx| {
                    state.set_binary_file_path(Some(path), cx);
                });
            }
        })
        .detach();
    }

    fn pick_form_data_file(&mut self, field_id: String, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select file".into()),
        });
        let state = self.request_state.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(path) = paths.into_iter().next()
            {
                let path_str = path.to_string_lossy().into_owned();
                state.update(cx, |state, cx| {
                    state.update_form_data_value(&field_id, path_str, cx);
                });
            }
        })
        .detach();
    }

    fn render_kind_selector(
        &self,
        active_kind: RequestBodyKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut bar = div()
            .id("body-kind-selector-scroll")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme::border_default());
        if self.side_by_side {
            bar = bar.w_full().min_w_0().overflow_x_scroll();
        } else {
            bar = bar.flex_wrap();
        }

        for kind in RequestBodyKind::all().iter().copied() {
            let is_active = kind == active_kind;
            bar = bar.child(
                div()
                    .id(SharedString::from(format!("body-kind-{}", kind.as_str())))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_xs()
                    .border_1()
                    .border_color(if is_active {
                        theme::border_focused()
                    } else {
                        theme::border_default()
                    })
                    .bg(if is_active {
                        theme::bg_elevated()
                    } else {
                        theme::bg_app()
                    })
                    .text_color(if is_active {
                        theme::text_primary()
                    } else {
                        theme::text_muted()
                    })
                    .hover(|style| style.text_color(theme::text_primary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request_state
                            .update(cx, |state, cx| state.set_body_kind(kind, cx));
                    }))
                    .child(kind.as_str()),
            );
        }

        bar
    }

    fn render_raw_pane(
        &self,
        content_type: RawContentType,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(10.0))
            .py(px(6.0));

        let mut type_pills = div().flex().flex_row().items_center().gap(px(4.0));
        for ct in RawContentType::all().iter().copied() {
            let is_active = ct == content_type;
            type_pills = type_pills.child(
                div()
                    .id(SharedString::from(format!("raw-ct-{}", ct.as_str())))
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_xs()
                    .bg(if is_active {
                        theme::bg_elevated()
                    } else {
                        theme::bg_app()
                    })
                    .border_1()
                    .border_color(if is_active {
                        theme::border_focused()
                    } else {
                        theme::border_default()
                    })
                    .text_color(if is_active {
                        theme::text_primary()
                    } else {
                        theme::text_muted()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request_state
                            .update(cx, |state, cx| state.set_raw_content_type(ct, cx));
                    }))
                    .child(ct.as_str()),
            );
        }

        toolbar = toolbar.child(type_pills);
        if content_type == RawContentType::Json {
            let mut btn = div()
                .id("raw-format-json")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_xs()
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(if self.beautified_raw {
                    theme::accent_primary()
                } else {
                    theme::border_default()
                })
                .text_color(if self.beautified_raw {
                    theme::accent_primary()
                } else {
                    theme::text_primary()
                })
                .hover(|style| style.bg(theme::border_default()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.beautify_raw(cx);
                }));
            if self.beautified_raw {
                btn = btn
                    .child(icon(IconName::Check, 11.0, theme::accent_primary()))
                    .child("Beautified");
            } else {
                btn = btn.child("Beautify");
            }
            toolbar = toolbar.child(btn);
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(px(10.0))
                    .pb(px(10.0))
                    .child(self.raw_input.clone()),
            )
    }

    fn render_form_data_pane(
        &self,
        fields: Vec<FormDataField>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            .child(div().w(px(58.0)).flex_shrink_0().child("Type"))
            .child(div().flex_1().child("Value"))
            .child(
                div()
                    .id("form-data-add")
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
                        this.request_state.update(cx, |state, cx| {
                            state.add_form_data_field(cx);
                        });
                    }))
                    .child("+ Add"),
            );

        let body = if fields.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No form-data fields yet")
                .into_any_element()
        } else {
            let mut list = div()
                .id("form-data-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0));

            for field in fields {
                let Some(inputs) = self.form_data_rows.get(&field.id) else {
                    continue;
                };
                let toggle_id = field.id.clone();
                let type_id = field.id.clone();
                let remove_id = field.id.clone();
                let file_id = field.id.clone();
                let next_type = match field.field_type {
                    FormDataFieldType::Text => FormDataFieldType::File,
                    FormDataFieldType::File => FormDataFieldType::Text,
                };
                let view_toggle = cx.entity().clone();
                let view_type = cx.entity().clone();
                let view_remove = cx.entity().clone();
                let view_file = cx.entity().clone();

                let mut check = div()
                    .id(SharedString::from(format!("fd-toggle-{}", field.id)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(4.0))
                    .border_1()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .border_color(if field.enabled {
                        theme::accent_primary()
                    } else {
                        theme::border_default()
                    })
                    .bg(if field.enabled {
                        theme::accent_primary()
                    } else {
                        theme::bg_input()
                    })
                    .text_color(theme::text_primary())
                    .on_click(move |_, _, cx| {
                        let id = toggle_id.clone();
                        view_toggle.update(cx, |this, cx| {
                            this.request_state
                                .update(cx, |state, cx| state.toggle_form_data_field(&id, cx));
                        });
                    });
                if field.enabled {
                    check = check.child("x");
                }

                let value_cell = match field.field_type {
                    FormDataFieldType::Text => inputs.value_input.clone().into_any_element(),
                    FormDataFieldType::File => {
                        let label = if field.value.is_empty() {
                            "No file selected".to_string()
                        } else {
                            Path::new(&field.value)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&field.value)
                                .to_string()
                        };
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .h(px(30.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("fd-pick-{}", field.id)))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(theme::bg_elevated())
                                    .border_1()
                                    .border_color(theme::border_default())
                                    .text_color(theme::text_primary())
                                    .hover(|style| style.bg(theme::border_default()))
                                    .on_click(move |_, _, cx| {
                                        let id = file_id.clone();
                                        view_file.update(cx, |this, cx| {
                                            this.pick_form_data_file(id, cx);
                                        });
                                    })
                                    .child("Choose File"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(label),
                            )
                            .into_any_element()
                    }
                };

                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(check)
                        .child(div().flex_1().min_w_0().child(inputs.key_input.clone()))
                        .child(
                            div()
                                .id(SharedString::from(format!("fd-type-{}", field.id)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(58.0))
                                .h(px(30.0))
                                .flex_shrink_0()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_xs()
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_default())
                                .text_color(theme::text_primary())
                                .hover(|style| style.bg(theme::border_default()))
                                .on_click(move |_, _, cx| {
                                    let id = type_id.clone();
                                    view_type.update(cx, |this, cx| {
                                        this.request_state.update(cx, |state, cx| {
                                            state.set_form_data_field_type(&id, next_type, cx);
                                        });
                                    });
                                })
                                .child(match field.field_type {
                                    FormDataFieldType::Text => "Text",
                                    FormDataFieldType::File => "File",
                                }),
                        )
                        .child(div().flex_1().min_w_0().child(value_cell))
                        .child(
                            div()
                                .id(SharedString::from(format!("fd-rm-{}", field.id)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .hover(|style| {
                                    style.bg(theme::danger_bg()).text_color(theme::danger())
                                })
                                .on_click(move |_, _, cx| {
                                    let id = remove_id.clone();
                                    view_remove.update(cx, |this, cx| {
                                        this.request_state.update(cx, |state, cx| {
                                            state.remove_form_data_field(&id, cx);
                                        });
                                    });
                                })
                                .child("x"),
                        ),
                );
            }

            list.into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(body)
    }

    fn render_binary_pane(
        &self,
        file_path: Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .id("binary-pick-file")
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_color(theme::text_primary())
                    .hover(|style| style.bg(theme::border_default()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick_binary_file(cx);
                    }))
                    .child("Choose File"),
            );

        if let Some(path) = file_path {
            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(path),
                )
                .child(
                    div()
                        .id("binary-clear-file")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .hover(|style| style.bg(theme::danger_bg()).text_color(theme::danger()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_state
                                .update(cx, |state, cx| state.set_binary_file_path(None, cx));
                        }))
                        .child("Clear"),
                );
        } else {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("No file selected"),
            );
        }

        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_start()
            .p(px(14.0))
            .child(row)
    }

    fn render_graphql_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query_col = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(4.0))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("Query"),
            )
            .child(self.graphql_query_input.clone());

        let vars_col = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Variables (JSON)"),
                    )
                    .child({
                        let mut btn = div()
                            .id("gql-format-vars")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(if self.beautified_gql_vars {
                                theme::accent_primary()
                            } else {
                                theme::border_default()
                            })
                            .text_color(if self.beautified_gql_vars {
                                theme::accent_primary()
                            } else {
                                theme::text_primary()
                            })
                            .hover(|style| style.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.beautify_gql_vars(cx);
                            }));
                        if self.beautified_gql_vars {
                            btn = btn
                                .child(icon(IconName::Check, 11.0, theme::accent_primary()))
                                .child("Beautified");
                        } else {
                            btn = btn.child("Beautify");
                        }
                        btn
                    }),
            )
            .child(self.graphql_vars_input.clone());

        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .p(px(10.0))
            .child(query_col)
            .child(vars_col)
    }
}

impl Render for BodyEditorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (kind, raw_ct, form_data_fields, binary_path) = {
            let state = self.request_state.read(cx);
            (
                state.body_kind(),
                state.raw_content_type(),
                state.form_data_fields().to_vec(),
                state
                    .binary_file_path()
                    .map(|p| p.to_string_lossy().into_owned()),
            )
        };

        let pane = match kind {
            RequestBodyKind::None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("This request does not have a body")
                .into_any_element(),
            RequestBodyKind::Raw => self.render_raw_pane(raw_ct, cx).into_any_element(),
            RequestBodyKind::FormUrlEncoded => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.url_encoded_editor.clone())
                .into_any_element(),
            RequestBodyKind::FormData => self
                .render_form_data_pane(form_data_fields, cx)
                .into_any_element(),
            RequestBodyKind::Binary => self.render_binary_pane(binary_path, cx).into_any_element(),
            RequestBodyKind::GraphQL => self.render_graphql_pane(cx).into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_app())
            .child(self.render_kind_selector(kind, cx))
            .child(pane)
    }
}
