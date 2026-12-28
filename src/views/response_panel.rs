use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Render, ShapedLine,
    SharedString, Style, Subscription, Task, TextAlign, TextRun, Window, actions, div, fill,
    point, prelude::*, px, relative, rgba, size,
};

use crate::components::icons::{IconName, icon};
use crate::components::status_badge::StatusBadge;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::http::HttpResponseData;
use crate::models::script::ScriptRunReport;
use crate::services::code_editor::{self, JsonStructure, VisibleFoldLine};
use crate::state::request::RequestState;
use crate::views::text_input::{TextInputEvent, TextInputView};

actions!(
    response_panel,
    [
        OpenResponseFind,
        CloseResponseFind,
        CopyResponseSelection,
        SelectAllResponse
    ]
);

pub fn register_response_key_bindings(cx: &mut App) {
    let mut bindings = vec![KeyBinding::new(
        "escape",
        CloseResponseFind,
        Some("ResponsePanel"),
    )];
    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-f", OpenResponseFind, Some("ResponsePanel")),
        KeyBinding::new("cmd-c", CopyResponseSelection, Some("ResponsePanel")),
        KeyBinding::new("cmd-a", SelectAllResponse, Some("ResponsePanel")),
    ]);
    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-f", OpenResponseFind, Some("ResponsePanel")),
        KeyBinding::new("ctrl-c", CopyResponseSelection, Some("ResponsePanel")),
        KeyBinding::new("ctrl-a", SelectAllResponse, Some("ResponsePanel")),
    ]);
    cx.bind_keys(bindings);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseContextMenuRequest {
    pub position: Point<Pixels>,
    pub copy_value: Option<String>,
    pub copy_object: Option<String>,
    pub copy_key: Option<String>,
    pub copy_selection: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ResponsePanelEvent {
    OpenValueContextMenu(ResponseContextMenuRequest),
}

const RESPONSE_FONT_SIZE_PX: f32 = 13.5;
const RESPONSE_LINE_HEIGHT_PX: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseTab {
    Body,
    Headers,
    TestsAndConsole,
}

struct PaintedResponseLine {
    line_idx: usize,
    start: usize,
    end: usize,
    text_width: Pixels,
    is_folded: bool,
    shaped: ShapedLine,
}

struct ResponseHit {
    byte_offset: usize,
    char_offset: Option<usize>,
    folded_pill_line: Option<usize>,
}

pub struct ResponsePanelView {
    focus_handle: FocusHandle,
    request_state: Entity<RequestState>,
    active_tab: ResponseTab,
    find_bar_open: bool,
    find_query: String,
    find_input: Option<Entity<TextInputView>>,
    find_matches: Vec<Range<usize>>,
    current_match: usize,
    cached_raw_body: String,
    cached_formatted: String,
    cached_is_json: bool,
    cached_structure: JsonStructure,
    folded_lines: HashSet<usize>,
    copied_body: bool,
    copied_body_task: Option<Task<()>>,
    copied_toast: Option<String>,
    copied_toast_task: Option<Task<()>>,
    flash_range: Option<Range<usize>>,
    flash_task: Option<Task<()>>,
    selected_range: Option<Range<usize>>,
    is_selecting: bool,
    did_drag_select: bool,
    mouse_down_pos: Point<Pixels>,
    selection_anchor: usize,
    hovered_field: Option<usize>,
    hovered_bracket: Option<usize>,
    hovered_value: Option<Range<usize>>,
    hovered_fold_line: Option<usize>,
    last_lines: Vec<PaintedResponseLine>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    _find_subscription: Option<Subscription>,
    _subscription: Subscription,
}

impl EventEmitter<ResponsePanelEvent> for ResponsePanelView {}

impl Focusable for ResponsePanelView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ResponsePanelView {
    pub fn new(request_state: Entity<RequestState>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&request_state, |this, _, cx| {
            this.sync_response_cache(cx);
            this.refresh_find_matches();
            cx.notify();
        });
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            request_state,
            active_tab: ResponseTab::Body,
            find_bar_open: false,
            find_query: String::new(),
            find_input: None,
            find_matches: Vec::new(),
            current_match: 0,
            cached_raw_body: String::new(),
            cached_formatted: String::new(),
            cached_is_json: false,
            cached_structure: JsonStructure::default(),
            folded_lines: HashSet::new(),
            copied_body: false,
            copied_body_task: None,
            copied_toast: None,
            copied_toast_task: None,
            flash_range: None,
            flash_task: None,
            selected_range: None,
            is_selecting: false,
            did_drag_select: false,
            mouse_down_pos: Point::default(),
            selection_anchor: 0,
            hovered_field: None,
            hovered_bracket: None,
            hovered_value: None,
            hovered_fold_line: None,
            last_lines: Vec::new(),
            last_bounds: None,
            last_line_height: px(RESPONSE_LINE_HEIGHT_PX),
            _find_subscription: None,
            _subscription: subscription,
        };
        view.sync_response_cache(cx);
        view
    }

    fn sync_response_cache(&mut self, cx: &App) {
        let Some(response) = self.request_state.read(cx).response() else {
            if !self.cached_raw_body.is_empty() || !self.cached_formatted.is_empty() {
                self.cached_raw_body.clear();
                self.cached_formatted.clear();
                self.cached_is_json = false;
                self.cached_structure = JsonStructure::default();
                self.folded_lines.clear();
                self.selected_range = None;
                self.clear_hover();
                self.last_lines.clear();
            }
            return;
        };
        if response.body_text == self.cached_raw_body {
            return;
        }
        let formatted = response.formatted_body();
        let is_json = serde_json::from_str::<serde_json::Value>(&response.body_text).is_ok();
        let structure = if is_json {
            code_editor::analyze_json_structure(&formatted)
        } else {
            JsonStructure::default()
        };
        self.cached_raw_body = response.body_text.clone();
        self.cached_formatted = formatted;
        self.cached_is_json = is_json;
        self.cached_structure = structure;
        self.folded_lines.clear();
        self.selected_range = None;
        self.clear_hover();
        self.last_lines.clear();
    }

    fn clear_hover(&mut self) {
        self.hovered_field = None;
        self.hovered_bracket = None;
        self.hovered_value = None;
        self.hovered_fold_line = None;
    }

    fn visible_lines(&self) -> Vec<VisibleFoldLine> {
        if self.cached_is_json {
            code_editor::compute_visible_lines(
                &self.cached_formatted,
                &self.cached_structure.brackets,
                &self.folded_lines,
            )
        } else {
            code_editor::compute_visible_lines(&self.cached_formatted, &[], &HashSet::new())
        }
    }

    fn has_foldable_blocks(&self) -> bool {
        self.cached_is_json
            && self
                .cached_structure
                .brackets
                .iter()
                .any(|b| b.close_line > b.open_line)
    }

    fn has_collapsed_blocks(&self) -> bool {
        !self.folded_lines.is_empty()
    }

    fn toggle_fold_line(&mut self, line_idx: usize, cx: &mut Context<Self>) {
        if !self.folded_lines.remove(&line_idx) {
            self.folded_lines.insert(line_idx);
        }
        self.clear_hover();
        cx.notify();
    }

    fn toggle_collapse_all(&mut self, cx: &mut Context<Self>) {
        if self.has_collapsed_blocks() {
            self.folded_lines.clear();
        } else {
            for pair in &self.cached_structure.brackets {
                if pair.close_line > pair.open_line && pair.open_line > 0 {
                    self.folded_lines.insert(pair.open_line);
                }
            }
            if self.folded_lines.is_empty() {
                for pair in &self.cached_structure.brackets {
                    if pair.close_line > pair.open_line {
                        self.folded_lines.insert(pair.open_line);
                    }
                }
            }
        }
        self.clear_hover();
        cx.notify();
    }

    pub fn notify_copied(&mut self, label: impl Into<String>, cx: &mut Context<Self>) {
        self.copied_toast = Some(label.into());
        self.copied_toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            this.update(cx, |view, cx| {
                view.copied_toast = None;
                view.copied_toast_task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn mark_body_copied(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_body = true;
        self.copied_body_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1800))
                .await;
            this.update(cx, |view, cx| {
                view.copied_body = false;
                view.copied_body_task = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn flash_copied_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.flash_range = Some(range);
        self.flash_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(420))
                .await;
            this.update(cx, |view, cx| {
                view.flash_range = None;
                view.flash_task = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn ensure_find_input(&mut self, cx: &mut Context<Self>) {
        if self.find_input.is_some() {
            return;
        }
        let find_input = cx.new(|cx| TextInputView::new_compact("Find in response", cx));
        let sub = cx.subscribe(&find_input, |this, _, event, cx| match event {
            TextInputEvent::Changed(query) => {
                this.find_query = query.clone();
                this.current_match = 0;
                this.refresh_find_matches();
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                this.find_next(cx);
            }
            _ => {}
        });
        self.find_input = Some(find_input);
        self._find_subscription = Some(sub);
    }

    fn refresh_find_matches(&mut self) {
        if self.cached_formatted.is_empty() || self.find_query.is_empty() {
            self.find_matches.clear();
            self.current_match = 0;
            return;
        }
        self.find_matches =
            code_editor::find_all_matches(&self.cached_formatted, &self.find_query);
        if self.find_matches.is_empty() || self.current_match >= self.find_matches.len() {
            self.current_match = 0;
        }
    }

    fn open_find(&mut self, _: &OpenResponseFind, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_find_input(cx);
        self.find_bar_open = true;
        if self.request_state.read(cx).response().is_some() {
            self.active_tab = ResponseTab::Body;
        }
        self.refresh_find_matches();
        if let Some(find_input) = &self.find_input {
            find_input.update(cx, |input, cx| {
                input.select_all_text(window, cx);
            });
            find_input.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn close_find(&mut self, _: &CloseResponseFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_bar_open {
            self.find_bar_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn copy_selection_action(
        &mut self,
        _: &CopyResponseSelection,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cached_formatted.is_empty() {
            return;
        }
        if let Some(range) = self.selected_range.clone()
            && !range.is_empty()
        {
            let start = range.start.min(self.cached_formatted.len());
            let end = range.end.min(self.cached_formatted.len()).max(start);
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.cached_formatted[start..end].to_string(),
            ));
            self.notify_copied("Copied selection", cx);
        } else {
            let text = self.cached_formatted.clone();
            self.mark_body_copied(text, cx);
        }
    }

    fn select_all_action(
        &mut self,
        _: &SelectAllResponse,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cached_formatted.is_empty() {
            return;
        }
        self.selected_range = Some(0..self.cached_formatted.len());
        cx.notify();
    }

    fn find_next(&mut self, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        self.current_match = (self.current_match + 1) % self.find_matches.len();
        cx.notify();
    }

    fn find_prev(&mut self, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        if self.current_match == 0 {
            self.current_match = self.find_matches.len() - 1;
        } else {
            self.current_match -= 1;
        }
        cx.notify();
    }

    fn hit_test_position(&self, position: Point<Pixels>) -> ResponseHit {
        let Some(bounds) = self.last_bounds else {
            return ResponseHit {
                byte_offset: 0,
                char_offset: None,
                folded_pill_line: None,
            };
        };
        if self.last_lines.is_empty() || self.cached_formatted.is_empty() {
            return ResponseHit {
                byte_offset: 0,
                char_offset: None,
                folded_pill_line: None,
            };
        }
        if position.y < bounds.top() {
            return ResponseHit {
                byte_offset: 0,
                char_offset: None,
                folded_pill_line: None,
            };
        }
        let line_height = self.last_line_height;
        let visual_idx = if line_height > px(0.0) {
            ((position.y - bounds.top()) / line_height).floor().max(0.0) as usize
        } else {
            0
        };
        if visual_idx >= self.last_lines.len() {
            return ResponseHit {
                byte_offset: self.cached_formatted.len(),
                char_offset: None,
                folded_pill_line: None,
            };
        }
        let line = &self.last_lines[visual_idx];
        let x = position.x - bounds.left();
        if line.is_folded && x > line.text_width && x <= line.shaped.width {
            return ResponseHit {
                byte_offset: line.end,
                char_offset: None,
                folded_pill_line: Some(line.line_idx),
            };
        }
        if x < px(0.0) {
            return ResponseHit {
                byte_offset: line.start,
                char_offset: None,
                folded_pill_line: None,
            };
        }
        let line_len = line.end - line.start;
        if x > line.text_width {
            return ResponseHit {
                byte_offset: line.end,
                char_offset: None,
                folded_pill_line: None,
            };
        }
        let mut local = line.shaped.closest_index_for_x(x).min(line_len);
        let slice = &self.cached_formatted[line.start..line.end];
        if local > 0 && x < line.shaped.x_for_index(local) {
            local = slice[..local]
                .char_indices()
                .next_back()
                .map(|(idx, _)| idx)
                .unwrap_or(0);
        }
        let byte_offset = line.start + local;
        let char_offset = if byte_offset < line.end {
            Some(byte_offset)
        } else {
            None
        };
        ResponseHit {
            byte_offset,
            char_offset,
            folded_pill_line: None,
        }
    }

    fn build_context_menu_for_offset(
        &self,
        char_offset: Option<usize>,
        position: Point<Pixels>,
    ) -> Option<ResponseContextMenuRequest> {
        let sel = self.selected_range.as_ref().filter(|r| !r.is_empty());
        let copy = if self.cached_is_json {
            code_editor::build_json_copy_context(
                &self.cached_formatted,
                &self.cached_structure,
                char_offset,
                sel,
            )?
        } else {
            let empty = JsonStructure::default();
            code_editor::build_json_copy_context(&self.cached_formatted, &empty, None, sel)?
        };
        Some(ResponseContextMenuRequest {
            position,
            copy_value: copy.copy_value,
            copy_object: copy.copy_object,
            copy_key: copy.copy_key,
            copy_selection: copy.copy_selection,
        })
    }

    fn perform_click_copy(&mut self, char_offset: usize, cx: &mut Context<Self>) -> bool {
        if !self.cached_is_json {
            return false;
        }
        if let Some((_, field)) = self.cached_structure.field_at_key(char_offset) {
            let text = code_editor::format_json_copy_value(
                &self.cached_formatted,
                field.value_range.clone(),
                field.value_kind,
            );
            let flash = field.key_range.start..field.value_range.end;
            let label = format!("Copied \"{}\"", field.key_name);
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.flash_copied_range(flash, cx);
            self.notify_copied(label, cx);
            return true;
        }
        if let Some(val) = self.cached_structure.value_at(char_offset) {
            let text = code_editor::format_json_copy_value(
                &self.cached_formatted,
                val.range.clone(),
                val.kind,
            );
            let flash = val.range.clone();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.flash_copied_range(flash, cx);
            self.notify_copied("Copied value", cx);
            return true;
        }
        false
    }

    fn on_body_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let hit = self.hit_test_position(event.position);
        self.is_selecting = true;
        self.did_drag_select = false;
        self.mouse_down_pos = event.position;
        self.selection_anchor = hit.byte_offset;
        if event.click_count == 2 {
            let range = code_editor::word_range_at(&self.cached_formatted, hit.byte_offset);
            self.selected_range = Some(range);
            self.did_drag_select = true;
            cx.notify();
        } else if event.click_count >= 3 {
            let (start, end) = code_editor::line_bounds_at(&self.cached_formatted, hit.byte_offset);
            self.selected_range = Some(start..end);
            self.did_drag_select = true;
            cx.notify();
        } else if event.modifiers.shift {
            let anchor = self
                .selected_range
                .as_ref()
                .map(|r| r.start)
                .unwrap_or(hit.byte_offset);
            let s = anchor.min(hit.byte_offset);
            let e = anchor.max(hit.byte_offset);
            self.selected_range = Some(s..e);
            self.did_drag_select = true;
            cx.notify();
        }
    }

    fn on_body_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hit = self.hit_test_position(event.position);
        if self.is_selecting {
            let dx = f32::from(event.position.x - self.mouse_down_pos.x).abs();
            let dy = f32::from(event.position.y - self.mouse_down_pos.y).abs();
            if self.did_drag_select || dx > 3.0 || dy > 3.0 || hit.byte_offset != self.selection_anchor
            {
                self.did_drag_select = true;
                let s = self.selection_anchor.min(hit.byte_offset);
                let e = self.selection_anchor.max(hit.byte_offset);
                let next = Some(s..e);
                if self.selected_range != next {
                    self.selected_range = next;
                    cx.notify();
                }
            }
            return;
        }
        let (next_field, next_bracket, next_value) = if self.cached_is_json {
            if let Some(off) = hit.char_offset {
                let field = self.cached_structure.field_at_key(off).map(|(i, _)| i);
                let bracket = self.cached_structure.bracket_at(off).map(|(i, _)| i);
                let value = if field.is_none() && bracket.is_none() {
                    self.cached_structure
                        .value_at(off)
                        .map(|v| v.range.clone())
                } else {
                    None
                };
                (field, bracket, value)
            } else {
                (None, None, None)
            }
        } else {
            (None, None, None)
        };
        let next_fold = hit.folded_pill_line;
        if self.hovered_field != next_field
            || self.hovered_bracket != next_bracket
            || self.hovered_value != next_value
            || self.hovered_fold_line != next_fold
        {
            self.hovered_field = next_field;
            self.hovered_bracket = next_bracket;
            self.hovered_value = next_value;
            self.hovered_fold_line = next_fold;
            cx.notify();
        }
    }

    fn on_body_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        let was_drag = self.did_drag_select;
        self.is_selecting = false;
        self.did_drag_select = false;
        if was_drag {
            return;
        }
        if self.selected_range.take().is_some() {
            cx.notify();
        }
        let hit = self.hit_test_position(event.position);
        if let Some(line_idx) = hit.folded_pill_line {
            self.toggle_fold_line(line_idx, cx);
            return;
        }
        if let Some(off) = hit.char_offset {
            self.perform_click_copy(off, cx);
        }
    }

    fn on_body_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        cx.stop_propagation();
        let hit = self.hit_test_position(event.position);
        if let Some(req) = self.build_context_menu_for_offset(hit.char_offset, event.position) {
            cx.emit(ResponsePanelEvent::OpenValueContextMenu(req));
        }
    }

    fn render_find_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let count_label = if self.find_matches.is_empty() {
            "0/0".to_string()
        } else {
            format!("{}/{}", self.current_match + 1, self.find_matches.len())
        };
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .bg(theme::bg_surface())
            .border_b_1()
            .border_color(theme::border_default());
        if let Some(find_input) = &self.find_input {
            bar = bar
                .child(div().flex_1().min_w_0().child(find_input.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .px(px(4.0))
                        .child(count_label),
                )
                .child(
                    div()
                        .id("response-find-prev")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_default())
                        .on_click(cx.listener(|this, _, _, cx| this.find_prev(cx)))
                        .child(icon(IconName::ChevronUp, 12.0, theme::text_muted())),
                )
                .child(
                    div()
                        .id("response-find-next")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_default())
                        .on_click(cx.listener(|this, _, _, cx| this.find_next(cx)))
                        .child(icon(IconName::ChevronDown, 12.0, theme::text_muted())),
                )
                .child(
                    div()
                        .id("response-find-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_find(&CloseResponseFind, window, cx);
                        }))
                        .child(icon(IconName::Close, 12.0, theme::text_muted())),
                );
        }
        bar.into_any_element()
    }

    fn set_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_tab = match index {
            0 => ResponseTab::Body,
            1 => ResponseTab::Headers,
            _ => ResponseTab::TestsAndConsole,
        };
        cx.notify();
    }

    fn tests_tab_label(report: &ScriptRunReport) -> SharedString {
        if !report.tests.is_empty() {
            format!("Tests ({}/{})", report.passed_tests(), report.tests.len()).into()
        } else if !report.logs.is_empty() || !report.errors.is_empty() {
            format!("Console ({})", report.logs.len() + report.errors.len()).into()
        } else {
            "Tests & Console".into()
        }
    }

    fn render_script_report(report: &ScriptRunReport) -> AnyElement {
        if report.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No tests or console logs yet. Add JavaScript in the Scripts tab.")
                .into_any_element();
        }

        let mut list = div()
            .id("response-scripts-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0));

        for err in &report.errors {
            list = list.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .p(px(10.0))
                    .rounded(px(5.0))
                    .bg(theme::danger_bg())
                    .border_1()
                    .border_color(theme::danger())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .child(format!("Script error: {err}")),
            );
        }

        if !report.tests.is_empty() {
            list = list.child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(format!(
                        "TESTS ({}/{})",
                        report.passed_tests(),
                        report.tests.len()
                    )),
            );
            for test in &report.tests {
                let badge_color = if test.passed {
                    theme::status_color(200)
                } else {
                    theme::danger()
                };
                let mut row = div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border_default())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(badge_color)
                                    .child(if test.passed { "PASS" } else { "FAIL" }),
                            )
                            .child(div().text_color(theme::text_primary()).child(test.name.clone())),
                    );
                if let Some(err) = &test.error {
                    row = row.child(
                        div()
                            .text_xs()
                            .text_color(theme::danger())
                            .child(err.clone()),
                    );
                }
                list = list.child(row);
            }
        }

        if !report.logs.is_empty() {
            list = list.child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(format!("CONSOLE ({})", report.logs.len())),
            );
            let mut console_box = div()
                .w_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .p(px(10.0))
                .rounded(px(5.0))
                .bg(theme::bg_input())
                .border_1()
                .border_color(theme::border_default())
                .font_family(theme::mono_font())
                .text_xs();
            for entry in &report.logs {
                let level_color = match entry.level.as_str() {
                    "error" => theme::danger(),
                    "warn" => theme::accent_postman(),
                    _ => theme::text_muted(),
                };
                console_box = console_box.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_color(level_color)
                                .flex_shrink_0()
                                .child(format!("[{}]", entry.level)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(theme::text_primary())
                                .child(entry.message.clone()),
                        ),
                );
            }
            list = list.child(console_box);
        }

        list.into_any_element()
    }

    fn render_body_lines(&self, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.visible_lines();
        let mut gutter = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pr(px(8.0))
            .mr(px(10.0))
            .border_r_1()
            .border_color(theme::border_default())
            .text_xs()
            .text_color(theme::gutter_text());

        for vline in &visible {
            let line_num_text = format!("{}", vline.line_idx + 1);
            let mut row = div()
                .h(px(RESPONSE_LINE_HEIGHT_PX))
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(3.0))
                .child(div().min_w(px(28.0)).flex().justify_end().child(line_num_text));

            if vline.fold_pair.is_some() {
                let line_idx = vline.line_idx;
                let is_folded = vline.is_folded;
                row = row.child(
                    div()
                        .id(SharedString::from(format!("resp-fold-{line_idx}")))
                        .w(px(14.0))
                        .h(px(14.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_fold_line(line_idx, cx);
                        }))
                        .child(icon(
                            if is_folded {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            },
                            11.0,
                            if is_folded {
                                theme::accent_primary()
                            } else {
                                theme::gutter_text()
                            },
                        )),
                );
            } else {
                row = row.child(div().w(px(14.0)).flex_shrink_0());
            }
            gutter = gutter.child(row);
        }

        let is_pointer = self.hovered_field.is_some()
            || self.hovered_value.is_some()
            || self.hovered_fold_line.is_some();
        let text_area = div()
            .id("response-body-interactive")
            .flex_1()
            .min_w_0()
            .cursor(if is_pointer && !self.is_selecting {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_body_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_body_right_click))
            .on_mouse_move(cx.listener(Self::on_body_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_body_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_body_mouse_up))
            .child(ResponseTextElement { view: cx.entity() });

        let scroll = div()
            .id("response-body-scroll")
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .p(px(12.0))
            .rounded_b(px(11.0))
            .bg(theme::bg_input())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .min_w_full()
                    .child(gutter)
                    .child(text_area),
            );

        if self.find_bar_open {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.render_find_bar(cx))
                .child(scroll)
                .into_any_element()
        } else {
            scroll.into_any_element()
        }
    }

    fn render_response(
        &self,
        response: &HttpResponseData,
        report: &ScriptRunReport,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_index = match self.active_tab {
            ResponseTab::Body => 0,
            ResponseTab::Headers => 1,
            ResponseTab::TestsAndConsole => 2,
        };
        let tabs = vec![
            "Body".into(),
            format!("Headers ({})", response.headers.len()).into(),
            Self::tests_tab_label(report),
        ];
        let body_to_copy = self.cached_formatted.clone();

        let mut right_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0));

        if self.active_tab == ResponseTab::Body && self.has_foldable_blocks() {
            let any_folded = self.has_collapsed_blocks();
            right_controls = right_controls.child(
                div()
                    .id("toggle-fold-response")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_xs()
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_color(theme::text_muted())
                    .hover(|s| s.text_color(theme::text_primary()).bg(theme::border_default()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_collapse_all(cx);
                    }))
                    .child(if any_folded { "Expand" } else { "Collapse" }),
            );
        }

        right_controls = right_controls.child(
            div()
                .id("copy-response-body")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .text_xs()
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(if self.copied_body {
                    theme::accent_primary()
                } else {
                    theme::border_default()
                })
                .text_color(if self.copied_body {
                    theme::accent_primary()
                } else {
                    theme::text_primary()
                })
                .hover(|style| style.bg(theme::border_default()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mark_body_copied(body_to_copy.clone(), cx);
                }))
                .child(icon(
                    if self.copied_body {
                        IconName::Check
                    } else {
                        IconName::Copy
                    },
                    12.0,
                    if self.copied_body {
                        theme::accent_primary()
                    } else {
                        theme::text_muted()
                    },
                ))
                .child(if self.copied_body { "Copied" } else { "Copy" }),
        );

        let meta_bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(8.0))
            .bg(theme::bg_surface())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_muted())
                            .child("Response"),
                    )
                    .child(StatusBadge::new(response.status, response.status_text.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(format!("{} ms", response.duration_ms)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(response.formatted_size()),
                    ),
            )
            .child(right_controls);

        let view = cx.entity().clone();
        let tab_bar = TabBar::new(tabs, active_index).on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| {
                this.set_tab(idx, cx);
            });
        });

        let content = match self.active_tab {
            ResponseTab::Body => self.render_body_lines(cx),
            ResponseTab::Headers => {
                let mut list = div()
                    .id("response-headers-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .gap(px(4.0))
                    .font_family(theme::mono_font());

                for (idx, header) in response.headers.iter().enumerate() {
                    let val_copy = header.value.clone();
                    list = list.child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(12.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(theme::bg_surface())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_xs()
                            .child(
                                div()
                                    .w(px(220.0))
                                    .max_w_full()
                                    .min_w_0()
                                    .flex_shrink_0()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::syntax_color(
                                        code_editor::SyntaxTokenKind::JsonKey,
                                    ))
                                    .child(header.name.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("resp-hdr-val-{idx}")))
                                    .flex_1()
                                    .min_w_0()
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .text_color(theme::text_primary())
                                    .hover(|s| s.bg(theme::active_field_bg()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            val_copy.clone(),
                                        ));
                                        this.notify_copied("Copied header", cx);
                                    }))
                                    .child(header.value.clone()),
                            ),
                    );
                }

                list.into_any_element()
            }
            ResponseTab::TestsAndConsole => Self::render_script_report(report),
        };

        let mut content_wrap = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(content);
        if let Some(toast) = &self.copied_toast {
            content_wrap = content_wrap.child(Self::render_copied_bubble(toast));
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(meta_bar)
            .child(tab_bar)
            .child(content_wrap)
    }

    fn render_copied_bubble(toast: &str) -> AnyElement {
        div()
            .id("response-copied-bubble")
            .absolute()
            .top(px(8.0))
            .right(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .bg(theme::bg_elevated())
            .border_1()
            .border_color(theme::accent_primary())
            .shadow_md()
            .text_xs()
            .text_color(theme::accent_primary())
            .child(icon(IconName::Check, 11.0, theme::accent_primary()))
            .child(toast.to_string())
            .into_any_element()
    }

    #[cfg(test)]
    pub fn is_find_bar_open(&self) -> bool {
        self.find_bar_open
    }

    #[cfg(test)]
    pub fn find_match_count(&self) -> usize {
        self.find_matches.len()
    }

    #[cfg(test)]
    pub fn find_input(&self) -> Option<&Entity<TextInputView>> {
        self.find_input.as_ref()
    }

    #[cfg(test)]
    pub fn is_copied_body(&self) -> bool {
        self.copied_body
    }

    #[cfg(test)]
    pub fn copied_toast(&self) -> Option<&str> {
        self.copied_toast.as_deref()
    }

    #[cfg(test)]
    pub fn folded_line_count(&self) -> usize {
        self.folded_lines.len()
    }

    #[cfg(test)]
    pub fn visible_line_count(&self) -> usize {
        self.visible_lines().len()
    }

    #[cfg(test)]
    pub fn toggle_fold_line_for_test(&mut self, line: usize, cx: &mut Context<Self>) {
        self.toggle_fold_line(line, cx);
    }

    #[cfg(test)]
    pub fn selected_text(&self) -> Option<String> {
        self.selected_range.as_ref().and_then(|r| {
            if r.is_empty() {
                None
            } else {
                Some(self.cached_formatted[r.clone()].to_string())
            }
        })
    }

    #[cfg(test)]
    pub fn context_menu_for_offset(
        &self,
        offset: usize,
        pos: Point<Pixels>,
    ) -> Option<ResponseContextMenuRequest> {
        self.build_context_menu_for_offset(Some(offset), pos)
    }

    #[cfg(test)]
    pub fn click_copy_at_offset(&mut self, offset: usize, cx: &mut Context<Self>) -> bool {
        self.perform_click_copy(offset, cx)
    }

    #[cfg(test)]
    pub fn formatted_body_for_test(&self) -> &str {
        &self.cached_formatted
    }

    #[cfg(test)]
    pub fn trigger_copy_body_for_test(&mut self, cx: &mut Context<Self>) {
        let body = self.cached_formatted.clone();
        self.mark_body_copied(body, cx);
    }

    #[cfg(test)]
    pub fn select_all_and_copy_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_all_action(&SelectAllResponse, window, cx);
        self.copy_selection_action(&CopyResponseSelection, window, cx);
    }
}

