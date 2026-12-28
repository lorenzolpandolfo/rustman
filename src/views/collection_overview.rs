use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Point, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::key_value_row::KeyValueRow;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::auth::{AuthConfig, AuthKind};
use crate::models::collection::CollectionNode;
use crate::models::script::ScriptConfig;
use crate::models::variable::Variable;
use crate::services::markdown::{self, InlineSpan, MarkdownBlock};
use crate::state::collections::CollectionsState;
use crate::views::text_input::{CodeMode, TextInputEvent, TextInputView};

#[derive(Debug, Clone)]
pub enum CollectionOverviewEvent {
    Modified(String),
}

impl EventEmitter<CollectionOverviewEvent> for CollectionOverviewView {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverviewSection {
    Docs,
    Variables,
    Scripts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverviewMode {
    Split,
    Preview,
    Edit,
}

#[derive(Clone)]
struct DraggedOverviewVar {
    collection_id: String,
    var_id: String,
    label: SharedString,
    position: Point<Pixels>,
}

impl DraggedOverviewVar {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedOverviewVar {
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

fn count_nodes(nodes: &[CollectionNode]) -> (usize, usize) {
    let mut folders = 0;
    let mut requests = 0;
    for node in nodes {
        match node {
            CollectionNode::Folder(folder) => {
                folders += 1;
                let (sub_f, sub_r) = count_nodes(&folder.items);
                folders += sub_f;
                requests += sub_r;
            }
            CollectionNode::Request(_) => {
                requests += 1;
            }
        }
    }
    (folders, requests)
}

fn render_inline_spans(spans: &[InlineSpan]) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().items_baseline().gap(px(0.0));
    for span in spans {
        match span {
            InlineSpan::Text(text) => {
                row = row.child(div().text_color(theme::text_primary()).child(text.clone()));
            }
            InlineSpan::Bold(text) => {
                row = row.child(
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child(text.clone()),
                );
            }
            InlineSpan::Italic(text) => {
                row = row.child(
                    div()
                        .italic()
                        .text_color(theme::text_primary())
                        .child(text.clone()),
                );
            }
            InlineSpan::Code(text) => {
                row = row.child(
                    div()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(theme::bg_elevated())
                        .font_family(theme::mono_font())
                        .text_xs()
                        .text_color(theme::accent_primary())
                        .child(text.clone()),
                );
            }
        }
    }
    row.into_any_element()
}

fn render_markdown_preview(text: &str) -> AnyElement {
    if text.trim().is_empty() {
        return div()
            .p(px(20.0))
            .text_sm()
            .text_color(theme::text_muted())
            .child("No overview yet. Switch to Edit or Split to write Markdown documentation for this collection.")
            .into_any_element();
    }

    let blocks = markdown::parse_markdown(text);
    let mut doc = div()
        .id("overview-markdown-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(20.0));

    for block in blocks {
        let el = match block {
            MarkdownBlock::Heading { level, spans } => {
                let mut h = div().font_weight(gpui::FontWeight::BOLD).pb(px(4.0));
                h = match level {
                    1 => h
                        .text_xl()
                        .border_b_1()
                        .border_color(theme::border_default()),
                    2 => h.text_lg(),
                    _ => h.text_base(),
                };
                h.child(render_inline_spans(&spans)).into_any_element()
            }
            MarkdownBlock::Paragraph(spans) => div()
                .text_sm()
                .line_height(px(22.0))
                .child(render_inline_spans(&spans))
                .into_any_element(),
            MarkdownBlock::BulletItem(spans) => div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(8.0))
                .pl(px(8.0))
                .text_sm()
                .child(div().text_color(theme::accent_primary()).child("•"))
                .child(div().flex_1().min_w_0().child(render_inline_spans(&spans)))
                .into_any_element(),
            MarkdownBlock::NumberedItem { number, spans } => div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(8.0))
                .pl(px(8.0))
                .text_sm()
                .child(
                    div()
                        .text_color(theme::accent_primary())
                        .child(format!("{number}.")),
                )
                .child(div().flex_1().min_w_0().child(render_inline_spans(&spans)))
                .into_any_element(),
            MarkdownBlock::CodeBlock { lang, code } => {
                let mut block_el = div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .bg(theme::bg_input())
                    .border_1()
                    .border_color(theme::border_default())
                    .font_family(theme::mono_font())
                    .text_xs();
                if !lang.is_empty() {
                    block_el = block_el.child(div().text_color(theme::text_muted()).child(lang));
                }
                block_el
                    .child(div().text_color(theme::text_primary()).child(code))
                    .into_any_element()
            }
            MarkdownBlock::Blockquote(spans) => div()
                .pl(px(12.0))
                .py(px(4.0))
                .border_l_2()
                .border_color(theme::accent_primary())
                .bg(theme::bg_surface())
                .rounded_r(px(6.0))
                .text_sm()
                .child(render_inline_spans(&spans))
                .into_any_element(),
            MarkdownBlock::Divider => div()
                .h(px(1.0))
                .w_full()
                .my(px(4.0))
                .bg(theme::border_default())
                .into_any_element(),
        };
        doc = doc.child(el);
    }

