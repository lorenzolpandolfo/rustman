use std::collections::{HashMap, HashSet};

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton, Pixels, Point, Render,
    SharedString, Subscription, Window, actions, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::key_value_row::KeyValueRow;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::variable::Variable;
use crate::state::collections::CollectionsState;
use crate::state::variables::VariablesState;
use crate::views::text_input::{TextInputEvent, TextInputView};

actions!(variables_modal, [ConfirmVariablesModal]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariablesModalEvent {
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VariableScope {
    Global,
    Collection,
}

#[derive(Clone)]
struct DraggedModalVar {
    var_id: String,
    label: SharedString,
    position: Point<Pixels>,
}

impl DraggedModalVar {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedModalVar {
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

struct VarRowInputs {
    key_input: Entity<TextInputView>,
    value_input: Entity<TextInputView>,
    _subscriptions: Vec<Subscription>,
}

pub struct VariablesModalView {
    focus_handle: FocusHandle,
    pending_focus: Option<FocusHandle>,
    variables_state: Entity<VariablesState>,
    collections_state: Entity<CollectionsState>,
    scope: VariableScope,
    selected_collection_id: Option<String>,
    rows: HashMap<String, VarRowInputs>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<VariablesModalEvent> for VariablesModalView {}

impl Focusable for VariablesModalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl VariablesModalView {
    pub fn new(
        variables_state: Entity<VariablesState>,
        collections_state: Entity<CollectionsState>,
        initial_collection_id: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected_collection_id = initial_collection_id.or_else(|| {
            collections_state
                .read(cx)
                .collections()
                .first()
                .map(|c| c.id.clone())
        });
        let var_obs = cx.observe(&variables_state, |this, _, cx| {
            this.sync_rows(cx);
            cx.notify();
        });
        let col_obs = cx.observe(&collections_state, |this, cols, cx| {
            if this.selected_collection_id.is_none() {
                this.selected_collection_id =
                    cols.read(cx).collections().first().map(|c| c.id.clone());
            }
            this.sync_rows(cx);
            cx.notify();
        });
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            pending_focus: None,
            variables_state,
            collections_state,
            scope: VariableScope::Collection,
            selected_collection_id,
            rows: HashMap::new(),
            _subscriptions: vec![var_obs, col_obs],
        };
        view.sync_rows(cx);
        view
    }

    fn current_variables(&self, cx: &App) -> Vec<Variable> {
        match self.scope {
            VariableScope::Global => self.variables_state.read(cx).globals().to_vec(),
            VariableScope::Collection => {
                let Some(col_id) = &self.selected_collection_id else {
                    return Vec::new();
                };
                self.collections_state.read(cx).collection_variables(col_id)
            }
        }
    }

    fn flush_inputs(&self, cx: &mut Context<Self>) {
        let vars = self.current_variables(cx);
        for var in vars {
            let Some(inputs) = self.rows.get(&var.id) else {
                continue;
            };
            let key_text = inputs.key_input.read(cx).text().to_string();
            let val_text = inputs.value_input.read(cx).text().to_string();
            match self.scope {
                VariableScope::Global => {
                    if key_text != var.key {
                        self.variables_state
                            .update(cx, |s, cx| s.update_global_key(&var.id, key_text, cx));
                    }
                    if val_text != var.value {
                        self.variables_state
                            .update(cx, |s, cx| s.update_global_value(&var.id, val_text, cx));
                    }
                }
                VariableScope::Collection => {
                    if let Some(cid) = &self.selected_collection_id {
                        if key_text != var.key {
                            self.collections_state.update(cx, |c, cx| {
                                c.update_collection_variable_key(cid, &var.id, key_text, cx);
                            });
                        }
                        if val_text != var.value {
                            self.collections_state.update(cx, |c, cx| {
                                c.update_collection_variable_value(cid, &var.id, val_text, cx);
                            });
                        }
                    }
                }
            }
        }
    }

    fn sync_rows(&mut self, cx: &mut Context<Self>) {
        let vars = self.current_variables(cx);
        let active_ids: HashSet<String> = vars.iter().map(|v| v.id.clone()).collect();
        self.rows.retain(|id, _| active_ids.contains(id));

        for var in vars {
            if let Some(row) = self.rows.get(&var.id) {
                if row.key_input.read(cx).text() != var.key {
                    row.key_input
                        .update(cx, |input, cx| input.set_text(var.key.clone(), cx));
                }
                if row.value_input.read(cx).text() != var.value {
                    row.value_input
                        .update(cx, |input, cx| input.set_text(var.value.clone(), cx));
                }
            } else {
                let row = self.create_row_inputs(&var, cx);
                self.rows.insert(var.id, row);
            }
        }
    }

    fn focus_adjacent_field(
        &mut self,
        var_id: &str,
        is_value: bool,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let ordered_ids: Vec<String> = self
            .current_variables(cx)
            .into_iter()
            .map(|v| v.id)
            .collect();
        let Some(pos) = ordered_ids.iter().position(|id| id == var_id) else {
            return;
        };
        let target = match (is_value, forward) {
            (false, true) => self
                .rows
                .get(var_id)
                .map(|r| r.value_input.read(cx).focus_handle(cx)),
            (true, false) => self
                .rows
                .get(var_id)
                .map(|r| r.key_input.read(cx).focus_handle(cx)),
            (true, true) => ordered_ids
                .get(pos + 1)
                .and_then(|next_id| self.rows.get(next_id).map(|r| r.key_input.read(cx).focus_handle(cx))),
            (false, false) => pos
                .checked_sub(1)
                .and_then(|prev_idx| ordered_ids.get(prev_idx))
                .and_then(|prev_id| self.rows.get(prev_id).map(|r| r.value_input.read(cx).focus_handle(cx))),
        };
        if let Some(handle) = target {
            self.pending_focus = Some(handle);
            cx.notify();
        }
    }

    fn create_row_inputs(&self, var: &Variable, cx: &mut Context<Self>) -> VarRowInputs {
        let initial_key = var.key.clone();
        let initial_val = var.value.clone();
        let key_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Variable", cx);
            input.enable_monospace(cx);
            input.enable_tab_navigation(cx);
            if !initial_key.is_empty() {
                input.set_text(initial_key, cx);
            }
            input
        });
        let value_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Value", cx);
            input.enable_monospace(cx);
            input.enable_tab_navigation(cx);
            if !initial_val.is_empty() {
                input.set_text(initial_val, cx);
            }
            input
        });

        let scope = self.scope;
        let col_id = self.selected_collection_id.clone();
        let key_var_id = var.id.clone();
        let key_sub = cx.subscribe(&key_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                match scope {
                    VariableScope::Global => {
                        this.variables_state
                            .update(cx, |s, cx| s.update_global_key(&key_var_id, value, cx));
                    }
                    VariableScope::Collection => {
                        if let Some(cid) = &col_id {
                            this.collections_state.update(cx, |c, cx| {
                                c.update_collection_variable_key(cid, &key_var_id, value, cx);
                            });
                        }
                    }
                }
            }
            TextInputEvent::Submitted(_) => {
                this.flush_inputs(cx);
                this.close(cx);
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_field(&key_var_id, false, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_field(&key_var_id, false, false, cx);
            }
            _ => {}
        });

        let col_id_v = self.selected_collection_id.clone();
        let val_var_id = var.id.clone();
        let val_sub = cx.subscribe(&value_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                match scope {
                    VariableScope::Global => {
                        this.variables_state
                            .update(cx, |s, cx| s.update_global_value(&val_var_id, value, cx));
                    }
                    VariableScope::Collection => {
                        if let Some(cid) = &col_id_v {
                            this.collections_state.update(cx, |c, cx| {
                                c.update_collection_variable_value(cid, &val_var_id, value, cx);
                            });
                        }
                    }
                }
            }
            TextInputEvent::Submitted(_) => {
                this.flush_inputs(cx);
                this.close(cx);
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_field(&val_var_id, true, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_field(&val_var_id, true, false, cx);
            }
            _ => {}
        });

        VarRowInputs {
            key_input,
            value_input,
            _subscriptions: vec![key_sub, val_sub],
        }
    }

    fn set_scope(&mut self, index: usize, cx: &mut Context<Self>) {
        let next = if index == 0 {
            VariableScope::Collection
        } else {
            VariableScope::Global
        };
        if self.scope != next {
            self.scope = next;
            self.rows.clear();
            self.sync_rows(cx);
            cx.notify();
        }
    }

    pub fn add_variable(&mut self, cx: &mut Context<Self>) {
        let new_id = match self.scope {
            VariableScope::Global => Some(self.variables_state.update(cx, |s, cx| s.add_global(cx))),
            VariableScope::Collection => self.selected_collection_id.as_ref().and_then(|cid| {
                self.collections_state
                    .update(cx, |c, cx| c.add_collection_variable(cid, cx))
            }),
        };
        if let Some(var_id) = new_id {
            self.sync_rows(cx);
            self.pending_focus = self
                .rows
                .get(&var_id)
                .map(|r| r.key_input.read(cx).focus_handle(cx));
            cx.notify();
        }
    }

    pub fn select_collection_and_add_variable(
        &mut self,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        self.scope = VariableScope::Collection;
        self.selected_collection_id = Some(collection_id);
        self.rows.clear();
        self.sync_rows(cx);
        self.add_variable(cx);
    }

    #[cfg(test)]
    pub fn is_collection_scope(&self) -> bool {
        self.scope == VariableScope::Collection
    }

    #[cfg(test)]
    pub fn selected_collection_id(&self) -> Option<&str> {
        self.selected_collection_id.as_deref()
    }

    #[cfg(test)]
    pub fn row_key_focus_handle(&self, id: &str, cx: &App) -> Option<FocusHandle> {
        self.rows
            .get(id)
            .map(|r| r.key_input.read(cx).focus_handle(cx))
    }

    fn toggle_variable(&mut self, var_id: &str, cx: &mut Context<Self>) {
        match self.scope {
            VariableScope::Global => {
                self.variables_state
                    .update(cx, |s, cx| s.toggle_global(var_id, cx));
            }
            VariableScope::Collection => {
                if let Some(cid) = &self.selected_collection_id {
                    self.collections_state
                        .update(cx, |c, cx| c.toggle_collection_variable(cid, var_id, cx));
                }
            }
        }
    }

    fn remove_variable(&mut self, var_id: &str, cx: &mut Context<Self>) {
        match self.scope {
            VariableScope::Global => {
                self.variables_state
                    .update(cx, |s, cx| s.remove_global(var_id, cx));
            }
            VariableScope::Collection => {
                if let Some(cid) = &self.selected_collection_id {
                    self.collections_state
                        .update(cx, |c, cx| c.remove_collection_variable(cid, var_id, cx));
                }
            }
        }
    }

    fn reorder_variable(&mut self, source_id: &str, target_id: &str, cx: &mut Context<Self>) {
        match self.scope {
            VariableScope::Global => {
                self.variables_state
                    .update(cx, |s, cx| s.reorder_global(source_id, target_id, cx));
            }
            VariableScope::Collection => {
                if let Some(cid) = &self.selected_collection_id {
                    self.collections_state.update(cx, |c, cx| {
                        c.reorder_collection_variable(cid, source_id, target_id, cx);
                    });
                }
            }
        }
    }

    fn confirm(&mut self, _: &ConfirmVariablesModal, _window: &mut Window, cx: &mut Context<Self>) {
        self.flush_inputs(cx);
        self.close(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(VariablesModalEvent::Closed);
    }
}

