use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, Pixels, Point, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::theme;
use crate::models::variable::Variable;
use crate::state::collections::CollectionsState;
use crate::views::text_input::{TextInputEvent, TextInputView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollectionVarsPanelEvent {
    Close,
    AddVariable(String),
    RequestDeleteVariable {
        collection_id: String,
        variable_id: String,
        variable_key: String,
    },
}

#[derive(Clone)]
struct DraggedCollectionVar {
    collection_id: String,
    var_id: String,
    label: SharedString,
    position: Point<Pixels>,
}

impl DraggedCollectionVar {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedCollectionVar {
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
                    .rounded(px(6.0))
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::accent_primary())
                    .shadow_md()
                    .font_family(theme::mono_font())
                    .text_xs()
                    .text_color(theme::var_resolved_color())
                    .child(self.label.clone()),
            )
    }
}

struct VarInputRow {
    value_input: Entity<TextInputView>,
    _sub: Subscription,
}

pub struct CollectionVarsPanelView {
    collections_state: Entity<CollectionsState>,
    collection_id: Option<String>,
    rows: HashMap<String, VarInputRow>,
    copied_var_id: Option<String>,
    copied_reset_task: Option<Task<()>>,
    _observer: Subscription,
}

impl EventEmitter<CollectionVarsPanelEvent> for CollectionVarsPanelView {}

impl CollectionVarsPanelView {
    pub fn new(collections_state: Entity<CollectionsState>, cx: &mut Context<Self>) -> Self {
        let observer = cx.observe(&collections_state, |this, _, cx| {
            this.sync_rows(cx);
            cx.notify();
        });
        Self {
            collections_state,
            collection_id: None,
            rows: HashMap::new(),
            copied_var_id: None,
            copied_reset_task: None,
            _observer: observer,
        }
    }

    pub fn set_collection(&mut self, collection_id: Option<String>, cx: &mut Context<Self>) {
        if self.collection_id == collection_id {
            return;
        }
        self.collection_id = collection_id;
        self.rows.clear();
        self.copied_var_id = None;
        self.copied_reset_task = None;
        self.sync_rows(cx);
        cx.notify();
    }

    fn current_variables(&self, cx: &Context<Self>) -> Vec<Variable> {
        let Some(col_id) = &self.collection_id else {
            return Vec::new();
        };
        self.collections_state.read(cx).collection_variables(col_id)
    }

    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        let vars = self.current_variables(cx);
        let active_ids: HashSet<String> = vars.iter().map(|v| v.id.clone()).collect();
        self.rows.retain(|id, _| active_ids.contains(id));

        let Some(col_id) = self.collection_id.clone() else {
            return;
        };