struct ResponseTextElement {
    view: Entity<ResponsePanelView>,
}

struct ResponsePrepaintState {
    lines: Vec<PaintedResponseLine>,
    quads: Vec<PaintQuad>,
    line_height: Pixels,
}

fn push_range_quads(
    quads: &mut Vec<PaintQuad>,
    range: &Range<usize>,
    line_start: usize,
    line_end: usize,
    shaped: &ShapedLine,
    left: Pixels,
    top: Pixels,
    line_height: Pixels,
    color: gpui::Rgba,
    fill_empty_line: bool,
) {
    if range.start < line_end && range.end > line_start {
        let s = range.start.saturating_sub(line_start);
        let e = range.end.saturating_sub(line_start).min(line_end - line_start);
        if s < e {
            quads.push(fill(
                Bounds::from_corners(
                    point(left + shaped.x_for_index(s), top),
                    point(left + shaped.x_for_index(e), top + line_height),
                ),
                color,
            ));
        }
    } else if fill_empty_line
        && range.start <= line_start
        && range.end > line_end
        && line_start == line_end
    {
        quads.push(fill(
            Bounds::new(point(left, top), size(px(6.0), line_height)),
            color,
        ));
    }
}

impl Element for ResponseTextElement {
    type RequestLayoutState = ();
    type PrepaintState = ResponsePrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let view = self.view.read(cx);
        let visible = view.visible_lines();
        let line_count = visible.len().max(1);
        let max_cols = visible
            .iter()
            .map(|l| {
                let extra = l.fold_summary.as_ref().map(|s| s.len()).unwrap_or(0);
                l.end - l.start + extra
            })
            .max()
            .unwrap_or(0);
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.min_size.width = px((max_cols as f32 * 8.2).max(160.0)).into();
        style.size.height = px(RESPONSE_LINE_HEIGHT_PX * line_count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let view = self.view.read(cx);
        let text = &view.cached_formatted;
        let is_json = view.cached_is_json;
        let visible = view.visible_lines();
        let find_matches = if view.find_bar_open {
            &view.find_matches[..]
        } else {
            &[]
        };
        let current_match = view.current_match;
        let hovered_field = view
            .hovered_field
            .and_then(|idx| view.cached_structure.fields.get(idx))
            .cloned();
        let hovered_bracket = view
            .hovered_bracket
            .and_then(|idx| view.cached_structure.brackets.get(idx))
            .cloned();
        let hovered_value = view.hovered_value.clone();
        let flash_range = view.flash_range.clone();
        let selected_range = view.selected_range.clone();

        let mut font = window.text_style().font();
        font.family = theme::mono_font().into();
        let font_size = px(RESPONSE_FONT_SIZE_PX);
        let line_height = px(RESPONSE_LINE_HEIGHT_PX);

        let mut lines = Vec::with_capacity(visible.len());
        let mut quads = Vec::new();

        for (visual_idx, vline) in visible.into_iter().enumerate() {
            let slice = &text[vline.start..vline.end];
            let mut display = slice.to_string();
            let mut runs = if is_json && !slice.is_empty() {
                code_editor::tokenize_json_line(slice)
                    .into_iter()
                    .map(|span| {
                        let abs_pos = vline.start + span.range.start;
                        let is_matched_bracket = hovered_bracket.as_ref().is_some_and(|b| {
                            span.range.len() == 1
                                && (abs_pos == b.open_offset || abs_pos == b.close_offset)
                        });
                        let color = if is_matched_bracket {
                            theme::bracket_match_color()
                        } else {
                            theme::syntax_color(span.kind)
                        };
                        TextRun {
                            len: span.range.len(),
                            font: font.clone(),
                            color: color.into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        }
                    })
                    .collect::<Vec<_>>()
            } else if !slice.is_empty() {
                vec![TextRun {
                    len: slice.len(),
                    font: font.clone(),
                    color: theme::text_primary().into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }]
            } else {
                Vec::new()
            };

            if let Some(summary) = &vline.fold_summary {
                display.push_str(summary);
                runs.push(TextRun {
                    len: summary.len(),
                    font: font.clone(),
                    color: theme::text_muted().into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
            }

            let shaped = window
                .text_system()
                .shape_line(SharedString::from(display), font_size, &runs, None);
            let text_width = shaped.x_for_index(slice.len());
            let top = bounds.top() + line_height * visual_idx as f32;
            let left = bounds.left();

            if let Some(field) = &hovered_field {
                push_range_quads(
                    &mut quads,
                    &field.value_range,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::secondary_highlight_bg(),
                    false,
                );
                push_range_quads(
                    &mut quads,
                    &field.key_range,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::active_field_bg(),
                    false,
                );
            } else if let Some(val_range) = &hovered_value {
                push_range_quads(
                    &mut quads,
                    val_range,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::active_field_bg(),
                    false,
                );
            }

            if let Some(bracket) = &hovered_bracket {
                let open_r = bracket.open_offset..(bracket.open_offset + 1);
                let close_r = bracket.close_offset..(bracket.close_offset + 1);
                push_range_quads(
                    &mut quads,
                    &open_r,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::bracket_match_bg(),
                    false,
                );
                push_range_quads(
                    &mut quads,
                    &close_r,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::bracket_match_bg(),
                    false,
                );
            }

            if let Some(flash) = &flash_range {
                push_range_quads(
                    &mut quads,
                    flash,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::var_resolved_bg(),
                    false,
                );
            }

            for (m_idx, m_range) in find_matches.iter().enumerate() {
                let bg = if m_idx == current_match {
                    rgba(0xff6c3777)
                } else {
                    rgba(0xfbbf2438)
                };
                push_range_quads(
                    &mut quads,
                    m_range,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    bg,
                    false,
                );
            }

            if let Some(sel) = &selected_range
                && !sel.is_empty()
            {
                push_range_quads(
                    &mut quads,
                    sel,
                    vline.start,
                    vline.end,
                    &shaped,
                    left,
                    top,
                    line_height,
                    theme::selection_bg(),
                    true,
                );
            }

            lines.push(PaintedResponseLine {
                line_idx: vline.line_idx,
                start: vline.start,
                end: vline.end,
                text_width,
                is_folded: vline.is_folded,
                shaped,
            });
        }

        ResponsePrepaintState {
            lines,
            quads,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = std::mem::take(&mut prepaint.lines);
        let line_height = prepaint.line_height;
        for quad in prepaint.quads.drain(..) {
            window.paint_quad(quad);
        }
        for (idx, line) in lines.iter().enumerate() {
            let origin = point(bounds.left(), bounds.top() + line_height * idx as f32);
            line.shaped
                .paint(origin, line_height, TextAlign::Left, None, window, cx)
                .ok();
        }
        self.view.update(cx, |view, _| {
            view.last_lines = lines;
            view.last_bounds = Some(bounds);
            view.last_line_height = line_height;
        });
    }
}

impl Render for ResponsePanelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.request_state.read(cx);
        let is_loading = state.is_loading();
        let error = state.error().map(ToOwned::to_owned);
        let response = state.response().cloned();
        let report = state.script_report().clone();

        let body = if is_loading {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Sending request...")
                .into_any_element()
        } else if let Some(err) = error {
            let mut col = div().flex_1().flex().flex_col().gap(px(8.0)).p(px(16.0)).child(
                div()
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(theme::danger_bg())
                    .border_1()
                    .border_color(theme::danger())
                    .text_sm()
                    .text_color(theme::text_primary())
                    .child(err),
            );
            if !report.is_empty() {
                col = col.child(Self::render_script_report(&report));
            }
            col.into_any_element()
        } else if let Some(response) = response {
            self.render_response(&response, &report, cx).into_any_element()
        } else {
            let mut empty = div()
                .relative()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .px(px(16.0))
                .text_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Enter a URL and click Send");
            if let Some(toast) = &self.copied_toast {
                empty = empty.child(Self::render_copied_bubble(toast));
            }
            empty.into_any_element()
        };

        div()
            .id("response-panel-root")
            .key_context("ResponsePanel")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::copy_selection_action))
            .on_action(cx.listener(Self::select_all_action))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus_handle.contains_focused(window, cx) {
                        window.focus(&this.focus_handle, cx);
                    }
                }),
            )
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(body)
    }
}