impl Render for VariablesModalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(handle) = self.pending_focus.take() {
            window.focus(&handle, cx);
        }
        let var_error = self
            .variables_state
            .read(cx)
            .error()
            .map(str::to_string);
        let collections: Vec<(String, String)> = self
            .collections_state
            .read(cx)
            .collections()
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let vars = self.current_variables(cx);
        let active_tab = match self.scope {
            VariableScope::Collection => 0,
            VariableScope::Global => 1,
        };
        let view = cx.entity().clone();
        let tabs = TabBar::new(
            vec!["Collection Variables".into(), "Global Variables".into()],
            active_tab,
        )
        .on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| this.set_scope(idx, cx));
        });

        let mut card = div()
            .id("variables-modal-card")
            .w(px(680.0))
            .max_w_full()
            .h(px(460.0))
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(16.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(theme::border_default())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::text_primary())
                                    .child("Variables"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("Use {{variable}} in URL, Headers, Auth, and Body. Collection overrides Global."),
                            ),
                    )
                    .child(
                        div()
                            .id("vars-modal-close")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                            .child(icon(IconName::Close, 15.0, theme::text_muted())),
                    ),
            )
            .child(tabs);

        if let Some(err) = var_error {
            card = card.child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(theme::danger_bg())
                    .border_b_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .text_color(theme::danger())
                    .child(err),
            );
        }

        if self.scope == VariableScope::Collection {
            let mut picker = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(theme::border_default());

            if collections.is_empty() {
                picker = picker.child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("Create a collection first to manage collection variables."),
                );
            } else {
                for (cid, cname) in collections {
                    let is_selected = self.selected_collection_id.as_deref() == Some(cid.as_str());
                    let cid_click = cid.clone();
                    picker = picker.child(
                        div()
                            .id(SharedString::from(format!("var-col-{cid}")))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_xs()
                            .border_1()
                            .border_color(if is_selected {
                                theme::accent_postman()
                            } else {
                                theme::border_default()
                            })
                            .bg(if is_selected {
                                theme::bg_elevated()
                            } else {
                                theme::bg_app()
                            })
                            .text_color(if is_selected {
                                theme::text_primary()
                            } else {
                                theme::text_muted()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_collection_id = Some(cid_click.clone());
                                this.rows.clear();
                                this.sync_rows(cx);
                                cx.notify();
                            }))
                            .child(cname),
                    );
                }
            }
            card = card.child(picker);
        }

        let header_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme::border_default())
            .text_xs()
            .text_color(theme::text_muted())
            .child(div().w(px(16.0)).flex_shrink_0())
            .child(div().w(px(20.0)).flex_shrink_0())
            .child(div().flex_1().child("Variable"))
            .child(div().flex_1().child("Value"))
            .child(
                div()
                    .id("vars-add-btn")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_color(theme::text_primary())
                    .hover(|s| s.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, _, cx| this.add_variable(cx)))
                    .child(icon(IconName::Plus, 12.0, theme::text_primary()))
                    .child("Add"),
            );

        let list = if vars.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No variables yet.")
                .into_any_element()
        } else {
            let mut scroll = div()
                .id("vars-list-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(12.0));

            for var in vars {
                let Some(inputs) = self.rows.get(&var.id) else {
                    continue;
                };
                let toggle_id = var.id.clone();
                let remove_id = var.id.clone();
                let drop_id = var.id.clone();
                let v_toggle = cx.entity().clone();
                let v_remove = cx.entity().clone();
                let label = if var.key.trim().is_empty() {
                    "(unnamed)".to_string()
                } else {
                    format!("{{{{{}}}}}", var.key)
                };
                let drag_data = DraggedModalVar {
                    var_id: var.id.clone(),
                    label: label.into(),
                    position: Point::default(),
                };
                let handle = div()
                    .id(SharedString::from(format!("var-drag-{}", var.id)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(16.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .cursor_grab()
                    .on_drag(drag_data, |info: &DraggedModalVar, pos, _, cx| {
                        cx.new(|_| info.clone().positioned(pos))
                    })
                    .child(icon(IconName::GripVertical, 12.0, theme::gutter_text()));

                let row = KeyValueRow::new(
                    SharedString::from(format!("var-row-{}", var.id)),
                    var.enabled,
                    inputs.key_input.clone().into_any_element(),
                    inputs.value_input.clone().into_any_element(),
                )
                .leading(handle.into_any_element())
                .on_toggle(move |_, _, cx| {
                    let id = toggle_id.clone();
                    v_toggle.update(cx, |this, cx| this.toggle_variable(&id, cx));
                })
                .on_remove(move |_, _, cx| {
                    let id = remove_id.clone();
                    v_remove.update(cx, |this, cx| this.remove_variable(&id, cx));
                });

                scroll = scroll.child(
                    div()
                        .rounded(px(6.0))
                        .drag_over::<DraggedModalVar>(|s, _, _, _| {
                            s.border_t_2().border_color(theme::accent_primary())
                        })
                        .on_drop(cx.listener(move |this, dragged: &DraggedModalVar, _, cx| {
                            if dragged.var_id != drop_id {
                                this.reorder_variable(&dragged.var_id, &drop_id, cx);
                            }
                        }))
                        .child(row),
                );
            }
            scroll.into_any_element()
        };

        card = card.child(header_row).child(list);

        div()
            .id("variables-modal-backdrop")
            .key_context("VariablesModal")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.flush_inputs(cx);
                this.close(cx);
            }))
            .child(card)
    }
}