        for var in vars {
            if let Some(row) = self.rows.get(&var.id) {
                if row.value_input.read(cx).text() != var.value {
                    let val = var.value.clone();
                    row.value_input
                        .update(cx, |input, cx| input.set_text(val, cx));
                }
            } else {
                let initial_val = var.value.clone();
                let value_input = cx.new(|cx| {
                    let mut input = TextInputView::new_compact("Value", cx);
                    input.enable_monospace(cx);
                    if !initial_val.is_empty() {
                        input.set_text(initial_val, cx);
                    }
                    input
                });
                let cols_state = self.collections_state.clone();
                let cid = col_id.clone();
                let vid = var.id.clone();
                let sub = cx.subscribe(&value_input, move |_, _, event, cx| {
                    if let TextInputEvent::Changed(value) = event {
                        let value = value.clone();
                        cols_state.update(cx, |cols, cx| {
                            cols.update_collection_variable_value(&cid, &vid, value, cx);
                        });
                    }
                });
                self.rows.insert(
                    var.id,
                    VarInputRow {
                        value_input,
                        _sub: sub,
                    },
                );
            }
        }
    }

    fn mark_copied(&mut self, var_id: String, copy_text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(copy_text));
        self.copied_var_id = Some(var_id);
        self.copied_reset_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1800))
                .await;
            this.update(cx, |view, cx| {
                view.copied_var_id = None;
                view.copied_reset_task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for CollectionVarsPanelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (col_name, vars) = {
            let cols = self.collections_state.read(cx);
            let name = self
                .collection_id
                .as_deref()
                .and_then(|cid| cols.collection(cid))
                .map(|c| c.name.clone())
                .unwrap_or_default();
            let list = self
                .collection_id
                .as_deref()
                .map(|cid| cols.collection_variables(cid))
                .unwrap_or_default();
            (name, list)
        };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(theme::border_default())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_primary())
                            .child(icon(IconName::Sliders, 12.0, theme::accent_primary()))
                            .child("Variables"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(theme::text_muted())
                            .child(col_name),
                    ),
            )
            .child(
                div()
                    .id("close-collection-vars-panel")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::bg_elevated()))
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(CollectionVarsPanelEvent::Close);
                    }))
                    .child(icon(IconName::Close, 13.0, theme::text_muted())),
            );

        let mut list = div()
            .id("collection-vars-panel-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(10.0));

        for (idx, var) in vars.into_iter().enumerate() {
            let Some(col_id) = self.collection_id.clone() else {
                break;
            };
            let var_id_toggle = var.id.clone();
            let col_id_del = col_id.clone();
            let col_id_drop = col_id.clone();
            let var_id_del = var.id.clone();
            let var_id_copy = var.id.clone();
            let var_id_drop = var.id.clone();
            let var_key_del = var.key.clone();
            let is_copied = self.copied_var_id.as_deref() == Some(var.id.as_str());
            let key_label = if var.key.trim().is_empty() {
                "(unnamed)".to_string()
            } else {
                format!("{{{{{}}}}}", var.key)
            };
            let copy_text = key_label.clone();
            let drag_data = DraggedCollectionVar {
                collection_id: col_id.clone(),
                var_id: var.id.clone(),
                label: key_label.clone().into(),
                position: Point::default(),
            };

            let mut card = div()
                .id(SharedString::from(format!("col-var-card-{}", var.id)))
                .w_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(theme::border_default())
                .drag_over::<DraggedCollectionVar>(|s, _, _, _| {
                    s.border_t_2().border_color(theme::accent_primary())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedCollectionVar, _, cx| {
                    if dragged.collection_id == col_id_drop && dragged.var_id != var_id_drop {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.reorder_collection_variable(
                                &col_id_drop,
                                &dragged.var_id,
                                &var_id_drop,
                                cx,
                            );
                        });
                    }
                }))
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
                                .gap(px(4.0))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("col-var-drag-{idx}")))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px(14.0))
                                        .h(px(18.0))
                                        .flex_shrink_0()
                                        .cursor_grab()
                                        .on_drag(drag_data, |info: &DraggedCollectionVar, pos, _, cx| {
                                            cx.new(|_| info.clone().positioned(pos))
                                        })
                                        .child(icon(IconName::GripVertical, 11.0, theme::gutter_text())),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("col-var-toggle-{idx}")))
                                        .w(px(15.0))
                                        .h(px(15.0))
                                        .rounded(px(4.0))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .border_1()
                                        .border_color(if var.enabled {
                                            theme::accent_primary()
                                        } else {
                                            theme::border_default()
                                        })
                                        .bg(if var.enabled {
                                            theme::accent_primary()
                                        } else {
                                            theme::bg_input()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.collections_state.update(cx, |cols, cx| {
                                                cols.toggle_collection_variable(
                                                    &col_id,
                                                    &var_id_toggle,
                                                    cx,
                                                );
                                            });
                                        }))
                                        .when(var.enabled, |d| {
                                            d.child(icon(IconName::Check, 10.0, theme::bg_app()))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .font_family(theme::mono_font())
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(if var.enabled {
                                            theme::var_resolved_color()
                                        } else {
                                            theme::text_muted()
                                        })
                                        .child(key_label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("col-var-copy-{idx}")))
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .rounded(px(4.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::border_default()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.mark_copied(
                                                var_id_copy.clone(),
                                                copy_text.clone(),
                                                cx,
                                            );
                                        }))
                                        .child(icon(
                                            if is_copied {
                                                IconName::Check
                                            } else {
                                                IconName::Copy
                                            },
                                            11.0,
                                            if is_copied {
                                                theme::accent_primary()
                                            } else {
                                                theme::text_muted()
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("col-var-del-{idx}")))
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .rounded(px(4.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::danger_bg()))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(
                                                CollectionVarsPanelEvent::RequestDeleteVariable {
                                                    collection_id: col_id_del.clone(),
                                                    variable_id: var_id_del.clone(),
                                                    variable_key: var_key_del.clone(),
                                                },
                                            );
                                        }))
                                        .child(icon(IconName::Close, 11.0, theme::text_muted())),
                                ),
                        ),
                );

            if let Some(row) = self.rows.get(&var.id) {
                card = card.child(row.value_input.clone());
            }
            list = list.child(card);
        }

        let footer = div()
            .p(px(10.0))
            .border_t_1()
            .border_color(theme::border_default())
            .child(
                div()
                    .id("col-vars-panel-add")
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(5.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .hover(|s| s.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(col_id) = this.collection_id.clone() {
                            cx.emit(CollectionVarsPanelEvent::AddVariable(col_id));
                        }
                    }))
                    .child(icon(IconName::Plus, 12.0, theme::accent_primary()))
                    .child("Add Variable"),
            );

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(list)
            .child(footer)
    }
}