    doc.into_any_element()
}

pub struct CollectionOverviewView {
    collections_state: Entity<CollectionsState>,
    collection_id: String,
    section: OverviewSection,
    mode: OverviewMode,
    editor: Entity<TextInputView>,
    bearer_input: Entity<TextInputView>,
    pre_script_input: Entity<TextInputView>,
    post_script_input: Entity<TextInputView>,
    pending_focus: Option<FocusHandle>,
    var_rows: HashMap<String, VarRowInputs>,
    _subscriptions: Vec<Subscription>,
}

impl CollectionOverviewView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        collection_id: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let (initial_desc, initial_token, initial_scripts) = collections_state
            .read(cx)
            .collection(&collection_id)
            .map(|c| {
                let tok = match &c.auth {
                    AuthConfig::Bearer { token } => token.clone(),
                    _ => String::new(),
                };
                (c.description.clone(), tok, c.scripts.clone())
            })
            .unwrap_or_default();

        let editor = cx.new(|cx| {
            let mut input = TextInputView::new_code(
                "# Collection Overview\n\nWrite Markdown notes, auth instructions, or links...",
                CodeMode::Plain,
                cx,
            );
            if !initial_desc.is_empty() {
                input.set_text(initial_desc, cx);
            }
            input
        });

        let bearer_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Collection Bearer token or {{token}}", cx);
            input.enable_monospace(cx);
            if !initial_token.is_empty() {
                input.set_text(initial_token, cx);
            }
            input
        });

        let pre_script_input = cx.new(|cx| {
            let mut input = TextInputView::new_code(
                "Collection pre-request JavaScript (runs before every request)",
                CodeMode::JavaScript,
                cx,
            );
            if !initial_scripts.pre_request.is_empty() {
                input.set_text(initial_scripts.pre_request, cx);
            }
            input
        });

        let post_script_input = cx.new(|cx| {
            let mut input = TextInputView::new_code(
                "Collection post-response JavaScript (runs after every request)",
                CodeMode::JavaScript,
                cx,
            );
            if !initial_scripts.post_response.is_empty() {
                input.set_text(initial_scripts.post_response, cx);
            }
            input
        });

        let col_obs = cx.observe(&collections_state, |this, cols, cx| {
            let snapshot = cols.read(cx).collection(&this.collection_id).map(|col| {
                let bearer = match &col.auth {
                    AuthConfig::Bearer { token } => Some(token.clone()),
                    _ => None,
                };
                (col.description.clone(), bearer, col.scripts.clone())
            });
            if let Some((desc, bearer, scripts)) = snapshot {
                if this.editor.read(cx).text() != desc {
                    this.editor.update(cx, |input, cx| input.set_text(desc, cx));
                }
                if let Some(token) = bearer
                    && this.bearer_input.read(cx).text() != token.as_str()
                {
                    this.bearer_input
                        .update(cx, |input, cx| input.set_text(token, cx));
                }
                if this.pre_script_input.read(cx).text() != scripts.pre_request {
                    this.pre_script_input
                        .update(cx, |input, cx| input.set_text(scripts.pre_request, cx));
                }
                if this.post_script_input.read(cx).text() != scripts.post_response {
                    this.post_script_input
                        .update(cx, |input, cx| input.set_text(scripts.post_response, cx));
                }
            }
            this.sync_var_rows(cx);
            cx.notify();
        });

        let editor_sub = cx.subscribe(&editor, |this, _, event, cx| {
            if let TextInputEvent::Changed(text) = event {
                let text = text.clone();
                let col_id = this.collection_id.clone();
                this.collections_state.update(cx, |cols, cx| {
                    cols.update_collection_description(&col_id, text, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id));
            }
        });

        let bearer_sub = cx.subscribe(&bearer_input, |this, _, event, cx| {
            if let TextInputEvent::Changed(token) = event {
                let token = token.clone();
                let col_id = this.collection_id.clone();
                this.collections_state.update(cx, |cols, cx| {
                    cols.set_collection_auth(&col_id, AuthConfig::Bearer { token }, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id));
            }
        });

        let pre_sub = cx.subscribe(&pre_script_input, |this, _, event, cx| {
            if let TextInputEvent::Changed(pre) = event {
                let col_id = this.collection_id.clone();
                let post = this.post_script_input.read(cx).text().to_string();
                let scripts = ScriptConfig {
                    pre_request: pre.clone(),
                    post_response: post,
                };
                this.collections_state.update(cx, |cols, cx| {
                    cols.set_collection_scripts(&col_id, scripts, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id));
            }
        });

        let post_sub = cx.subscribe(&post_script_input, |this, _, event, cx| {
            if let TextInputEvent::Changed(post) = event {
                let col_id = this.collection_id.clone();
                let pre = this.pre_script_input.read(cx).text().to_string();
                let scripts = ScriptConfig {
                    pre_request: pre,
                    post_response: post.clone(),
                };
                this.collections_state.update(cx, |cols, cx| {
                    cols.set_collection_scripts(&col_id, scripts, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id));
            }
        });

        let mut view = Self {
            collections_state,
            collection_id,
            section: OverviewSection::Docs,
            mode: OverviewMode::Split,
            editor,
            bearer_input,
            pre_script_input,
            post_script_input,
            pending_focus: None,
            var_rows: HashMap::new(),
            _subscriptions: vec![col_obs, editor_sub, bearer_sub, pre_sub, post_sub],
        };
        view.sync_var_rows(cx);
        view
    }

    fn sync_var_rows(&mut self, cx: &mut Context<Self>) {
        let vars = self
            .collections_state
            .read(cx)
            .collection_variables(&self.collection_id);
        let active_ids: HashSet<String> = vars.iter().map(|v| v.id.clone()).collect();
        self.var_rows.retain(|id, _| active_ids.contains(id));

        for var in vars {
            if let Some(row) = self.var_rows.get(&var.id) {
                if row.key_input.read(cx).text() != var.key {
                    row.key_input
                        .update(cx, |input, cx| input.set_text(var.key.clone(), cx));
                }
                if row.value_input.read(cx).text() != var.value {
                    row.value_input
                        .update(cx, |input, cx| input.set_text(var.value.clone(), cx));
                }
            } else {
                let row = self.create_var_row_inputs(&var, cx);
                self.var_rows.insert(var.id, row);
            }
        }
    }

    fn focus_adjacent_var_field(
        &mut self,
        var_id: &str,
        is_value: bool,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let ordered_ids: Vec<String> = self
            .collections_state
            .read(cx)
            .collection_variables(&self.collection_id)
            .into_iter()
            .map(|v| v.id)
            .collect();
        let Some(pos) = ordered_ids.iter().position(|id| id == var_id) else {
            return;
        };
        let target = match (is_value, forward) {
            (false, true) => self
                .var_rows
                .get(var_id)
                .map(|r| r.value_input.read(cx).focus_handle(cx)),
            (true, false) => self
                .var_rows
                .get(var_id)
                .map(|r| r.key_input.read(cx).focus_handle(cx)),
            (true, true) => ordered_ids
                .get(pos + 1)
                .and_then(|next_id| self.var_rows.get(next_id).map(|r| r.key_input.read(cx).focus_handle(cx))),
            (false, false) => pos
                .checked_sub(1)
                .and_then(|prev_idx| ordered_ids.get(prev_idx))
                .and_then(|prev_id| self.var_rows.get(prev_id).map(|r| r.value_input.read(cx).focus_handle(cx))),
        };
        if let Some(handle) = target {
            self.pending_focus = Some(handle);
            cx.notify();
        }
    }

    fn create_var_row_inputs(&self, var: &Variable, cx: &mut Context<Self>) -> VarRowInputs {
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

        let col_id_k = self.collection_id.clone();
        let var_id_k = var.id.clone();
        let key_sub = cx.subscribe(&key_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                this.collections_state.update(cx, |cols, cx| {
                    cols.update_collection_variable_key(&col_id_k, &var_id_k, value, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id_k.clone()));
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_var_field(&var_id_k, false, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_var_field(&var_id_k, false, false, cx);
            }
            _ => {}
        });

        let col_id_v = self.collection_id.clone();
        let var_id_v = var.id.clone();
        let val_sub = cx.subscribe(&value_input, move |this, _, event, cx| match event {
            TextInputEvent::Changed(value) => {
                let value = value.clone();
                this.collections_state.update(cx, |cols, cx| {
                    cols.update_collection_variable_value(&col_id_v, &var_id_v, value, cx);
                });
                cx.emit(CollectionOverviewEvent::Modified(col_id_v.clone()));
            }
            TextInputEvent::TabNext => {
                this.focus_adjacent_var_field(&var_id_v, true, true, cx);
            }
            TextInputEvent::TabPrev => {
                this.focus_adjacent_var_field(&var_id_v, true, false, cx);
            }
            _ => {}
        });

        VarRowInputs {
            key_input,
            value_input,
            _subscriptions: vec![key_sub, val_sub],
        }
    }

    pub fn set_collection(&mut self, collection_id: String, cx: &mut Context<Self>) {
        if self.collection_id == collection_id {
            return;
        }
        self.collection_id = collection_id;
        let (desc, tok, scripts) = self
            .collections_state
            .read(cx)
            .collection(&self.collection_id)
            .map(|c| {
                let tok = match &c.auth {
                    AuthConfig::Bearer { token } => token.clone(),
                    _ => String::new(),
                };
                (c.description.clone(), tok, c.scripts.clone())
            })
            .unwrap_or_default();
        self.editor.update(cx, |input, cx| input.set_text(desc, cx));
        self.bearer_input
            .update(cx, |input, cx| input.set_text(tok, cx));
        self.pre_script_input
            .update(cx, |input, cx| input.set_text(scripts.pre_request, cx));
        self.post_script_input
            .update(cx, |input, cx| input.set_text(scripts.post_response, cx));
        self.var_rows.clear();
        self.sync_var_rows(cx);
        cx.notify();
    }

    pub fn collection_id(&self) -> &str {
        &self.collection_id
    }

    fn add_variable(&mut self, cx: &mut Context<Self>) {
        let col_id = self.collection_id.clone();
        let new_id = self
            .collections_state
            .update(cx, |cols, cx| cols.add_collection_variable(&col_id, cx));
        if let Some(var_id) = new_id {
            self.sync_var_rows(cx);
            self.pending_focus = self
                .var_rows
                .get(&var_id)
                .map(|r| r.key_input.read(cx).focus_handle(cx));
        }
        cx.emit(CollectionOverviewEvent::Modified(col_id));
        cx.notify();
    }

    #[cfg(test)]
    pub fn show_variables_section_for_test(&mut self, cx: &mut Context<Self>) {
        self.section = OverviewSection::Variables;
        cx.notify();
    }

    #[cfg(test)]
    pub fn add_variable_for_test(&mut self, cx: &mut Context<Self>) {
        self.add_variable(cx);
    }

    #[cfg(test)]
    pub fn var_row_key_focus_handle(&self, id: &str, cx: &gpui::App) -> Option<FocusHandle> {
        self.var_rows
            .get(id)
            .map(|r| r.key_input.read(cx).focus_handle(cx))
    }

    fn mode_pill(
        &self,
        id: &'static str,
        label: &'static str,
        target: OverviewMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_active = self.mode == target;
        div()
            .id(SharedString::from(id))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .text_xs()
            .bg(if is_active {
                theme::bg_elevated()
            } else {
                theme::bg_surface()
            })
            .border_1()
            .border_color(if is_active {
                theme::accent_primary()
            } else {
                theme::border_default()
            })
            .text_color(if is_active {
                theme::text_primary()
            } else {
                theme::text_muted()
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mode = target;
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn render_variables_section(&self, vars: &[Variable], cx: &mut Context<Self>) -> AnyElement {
        let header_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(10.0))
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
                    .id("col-vars-add-btn")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_color(theme::text_primary())
                    .hover(|s| s.border_color(theme::accent_primary()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.add_variable(cx);
                    }))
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
                .child("No collection variables yet. Use {{variable}} in requests and scripts.")
                .into_any_element()
        } else {
            let mut scroll = div()
                .id("col-vars-list-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(16.0));

            for var in vars {
                let Some(inputs) = self.var_rows.get(&var.id) else {
                    continue;
                };
                let col_toggle = self.collection_id.clone();
                let col_remove = self.collection_id.clone();
                let col_drop = self.collection_id.clone();
                let toggle_id = var.id.clone();
                let remove_id = var.id.clone();
                let drop_id = var.id.clone();
                let view_toggle = cx.entity().clone();
                let view_remove = cx.entity().clone();
                let label = if var.key.trim().is_empty() {
                    "(unnamed)".to_string()
                } else {
                    format!("{{{{{}}}}}", var.key)
                };
                let drag_data = DraggedOverviewVar {
                    collection_id: self.collection_id.clone(),
                    var_id: var.id.clone(),
                    label: label.into(),
                    position: Point::default(),
                };
                let handle = div()
                    .id(SharedString::from(format!("col-var-ov-drag-{}", var.id)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(16.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .cursor_grab()
                    .on_drag(drag_data, |info: &DraggedOverviewVar, pos, _, cx| {
                        cx.new(|_| info.clone().positioned(pos))
                    })
                    .child(icon(IconName::GripVertical, 12.0, theme::gutter_text()));

                let row = KeyValueRow::new(
                    SharedString::from(format!("col-var-row-{}", var.id)),
                    var.enabled,
                    inputs.key_input.clone().into_any_element(),
                    inputs.value_input.clone().into_any_element(),
                )
                .leading(handle.into_any_element())
                .on_toggle(move |_, _, cx| {
                    let cid = col_toggle.clone();
                    let vid = toggle_id.clone();
                    view_toggle.update(cx, |this, cx| {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.toggle_collection_variable(&cid, &vid, cx);
                        });
                        cx.emit(CollectionOverviewEvent::Modified(cid));
                    });
                })
                .on_remove(move |_, _, cx| {
                    let cid = col_remove.clone();
                    let vid = remove_id.clone();
                    view_remove.update(cx, |this, cx| {
                        this.collections_state.update(cx, |cols, cx| {
                            cols.remove_collection_variable(&cid, &vid, cx);
                        });
                        cx.emit(CollectionOverviewEvent::Modified(cid));
                    });
                });

                scroll = scroll.child(
                    div()
                        .rounded(px(6.0))
                        .drag_over::<DraggedOverviewVar>(|s, _, _, _| {
                            s.border_t_2().border_color(theme::accent_primary())
                        })
                        .on_drop(cx.listener(move |this, dragged: &DraggedOverviewVar, _, cx| {
                            if dragged.collection_id == col_drop && dragged.var_id != drop_id {
                                this.collections_state.update(cx, |cols, cx| {
                                    cols.reorder_collection_variable(
                                        &col_drop,
                                        &dragged.var_id,
                                        &drop_id,
                                        cx,
                                    );
                                });
                                cx.emit(CollectionOverviewEvent::Modified(col_drop.clone()));
                            }
                        }))
                        .child(row),
                );
            }
            scroll.into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header_row)
            .child(list)
            .into_any_element()
    }
}

impl Render for CollectionOverviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(handle) = self.pending_focus.take() {
            window.focus(&handle, cx);
        }
        let Some(col) = self
            .collections_state
            .read(cx)
            .collection(&self.collection_id)
            .cloned()
        else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Collection not found.")
                .into_any_element();
        };

        let (folders, requests) = count_nodes(&col.items);
        let mut header_right = div().flex().flex_row().items_center().gap(px(6.0));
        if self.section == OverviewSection::Docs {
            header_right = header_right
                .child(self.mode_pill("ov-preview", "Preview", OverviewMode::Preview, cx))
                .child(self.mode_pill("ov-split", "Split", OverviewMode::Split, cx))
                .child(self.mode_pill("ov-edit", "Edit", OverviewMode::Edit, cx));
        }

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(20.0))
            .py(px(14.0))
            .bg(theme::bg_surface())
            .border_b_1()
            .border_color(theme::border_default())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(icon(IconName::BookOpen, 16.0, theme::accent_primary()))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::text_primary())
                                    .child(col.name.clone()),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(theme::active_field_bg())
                                    .text_xs()
                                    .text_color(theme::accent_primary())
                                    .child("Collection"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(format!("{folders} folders  ·  {requests} requests")),
                    ),
            )
            .child(header_right);

        let vars_label = if col.variables.is_empty() {
            "Variables".into()
        } else {
            format!("Variables ({})", col.variables.len()).into()
        };
        let scripts_label = if col.scripts.is_empty() {
            "Scripts".into()
        } else {
            "Scripts •".into()
        };
        let active_idx = match self.section {
            OverviewSection::Docs => 0,
            OverviewSection::Variables => 1,
            OverviewSection::Scripts => 2,
        };
        let view = cx.entity().clone();
        let section_tabs = TabBar::new(
            vec!["Overview".into(), vars_label, scripts_label],
            active_idx,
        )
        .on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| {
                this.section = match idx {
                    0 => OverviewSection::Docs,
                    1 => OverviewSection::Variables,
                    _ => OverviewSection::Scripts,
                };
                cx.notify();
            });
        });

        let body = match self.section {
            OverviewSection::Variables => self.render_variables_section(&col.variables, cx),
            OverviewSection::Scripts => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(px(12.0))
                .p(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .child("PRE-REQUEST SCRIPT (JavaScript)"),
                        )
                        .child(self.pre_script_input.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .child("POST-RESPONSE / TESTS SCRIPT (JavaScript)"),
                        )
                        .child(self.post_script_input.clone()),
                )
                .into_any_element(),
            OverviewSection::Docs => match self.mode {
                OverviewMode::Preview => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(render_markdown_preview(&col.description))
                    .into_any_element(),
                OverviewMode::Edit => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p(px(14.0))
                    .child(self.editor.clone())
                    .into_any_element(),
                OverviewMode::Split => div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .p(px(12.0))
                            .border_r_1()
                            .border_color(theme::border_default())
                            .child(self.editor.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(render_markdown_preview(&col.description)),
                    )
                    .into_any_element(),
            },
        };

        let auth_kind = col.auth.kind();
        let mut auth_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(20.0))
            .py(px(8.0))
            .bg(theme::bg_surface())
            .border_b_1()
            .border_color(theme::border_default())
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child("Auth:"),
            )
            .child(
                div()
                    .id("col-auth-none")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_xs()
                    .border_1()
                    .border_color(if auth_kind != AuthKind::Bearer {
                        theme::accent_primary()
                    } else {
                        theme::border_default()
                    })
                    .bg(theme::bg_elevated())
                    .text_color(theme::text_primary())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let col_id = this.collection_id.clone();
                        this.collections_state.update(cx, |cols, cx| {
                            cols.set_collection_auth(&col_id, AuthConfig::None, cx)
                        });
                        cx.emit(CollectionOverviewEvent::Modified(col_id));
                    }))
                    .child("No Auth"),
            )
            .child(
                div()
                    .id("col-auth-bearer")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_xs()
                    .border_1()
                    .border_color(if auth_kind == AuthKind::Bearer {
                        theme::accent_primary()
                    } else {
                        theme::border_default()
                    })
                    .bg(theme::bg_elevated())
                    .text_color(theme::text_primary())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let col_id = this.collection_id.clone();
                        let token = this.bearer_input.read(cx).text().to_string();
                        this.collections_state.update(cx, |cols, cx| {
                            cols.set_collection_auth(&col_id, AuthConfig::Bearer { token }, cx);
                        });
                        cx.emit(CollectionOverviewEvent::Modified(col_id));
                    }))
                    .child("Bearer Token"),
            );
        if auth_kind == AuthKind::Bearer {
            auth_bar = auth_bar.child(div().flex_1().min_w_0().child(self.bearer_input.clone()));
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(section_tabs)
            .child(auth_bar)
            .child(body)
            .into_any_element()
    }
}
