use std::collections::HashSet;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style, Subscription,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, deferred, div, fill,
    point, prelude::*, px, relative, rems, rgba, size,
};

use crate::components::icons::{IconName, icon};
use crate::components::theme;
use crate::services::code_editor;
use crate::services::variables::VariableSuggestion;

const MAX_UNDO_HISTORY: usize = 200;
const DEFAULT_FONT_SIZE_PX: f32 = 14.0;
const MIN_FONT_SIZE_PX: f32 = 10.0;
const MAX_FONT_SIZE_PX: f32 = 28.0;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        MoveWordLeft,
        MoveWordRight,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectUp,
        SelectDown,
        MoveLineUp,
        MoveLineDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        Tab,
        Backtab,
        Undo,
        Redo,
        OpenFind,
        OpenReplace,
        CloseFind,
        ZoomIn,
        ZoomOut,
        Paste,
        Copy,
        Cut,
        Submit,
    ]
);

pub fn register_key_bindings(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("up", Up, Some("TextInput")),
        KeyBinding::new("down", Down, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("shift-up", SelectUp, Some("TextInput")),
        KeyBinding::new("shift-down", SelectDown, Some("TextInput")),
        KeyBinding::new("alt-up", MoveLineUp, Some("TextInput")),
        KeyBinding::new("alt-down", MoveLineDown, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("shift-home", SelectHome, Some("TextInput")),
        KeyBinding::new("shift-end", SelectEnd, Some("TextInput")),
        KeyBinding::new("pageup", PageUp, Some("TextInput")),
        KeyBinding::new("pagedown", PageDown, Some("TextInput")),
        KeyBinding::new("shift-pageup", SelectPageUp, Some("TextInput")),
        KeyBinding::new("shift-pagedown", SelectPageDown, Some("TextInput")),
        KeyBinding::new("tab", Tab, Some("TextInput")),
        KeyBinding::new("shift-tab", Backtab, Some("TextInput")),
        KeyBinding::new("escape", CloseFind, Some("TextInput")),
        KeyBinding::new("enter", Submit, Some("TextInput")),
    ];

    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-a", SelectAll, Some("TextInput")),
        KeyBinding::new("cmd-v", Paste, Some("TextInput")),
        KeyBinding::new("cmd-c", Copy, Some("TextInput")),
        KeyBinding::new("cmd-x", Cut, Some("TextInput")),
        KeyBinding::new("cmd-z", Undo, Some("TextInput")),
        KeyBinding::new("cmd-y", Redo, Some("TextInput")),
        KeyBinding::new("cmd-shift-z", Redo, Some("TextInput")),
        KeyBinding::new("cmd-f", OpenFind, Some("TextInput")),
        KeyBinding::new("cmd-h", OpenReplace, Some("TextInput")),
        KeyBinding::new("cmd-=", ZoomIn, Some("TextInput")),
        KeyBinding::new("cmd-+", ZoomIn, Some("TextInput")),
        KeyBinding::new("cmd-shift-=", ZoomIn, Some("TextInput")),
        KeyBinding::new("cmd--", ZoomOut, Some("TextInput")),
        KeyBinding::new("alt-left", MoveWordLeft, Some("TextInput")),
        KeyBinding::new("alt-right", MoveWordRight, Some("TextInput")),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some("TextInput")),
        KeyBinding::new("cmd-shift-left", SelectHome, Some("TextInput")),
        KeyBinding::new("cmd-shift-right", SelectEnd, Some("TextInput")),
    ]);

    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("ctrl-z", Undo, Some("TextInput")),
        KeyBinding::new("ctrl-y", Redo, Some("TextInput")),
        KeyBinding::new("ctrl-shift-z", Redo, Some("TextInput")),
        KeyBinding::new("ctrl-f", OpenFind, Some("TextInput")),
        KeyBinding::new("ctrl-h", OpenReplace, Some("TextInput")),
        KeyBinding::new("ctrl-=", ZoomIn, Some("TextInput")),
        KeyBinding::new("ctrl-+", ZoomIn, Some("TextInput")),
        KeyBinding::new("ctrl-shift-=", ZoomIn, Some("TextInput")),
        KeyBinding::new("ctrl--", ZoomOut, Some("TextInput")),
        KeyBinding::new("ctrl-left", MoveWordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-right", MoveWordRight, Some("TextInput")),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, Some("TextInput")),
    ]);

    cx.bind_keys(bindings);
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextInputEvent {
    Changed(String),
    Submitted(String),
    NavigateNext,
    NavigatePrev,
    TabNext,
    TabPrev,
    OpenJsonContextMenu {
        position: Point<Pixels>,
        copy: code_editor::JsonCopyContext,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CodeMode {
    #[default]
    Plain,
    Json,
    JavaScript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SelectionMode {
    #[default]
    Char,
    Word,
    Line,
}

#[derive(Debug, Clone)]
struct EditSnapshot {
    content: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

fn line_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if ch == '\n' {
            ranges.push((start, idx));
            start = idx + 1;
        }
    }
    ranges.push((start, text.len()));
    ranges
}

fn find_line_index(ranges: &[(usize, usize)], offset: usize) -> usize {
    for (idx, (start, end)) in ranges.iter().enumerate() {
        if offset >= *start && offset <= *end {
            return idx;
        }
    }
    ranges.len().saturating_sub(1)
}

fn line_height_for_font(font_size_px: f32) -> f32 {
    (font_size_px * 1.45).round().max(16.0)
}

pub struct TextInputView {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_lines: Vec<(usize, ShapedLine)>,
    last_visible_meta: Vec<(usize, usize, usize, Pixels, bool)>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    folded_lines: HashSet<usize>,
    hovered_bracket: Option<code_editor::JsonBracketPair>,
    is_selecting: bool,
    selection_mode: SelectionMode,
    word_selection_anchor: Range<usize>,
    scroll_x: Pixels,
    compact: bool,
    multiline: bool,
    borderless: bool,
    monospace: bool,
    code_mode: CodeMode,
    font_size_px: f32,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
    find_bar_open: bool,
    replace_bar_open: bool,
    find_query: String,
    replace_query: String,
    find_matches: Vec<Range<usize>>,
    current_match: usize,
    find_input: Option<Entity<TextInputView>>,
    replace_input: Option<Entity<TextInputView>>,
    _find_subscriptions: Vec<Subscription>,
    highlight_variables: bool,
    known_variables: Vec<VariableSuggestion>,
    autocomplete_index: usize,
    autocomplete_dismissed: bool,
    emit_navigation_events: bool,
    emit_tab_events: bool,
}

impl EventEmitter<TextInputEvent> for TextInputView {}

impl TextInputView {
    pub fn new_borderless(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self::build(placeholder, false, false, true, CodeMode::Plain, cx)
    }

    pub fn new_compact(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self::build(placeholder, true, false, false, CodeMode::Plain, cx)
    }

    #[cfg(test)]
    pub fn new_multiline(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self::build(placeholder, false, true, false, CodeMode::Plain, cx)
    }

    pub fn new_code(
        placeholder: impl Into<SharedString>,
        code_mode: CodeMode,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(placeholder, false, true, false, code_mode, cx)
    }

    fn build(
        placeholder: impl Into<SharedString>,
        compact: bool,
        multiline: bool,
        borderless: bool,
        code_mode: CodeMode,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_lines: Vec::new(),
            last_visible_meta: Vec::new(),
            last_bounds: None,
            last_line_height: px(line_height_for_font(DEFAULT_FONT_SIZE_PX)),
            folded_lines: HashSet::new(),
            hovered_bracket: None,
            is_selecting: false,
            selection_mode: SelectionMode::Char,
            word_selection_anchor: 0..0,
            scroll_x: px(0.0),
            compact,
            multiline,
            borderless,
            monospace: multiline,
            code_mode,
            font_size_px: DEFAULT_FONT_SIZE_PX,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            find_bar_open: false,
            replace_bar_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_matches: Vec::new(),
            current_match: 0,
            find_input: None,
            replace_input: None,
            _find_subscriptions: Vec::new(),
            highlight_variables: false,
            known_variables: Vec::new(),
            autocomplete_index: 0,
            autocomplete_dismissed: false,
            emit_navigation_events: false,
            emit_tab_events: false,
        }
    }

    pub fn enable_navigation_events(&mut self, cx: &mut Context<Self>) {
        if !self.emit_navigation_events {
            self.emit_navigation_events = true;
            cx.notify();
        }
    }

    pub fn enable_tab_navigation(&mut self, cx: &mut Context<Self>) {
        if !self.emit_tab_events {
            self.emit_tab_events = true;
            cx.notify();
        }
    }

    pub fn enable_monospace(&mut self, cx: &mut Context<Self>) {
        if !self.monospace {
            self.monospace = true;
            cx.notify();
        }
    }

    pub fn enable_variable_highlighting(&mut self, cx: &mut Context<Self>) {
        if !self.highlight_variables {
            self.highlight_variables = true;
            cx.notify();
        }
    }

    pub fn set_variable_suggestions(
        &mut self,
        vars: Vec<VariableSuggestion>,
        cx: &mut Context<Self>,
    ) {
        if self.known_variables != vars {
            self.known_variables = vars;
            self.autocomplete_index = 0;
            cx.notify();
        }
    }

    fn autocomplete_matches(&self) -> Option<(Vec<VariableSuggestion>, Range<usize>)> {
        if !self.highlight_variables
            || self.autocomplete_dismissed
            || !self.selected_range.is_empty()
        {
            return None;
        }
        let trigger = code_editor::find_template_trigger(&self.content, self.cursor_offset())?;
        let query_lower = trigger.query.to_lowercase();
        let mut matches: Vec<VariableSuggestion> = if query_lower.is_empty() {
            self.known_variables.clone()
        } else {
            self.known_variables
                .iter()
                .filter(|v| v.key.to_lowercase().contains(&query_lower))
                .cloned()
                .collect()
        };
        if matches.is_empty() {
            return None;
        }
        if !query_lower.is_empty() {
            matches.sort_by(|a, b| {
                let a_lower = a.key.to_lowercase();
                let b_lower = b.key.to_lowercase();
                let a_prefix = a_lower.starts_with(&query_lower);
                let b_prefix = b_lower.starts_with(&query_lower);
                b_prefix
                    .cmp(&a_prefix)
                    .then_with(|| a_lower.cmp(&b_lower))
            });
        }
        Some((matches, trigger.replace_range))
    }

    pub fn active_autocomplete(
        &self,
        window: &Window,
    ) -> Option<(Vec<VariableSuggestion>, usize, Range<usize>)> {
        if !self.focus_handle.is_focused(window) {
            return None;
        }
        let (matches, range) = self.autocomplete_matches()?;
        let idx = self.autocomplete_index.min(matches.len() - 1);
        Some((matches, idx, range))
    }

    pub fn apply_template_completion(
        &mut self,
        replace_range: Range<usize>,
        var_key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = replace_range.start.min(self.content.len());
        let end = replace_range.end.min(self.content.len()).max(start);
        let inserted = format!("{{{{{var_key}}}}}");
        let updated = format!(
            "{}{}{}",
            &self.content[..start],
            inserted,
            &self.content[end..]
        );
        let cursor = start + inserted.len();
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
    }

    pub fn set_code_mode(&mut self, code_mode: CodeMode, cx: &mut Context<Self>) {
        if self.code_mode != code_mode {
            self.code_mode = code_mode;
            cx.notify();
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn select_all_text(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    #[cfg(test)]
    pub fn font_size_px(&self) -> f32 {
        self.font_size_px
    }

    #[cfg(test)]
    pub fn is_find_bar_open(&self) -> bool {
        self.find_bar_open
    }

    #[cfg(test)]
    pub fn is_replace_bar_open(&self) -> bool {
        self.replace_bar_open
    }

    #[cfg(test)]
    pub fn find_input(&self) -> Option<&Entity<TextInputView>> {
        self.find_input.as_ref()
    }

    #[cfg(test)]
    pub fn replace_input(&self) -> Option<&Entity<TextInputView>> {
        self.replace_input.as_ref()
    }

    #[cfg(test)]
    pub fn selected_range(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    #[cfg(test)]
    pub fn active_js_completions(&self) -> Option<Vec<&'static str>> {
        self.js_autocomplete_matches()
            .map(|(items, _)| items.into_iter().map(|c| c.label).collect())
    }

    #[cfg(test)]
    pub fn toggle_fold_line(&mut self, line_idx: usize, cx: &mut Context<Self>) {
        self.toggle_json_fold_line(line_idx, cx);
    }

    #[cfg(test)]
    pub fn folded_lines_count(&self) -> usize {
        self.folded_lines.len()
    }

    #[cfg(test)]
    pub fn visible_line_count(&self) -> usize {
        if self.multiline && self.code_mode == CodeMode::Json {
            let structure = code_editor::analyze_json_structure(&self.content);
            code_editor::compute_visible_lines(&self.content, &structure.brackets, &self.folded_lines)
                .len()
        } else {
            line_ranges(&self.content).len()
        }
    }

    #[cfg(test)]
    pub fn json_context_menu_for_offset(
        &self,
        offset: usize,
    ) -> Option<code_editor::JsonCopyContext> {
        if !self.multiline || self.code_mode != CodeMode::Json {
            return None;
        }
        let structure = code_editor::analyze_json_structure(&self.content);
        let sel = (!self.selected_range.is_empty()).then_some(&self.selected_range);
        code_editor::build_json_copy_context(&self.content, &structure, Some(offset), sel)
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.multiline || self.code_mode != CodeMode::Json {
            return;
        }
        let char_offset = match self.json_char_offset_at_position(event.position) {
            Some((off, None)) => Some(off),
            _ => None,
        };
        let structure = code_editor::analyze_json_structure(&self.content);
        let sel = (!self.selected_range.is_empty()).then_some(&self.selected_range);
        if let Some(copy) =
            code_editor::build_json_copy_context(&self.content, &structure, char_offset, sel)
        {
            window.focus(&self.focus_handle, cx);
            cx.stop_propagation();
            cx.emit(TextInputEvent::OpenJsonContextMenu {
                position: event.position,
                copy,
            });
        }
    }

    fn toggle_json_fold_line(&mut self, line_idx: usize, cx: &mut Context<Self>) {
        if !self.folded_lines.remove(&line_idx) {
            self.folded_lines.insert(line_idx);
        }
        self.hovered_bracket = None;
        cx.notify();
    }

    fn prune_folds_for_edit(&mut self) {
        if self.folded_lines.is_empty() {
            return;
        }
        if !self.multiline || self.code_mode != CodeMode::Json {
            self.folded_lines.clear();
            return;
        }
        let structure = code_editor::analyze_json_structure(&self.content);
        let cursor = self.cursor_offset();
        let cursor_line = find_line_index(&line_ranges(&self.content), cursor);
        self.folded_lines.retain(|&open_line| {
            structure.brackets.iter().any(|b| {
                b.open_line == open_line
                    && b.close_line > b.open_line
                    && !(cursor_line > b.open_line && cursor_line <= b.close_line)
            })
        });
    }

    fn ensure_cursor_unfolded(&mut self, offset: usize) {
        if self.folded_lines.is_empty() || !self.multiline || self.code_mode != CodeMode::Json {
            return;
        }
        let structure = code_editor::analyze_json_structure(&self.content);
        let cursor_line = find_line_index(&line_ranges(&self.content), offset);
        self.folded_lines.retain(|&open_line| {
            !structure.brackets.iter().any(|b| {
                b.open_line == open_line
                    && b.close_line > b.open_line
                    && cursor_line > b.open_line
                    && cursor_line <= b.close_line
            })
        });
    }

    fn json_char_offset_at_position(&self, position: Point<Pixels>) -> Option<(usize, Option<usize>)> {
        let bounds = self.last_bounds?;
        if self.last_lines.is_empty() || self.last_visible_meta.is_empty() || self.content.is_empty() {
            return None;
        }
        if position.y < bounds.top() || self.last_line_height <= px(0.0) {
            return None;
        }
        let visual_idx = ((position.y - bounds.top()) / self.last_line_height).floor().max(0.0) as usize;
        if visual_idx >= self.last_visible_meta.len() {
            return None;
        }
        let (line_idx, start, end, text_width, is_folded) = self.last_visible_meta[visual_idx];
        let (_, shaped) = &self.last_lines[visual_idx];
        let x = position.x - bounds.left();
        if is_folded && x > text_width && x <= shaped.width {
            return Some((end, Some(line_idx)));
        }
        if x < px(0.0) || x > text_width {
            return None;
        }
        let line_len = end - start;
        let mut local = shaped.closest_index_for_x(x).min(line_len);
        let slice = &self.content[start..end];
        if local > 0 && x < shaped.x_for_index(local) {
            local = slice[..local]
                .char_indices()
                .next_back()
                .map(|(idx, _)| idx)
                .unwrap_or(0);
        }
        let byte_offset = start + local;
        if byte_offset < end {
            Some((byte_offset, None))
        } else {
            None
        }
    }

    fn js_autocomplete_matches(&self) -> Option<(Vec<code_editor::JsCompletion>, Range<usize>)> {
        if !self.multiline
            || self.code_mode != CodeMode::JavaScript
            || self.autocomplete_dismissed
            || self.find_bar_open
            || !self.selected_range.is_empty()
        {
            return None;
        }
        let (range, matches) =
            code_editor::find_js_completions(&self.content, self.cursor_offset())?;
        Some((matches, range))
    }

    fn apply_js_completion(
        &mut self,
        replace_range: Range<usize>,
        item: code_editor::JsCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = replace_range.start.min(self.content.len());
        let end = replace_range.end.min(self.content.len()).max(start);
        let updated = format!(
            "{}{}{}",
            &self.content[..start],
            item.insert_text,
            &self.content[end..]
        );
        let cursor = start + item.insert_text.len().saturating_sub(item.cursor_back);
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = text.into();
        if self.content == next {
            return;
        }
        if self.multiline && !self.content.is_empty() {
            self.push_undo();
        }
        let end = next.len();
        self.content = next;
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        if end == 0 {
            self.scroll_x = px(0.0);
        }
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.hovered_bracket = None;
        self.prune_folds_for_edit();
        if self.find_bar_open {
            self.refresh_find_matches();
        }
        cx.notify();
    }

    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            content: self.content.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    fn apply_raw_edit(
        &mut self,
        updated: String,
        selection: Range<usize>,
        record_undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if record_undo && self.content.as_ref() != updated.as_str() {
            self.push_undo();
        }
        self.content = updated.clone().into();
        self.selected_range = selection;
        self.selection_reversed = false;
        self.marked_range = None;
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.hovered_bracket = None;
        self.prune_folds_for_edit();
        if self.find_bar_open {
            self.refresh_find_matches();
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prev) = self.undo_stack.pop() else {
            return;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        let updated = prev.content.to_string();
        self.content = prev.content;
        self.selected_range = prev.selected_range;
        self.selection_reversed = prev.selection_reversed;
        self.marked_range = None;
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.hovered_bracket = None;
        self.prune_folds_for_edit();
        if self.find_bar_open {
            self.refresh_find_matches();
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.redo_stack.pop() else {
            return;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        let updated = next.content.to_string();
        self.content = next.content;
        self.selected_range = next.selected_range;
        self.selection_reversed = next.selection_reversed;
        self.marked_range = None;
        self.autocomplete_dismissed = false;
        self.autocomplete_index = 0;
        self.hovered_bracket = None;
        self.prune_folds_for_edit();
        if self.find_bar_open {
            self.refresh_find_matches();
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let cursor = self.cursor_offset();
            if self.multiline {
                let range = code_editor::smart_backspace_range(&self.content, cursor);
                if range.is_empty() {
                    return;
                }
                let updated = format!(
                    "{}{}",
                    &self.content[..range.start],
                    &self.content[range.end..]
                );
                self.apply_raw_edit(updated, range.start..range.start, true, window, cx);
                return;
            }
            let prev = self.previous_boundary(cursor);
            if cursor == prev {
                return;
            }
            self.select_to(prev, window, cx);
        }
        self.replace_text_raw(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_raw(None, "", window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline && self.emit_navigation_events {
            cx.emit(TextInputEvent::NavigatePrev);
            return;
        }
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline && self.emit_navigation_events {
            cx.emit(TextInputEvent::NavigateNext);
            return;
        }
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn vertical_target_offset(&self, delta: isize) -> usize {
        let ranges = line_ranges(&self.content);
        let cursor = self.cursor_offset();
        let line_idx = find_line_index(&ranges, cursor);
        if delta < 0 && line_idx == 0 {
            return 0;
        }
        if delta > 0 && line_idx + 1 >= ranges.len() {
            return self.content.len();
        }
        let target_idx = (line_idx as isize + delta) as usize;
        let (cur_start, _) = ranges[line_idx];
        let col_chars = self.content[cur_start..cursor].chars().count();
        let (target_start, target_end) = ranges[target_idx];
        target_start
            + self.content[target_start..target_end]
                .char_indices()
                .nth(col_chars)
                .map(|(idx, _)| idx)
                .unwrap_or(target_end - target_start)
    }

    fn move_word_left(&mut self, _: &MoveWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let target = code_editor::prev_word_boundary(&self.content, self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn move_word_right(&mut self, _: &MoveWordRight, window: &mut Window, cx: &mut Context<Self>) {
        let target = code_editor::next_word_boundary(&self.content, self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            if let Some((matches, _)) = self.autocomplete_matches() {
                let current = self.autocomplete_index.min(matches.len() - 1);
                self.autocomplete_index = if current == 0 {
                    matches.len() - 1
                } else {
                    current - 1
                };
                cx.notify();
            } else if self.emit_navigation_events {
                cx.emit(TextInputEvent::NavigatePrev);
            }
            return;
        }
        if let Some((matches, _)) = self.js_autocomplete_matches() {
            let current = self.autocomplete_index.min(matches.len() - 1);
            self.autocomplete_index = if current == 0 {
                matches.len() - 1
            } else {
                current - 1
            };
            cx.notify();
            return;
        }
        let target = self.vertical_target_offset(-1);
        self.move_to(target, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            if let Some((matches, _)) = self.autocomplete_matches() {
                let current = self.autocomplete_index.min(matches.len() - 1);
                self.autocomplete_index = (current + 1) % matches.len();
                cx.notify();
            } else if self.emit_navigation_events {
                cx.emit(TextInputEvent::NavigateNext);
            }
            return;
        }
        if let Some((matches, _)) = self.js_autocomplete_matches() {
            let current = self.autocomplete_index.min(matches.len() - 1);
            self.autocomplete_index = (current + 1) % matches.len();
            cx.notify();
            return;
        }
        let target = self.vertical_target_offset(1);
        self.move_to(target, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            return;
        }
        let target = self.vertical_target_offset(-1);
        self.select_to(target, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            return;
        }
        let target = self.vertical_target_offset(1);
        self.select_to(target, window, cx);
    }

    fn move_line_up(&mut self, _: &MoveLineUp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            return;
        }
        if let Some((updated, sel)) =
            code_editor::move_lines_up(&self.content, self.selected_range.clone())
        {
            self.apply_raw_edit(updated, sel, true, window, cx);
        }
    }

    fn move_line_down(&mut self, _: &MoveLineDown, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            return;
        }
        if let Some((updated, sel)) =
            code_editor::move_lines_down(&self.content, self.selected_range.clone())
        {
            self.apply_raw_edit(updated, sel, true, window, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = code_editor::prev_word_boundary(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = code_editor::next_word_boundary(&self.content, self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            let ranges = line_ranges(&self.content);
            let line_idx = find_line_index(&ranges, self.cursor_offset());
            self.move_to(ranges[line_idx].0, window, cx);
        } else {
            self.move_to(0, window, cx);
        }
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            let ranges = line_ranges(&self.content);
            let line_idx = find_line_index(&ranges, self.cursor_offset());
            self.move_to(ranges[line_idx].1, window, cx);
        } else {
            self.move_to(self.content.len(), window, cx);
        }
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.multiline {
            let ranges = line_ranges(&self.content);
            let line_idx = find_line_index(&ranges, self.cursor_offset());
            ranges[line_idx].0
        } else {
            0
        };
        self.select_to(target, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.multiline {
            let ranges = line_ranges(&self.content);
            let line_idx = find_line_index(&ranges, self.cursor_offset());
            ranges[line_idx].1
        } else {
            self.content.len()
        };
        self.select_to(target, window, cx);
    }

    fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn select_page_up(&mut self, _: &SelectPageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_page_down(
        &mut self,
        _: &SelectPageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.content.len(), window, cx);
    }

    fn tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            if let Some((matches, range)) = self.autocomplete_matches() {
                let idx = self.autocomplete_index.min(matches.len() - 1);
                let key = matches[idx].key.clone();
                self.apply_template_completion(range, &key, window, cx);
            } else if self.emit_tab_events {
                cx.emit(TextInputEvent::TabNext);
            } else if self.emit_navigation_events {
                cx.emit(TextInputEvent::NavigateNext);
            }
            return;
        }
        if let Some((matches, range)) = self.js_autocomplete_matches() {
            let idx = self.autocomplete_index.min(matches.len() - 1);
            self.apply_js_completion(range, matches[idx], window, cx);
            return;
        }
        let (updated, cursor) = code_editor::insert_tab(&self.content, self.selected_range.clone());
        self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
    }

    fn backtab(&mut self, _: &Backtab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            if self.emit_tab_events {
                cx.emit(TextInputEvent::TabPrev);
            } else if self.emit_navigation_events {
                cx.emit(TextInputEvent::NavigatePrev);
            }
            return;
        }
        let (updated, cursor) =
            code_editor::remove_indent_on_line(&self.content, self.cursor_offset());
        self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
    }

    fn zoom_in(&mut self, _: &ZoomIn, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.propagate();
            return;
        }
        let next = (self.font_size_px + 2.0).clamp(MIN_FONT_SIZE_PX, MAX_FONT_SIZE_PX);
        if (next - self.font_size_px).abs() > f32::EPSILON {
            self.font_size_px = next;
            cx.notify();
        }
    }

    fn zoom_out(&mut self, _: &ZoomOut, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.propagate();
            return;
        }
        let next = (self.font_size_px - 2.0).clamp(MIN_FONT_SIZE_PX, MAX_FONT_SIZE_PX);
        if (next - self.font_size_px).abs() > f32::EPSILON {
            self.font_size_px = next;
            cx.notify();
        }
    }

    fn ensure_find_inputs(&mut self, cx: &mut Context<Self>) {
        if self.find_input.is_some() {
            return;
        }
        let find_input = cx.new(|cx| TextInputView::new_compact("Find", cx));
        let replace_input = cx.new(|cx| TextInputView::new_compact("Replace", cx));

        let find_sub = cx.subscribe(&find_input, |this, _, event, cx| match event {
            TextInputEvent::Changed(query) => {
                this.find_query = query.clone();
                this.refresh_find_matches();
                if let Some(first) = this.find_matches.first().cloned() {
                    this.selected_range = first;
                    this.selection_reversed = false;
                }
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                this.find_next(cx);
            }
            _ => {}
        });

        let replace_sub = cx.subscribe(&replace_input, |this, _, event, cx| match event {
            TextInputEvent::Changed(text) => {
                this.replace_query = text.clone();
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                this.replace_current(cx);
            }
            _ => {}
        });

        self.find_input = Some(find_input);
        self.replace_input = Some(replace_input);
        self._find_subscriptions = vec![find_sub, replace_sub];
    }

    fn open_find_bar(&mut self, show_replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.propagate();
            return;
        }
        self.ensure_find_inputs(cx);
        self.find_bar_open = true;
        if show_replace {
            self.replace_bar_open = true;
        }
        if !self.selected_range.is_empty() {
            let selected = &self.content[self.selected_range.clone()];
            if !selected.contains('\n') {
                self.find_query = selected.to_string();
                if let Some(find_input) = &self.find_input {
                    let q = self.find_query.clone();
                    find_input.update(cx, |input, cx| input.set_text(q, cx));
                }
            }
        }
        self.refresh_find_matches();
        if show_replace {
            if let Some(replace_input) = &self.replace_input {
                replace_input.update(cx, |input, cx| {
                    input.select_all_text(window, cx);
                });
                replace_input.read(cx).focus_handle(cx).focus(window, cx);
            }
        } else if let Some(find_input) = &self.find_input {
            find_input.update(cx, |input, cx| {
                input.select_all_text(window, cx);
            });
            find_input.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn open_find(&mut self, _: &OpenFind, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find_bar(false, window, cx);
    }

    fn open_replace(&mut self, _: &OpenReplace, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find_bar(true, window, cx);
    }

    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_bar_open {
            self.find_bar_open = false;
            self.replace_bar_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else if !self.multiline && self.autocomplete_matches().is_some() {
            self.autocomplete_dismissed = true;
            cx.notify();
        } else if self.multiline && self.js_autocomplete_matches().is_some() {
            self.autocomplete_dismissed = true;
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn refresh_find_matches(&mut self) {
        self.find_matches = code_editor::find_all_matches(&self.content, &self.find_query);
        if self.find_matches.is_empty() {
            self.current_match = 0;
        } else if self.current_match >= self.find_matches.len() {
            self.current_match = 0;
        }
    }

    fn find_next(&mut self, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        self.current_match = (self.current_match + 1) % self.find_matches.len();
        self.selected_range = self.find_matches[self.current_match].clone();
        self.selection_reversed = false;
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
        self.selected_range = self.find_matches[self.current_match].clone();
        self.selection_reversed = false;
        cx.notify();
    }

    fn replace_current(&mut self, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        let target = self.find_matches[self.current_match].clone();
        self.push_undo();
        let updated = format!(
            "{}{}{}",
            &self.content[..target.start],
            self.replace_query,
            &self.content[target.end..]
        );
        let cursor = target.start + self.replace_query.len();
        self.content = updated.clone().into();
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.refresh_find_matches();
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        self.push_undo();
        let mut updated = String::with_capacity(self.content.len());
        let mut last = 0;
        for range in &self.find_matches {
            updated.push_str(&self.content[last..range.start]);
            updated.push_str(&self.replace_query);
            last = range.end;
        }
        updated.push_str(&self.content[last..]);
        let end = updated.len();
        self.content = updated.clone().into();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.refresh_find_matches();
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let normalized = if self.multiline {
                text.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                text.replace(['\r', '\n'], "")
            };
            self.replace_text_raw(None, &normalized, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        } else if self.multiline && !self.content.is_empty() {
            let line = code_editor::line_copy_text(&self.content, self.cursor_offset());
            cx.write_to_clipboard(ClipboardItem::new_string(line));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_raw(None, "", window, cx);
        } else if self.multiline && !self.content.is_empty() {
            let cursor = self.cursor_offset();
            let line = code_editor::line_copy_text(&self.content, cursor);
            cx.write_to_clipboard(ClipboardItem::new_string(line));
            let range = code_editor::line_cut_range(&self.content, cursor);
            let updated = format!(
                "{}{}",
                &self.content[..range.start],
                &self.content[range.end..]
            );
            let next_cursor = range.start.min(updated.len());
            self.apply_raw_edit(updated, next_cursor..next_cursor, true, window, cx);
        }
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            if let Some((matches, range)) = self.js_autocomplete_matches() {
                let idx = self.autocomplete_index.min(matches.len() - 1);
                self.apply_js_completion(range, matches[idx], window, cx);
                return;
            }
            let (updated, cursor) =
                code_editor::smart_newline(&self.content, self.selected_range.clone());
            self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
        } else if let Some((matches, range)) = self.autocomplete_matches() {
            let idx = self.autocomplete_index.min(matches.len() - 1);
            let key = matches[idx].key.clone();
            self.apply_template_completion(range, &key, window, cx);
        } else {
            cx.emit(TextInputEvent::Submitted(self.content.to_string()));
        }
    }

    fn replace_text_raw(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let updated = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        let cursor = range.start + new_text.len();
        self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
    }

    fn line_selection_range_at(&self, offset: usize) -> Range<usize> {
        if self.multiline {
            let (start, end) = code_editor::line_bounds_at(&self.content, offset);
            start..end
        } else {
            0..self.content.len()
        }
    }

    fn apply_anchor_range(&mut self, hovered: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        let anchor = &self.word_selection_anchor;
        if hovered.start < anchor.start {
            self.selected_range = hovered.start..anchor.end;
            self.selection_reversed = true;
        } else {
            self.selected_range = anchor.start..hovered.end.max(anchor.end);
            self.selection_reversed = false;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.multiline
            && self.code_mode == CodeMode::Json
            && event.click_count == 1
            && let Some((_, Some(folded_line))) = self.json_char_offset_at_position(event.position)
        {
            self.toggle_json_fold_line(folded_line, cx);
            window.focus(&self.focus_handle, cx);
            return;
        }
        self.is_selecting = true;
        window.focus(&self.focus_handle, cx);
        let idx = self.index_for_mouse_position(event.position);
        if event.click_count == 2 {
            let range = code_editor::word_range_at(&self.content, idx);
            self.selection_mode = SelectionMode::Word;
            self.word_selection_anchor = range.clone();
            self.selected_range = range;
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else if event.click_count >= 3 {
            let range = self.line_selection_range_at(idx);
            self.selection_mode = SelectionMode::Line;
            self.word_selection_anchor = range.clone();
            self.selected_range = range;
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else {
            self.selection_mode = SelectionMode::Char;
            if event.modifiers.shift {
                self.select_to(idx, window, cx);
            } else {
                self.move_to(idx, window, cx);
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
        self.selection_mode = SelectionMode::Char;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let idx = self.index_for_mouse_position(event.position);
            match self.selection_mode {
                SelectionMode::Word => {
                    let hovered = code_editor::word_range_at(&self.content, idx);
                    self.apply_anchor_range(hovered, window, cx);
                }
                SelectionMode::Line => {
                    let hovered = self.line_selection_range_at(idx);
                    self.apply_anchor_range(hovered, window, cx);
                }
                SelectionMode::Char => {
                    self.select_to(idx, window, cx);
                }
            }
        } else if self.multiline && self.code_mode == CodeMode::Json && !self.content.is_empty() {
            let next = match self.json_char_offset_at_position(event.position) {
                Some((off, None)) => {
                    let structure = code_editor::analyze_json_structure(&self.content);
                    structure.bracket_at(off).map(|(_, b)| b.clone())
                }
                _ => None,
            };
            if self.hovered_bracket != next {
                self.hovered_bracket = next;
                cx.notify();
            }
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.ensure_cursor_unfolded(offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.ensure_cursor_unfolded(offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds.as_ref() else {
            return self.content.len();
        };
        if self.last_lines.is_empty() {
            return self.content.len();
        }
        if position.y < bounds.top() {
            return 0;
        }
        let line_height = self.last_line_height;
        let line_idx = if line_height > px(0.0) {
            ((position.y - bounds.top()) / line_height).floor().max(0.0) as usize
        } else {
            0
        };
        if line_idx >= self.last_lines.len() {
            return self.content.len();
        }
        let (line_start, line) = &self.last_lines[line_idx];
        let x_offset = if self.multiline {
            position.x - bounds.left()
        } else {
            position.x - bounds.left() + self.scroll_x
        };
        line_start + line.closest_index_for_x(x_offset)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        let clamped = offset.min(self.content.len());
        self.content[..clamped]
            .char_indices()
            .next_back()
            .map(|(idx, _)| idx)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let clamped = offset.min(self.content.len());
        self.content[clamped..]
            .chars()
            .next()
            .map(|ch| clamped + ch.len_utf8())
            .unwrap_or(self.content.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn render_find_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let match_label = if self.find_query.is_empty() {
            "0/0".to_string()
        } else if self.find_matches.is_empty() {
            "0/0".to_string()
        } else {
            format!("{}/{}", self.current_match + 1, self.find_matches.len())
        };

        let mut bar = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(6.0))
            .bg(theme::bg_surface())
            .border_b_1()
            .border_color(theme::border_default())
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            });

        if let Some(find_input) = &self.find_input {
            bar = bar.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(find_input.clone()))
                    .child(
                        div()
                            .text_xs()
                            .min_w(px(36.0))
                            .text_color(theme::text_muted())
                            .child(match_label),
                    )
                    .child(
                        div()
                            .id(("find-prev", cx.entity_id()))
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
                            .id(("find-next", cx.entity_id()))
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
                            .id(("find-close", cx.entity_id()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_find(&CloseFind, window, cx);
                            }))
                            .child(icon(IconName::Close, 12.0, theme::text_muted())),
                    ),
            );
        }

        if self.replace_bar_open
            && let Some(replace_input) = &self.replace_input
        {
            bar = bar.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(replace_input.clone()))
                    .child(
                        div()
                            .id(("replace-one", cx.entity_id()))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| this.replace_current(cx)))
                            .child("Replace"),
                    )
                    .child(
                        div()
                            .id(("replace-all", cx.entity_id()))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_xs()
                            .bg(theme::bg_elevated())
                            .border_1()
                            .border_color(theme::border_default())
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(cx.listener(|this, _, _, cx| this.replace_all(cx)))
                            .child("All"),
                    ),
            );
        }

        bar
    }
}

impl EntityInputHandler for TextInputView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.multiline && range_utf16.is_none() && self.marked_range.is_none() {
            let (updated, cursor) =
                code_editor::smart_insert(&self.content, self.selected_range.clone(), new_text);
            self.apply_raw_edit(updated, cursor..cursor, true, window, cx);
            return;
        }
        self.replace_text_raw(range_utf16, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.push_undo();
        let updated = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        self.content = updated.clone().into();
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(range.start..range.start + new_text.len())
        };
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(updated));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.content.is_empty() || self.last_lines.is_empty() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let ranges: Vec<(usize, usize)> = self
            .last_lines
            .iter()
            .map(|(start, line)| (*start, *start + line.text.len()))
            .collect();
        let line_idx = find_line_index(&ranges, range.start);
        let (line_start, line) = &self.last_lines[line_idx];
        let local_start = range.start.saturating_sub(*line_start).min(line.text.len());
        let local_end = range.end.saturating_sub(*line_start).min(line.text.len());
        let top = bounds.top() + self.last_line_height * line_idx as f32;
        let offset_x = if self.multiline { px(0.0) } else { self.scroll_x };
        Some(Bounds::from_corners(
            point(bounds.left() - offset_x + line.x_for_index(local_start), top),
            point(
                bounds.left() - offset_x + line.x_for_index(local_end),
                top + self.last_line_height,
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local_point = self.last_bounds?.localize(&point)?;
        if self.content.is_empty() || self.last_lines.is_empty() {
            return Some(0);
        }
        let line_idx = if self.last_line_height > px(0.0) {
            (local_point.y / self.last_line_height)
                .floor()
                .max(0.0) as usize
        } else {
            0
        };
        let clamped_idx = line_idx.min(self.last_lines.len() - 1);
        let (line_start, line) = &self.last_lines[clamped_idx];
        let x_offset = if self.multiline {
            local_point.x
        } else {
            local_point.x + self.scroll_x
        };
        let utf8_index = line_start + line.closest_index_for_x(x_offset);
        Some(self.offset_to_utf16(utf8_index.min(self.content.len())))
    }
}

struct TextElement {
    input: Entity<TextInputView>,
}

struct PrepaintState {
    lines: Vec<(usize, ShapedLine)>,
    visible_meta: Vec<(usize, usize, usize, Pixels, bool)>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
    highlights: Vec<PaintQuad>,
    var_highlights: Vec<PaintQuad>,
    match_highlights: Vec<PaintQuad>,
    line_height: Pixels,
    scroll_x: Pixels,
    multiline: bool,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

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
        let input = self.input.read(cx);
        let line_count = if input.multiline {
            if input.code_mode == CodeMode::Json && !input.folded_lines.is_empty() {
                let structure = code_editor::analyze_json_structure(&input.content);
                code_editor::compute_visible_lines(
                    &input.content,
                    &structure.brackets,
                    &input.folded_lines,
                )
                .len()
                .max(1)
            } else {
                line_ranges(&input.content).len().max(1)
            }
        } else {
            1
        };
        let line_height = if input.multiline {
            px(line_height_for_font(input.font_size_px))
        } else {
            window.line_height()
        };
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (line_height * line_count as f32).into();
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
        let input = self.input.read(cx);
        let content = input.content.clone();
        let placeholder = input.placeholder.clone();
        let selected_range = input.selected_range.clone();
        let marked_range = input.marked_range.clone();
        let cursor = input.cursor_offset();
        let multiline = input.multiline;
        let monospace = input.monospace;
        let code_mode = input.code_mode;
        let highlight_variables = input.highlight_variables;
        let known_variables = if highlight_variables {
            input.known_variables.clone()
        } else {
            Vec::new()
        };
        let folded_lines = input.folded_lines.clone();
        let hovered_bracket = input.hovered_bracket.clone();
        let font_size_px = input.font_size_px;
        let mut scroll_x = if multiline { px(0.0) } else { input.scroll_x };
        let find_matches = if input.find_bar_open {
            input.find_matches.clone()
        } else {
            Vec::new()
        };
        let current_match = input.current_match;
        let style = window.text_style();
        let (font_size, line_height) = if multiline {
            (px(font_size_px), px(line_height_for_font(font_size_px)))
        } else {
            (style.font_size.to_pixels(window.rem_size()), window.line_height())
        };
        let mut font = style.font();
        if multiline || monospace {
            font.family = theme::mono_font().into();
        }

        let is_placeholder = content.is_empty();
        let (display_text, text_color) = if is_placeholder {
            (placeholder, theme::text_muted().into())
        } else {
            (content, theme::text_primary().into())
        };

        let active_field = if multiline && !is_placeholder && selected_range.is_empty() {
            code_editor::find_quoted_field_span(&display_text, cursor)
        } else {
            None
        };

        let visible_lines: Vec<code_editor::VisibleFoldLine> = if multiline {
            if !is_placeholder && code_mode == CodeMode::Json {
                let structure = code_editor::analyze_json_structure(&display_text);
                code_editor::compute_visible_lines(&display_text, &structure.brackets, &folded_lines)
            } else {
                line_ranges(&display_text)
                    .into_iter()
                    .enumerate()
                    .map(|(line_idx, (start, end))| code_editor::VisibleFoldLine {
                        line_idx,
                        start,
                        end,
                        fold_pair: None,
                        is_folded: false,
                        fold_summary: None,
                    })
                    .collect()
            }
        } else {
            vec![code_editor::VisibleFoldLine {
                line_idx: 0,
                start: 0,
                end: display_text.len(),
                fold_pair: None,
                is_folded: false,
                fold_summary: None,
            }]
        };

        let mut lines = Vec::with_capacity(visible_lines.len());
        let mut visible_meta = Vec::with_capacity(visible_lines.len());
        let mut selections = Vec::new();
        let mut highlights = Vec::new();
        let mut var_highlights = Vec::new();
        let mut match_highlights = Vec::new();
        let mut cursor_quad = None;

        for (idx, vline) in visible_lines.into_iter().enumerate() {
            let start = vline.start;
            let end = vline.end;
            let slice = &display_text[start..end];
            let base_run = TextRun {
                len: slice.len(),
                font: font.clone(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };

            let has_marked_overlap = !is_placeholder
                && marked_range
                    .as_ref()
                    .is_some_and(|marked| marked.start < end && marked.end > start);
            let var_spans =
                if highlight_variables && !is_placeholder && !has_marked_overlap && !slice.is_empty()
                {
                    code_editor::find_template_var_spans(slice)
                } else {
                    Vec::new()
                };

            let runs = if has_marked_overlap
                && let Some(marked) = marked_range.as_ref()
            {
                let m_start = marked.start.saturating_sub(start);
                let m_end = (marked.end.saturating_sub(start)).min(slice.len());
                vec![
                    TextRun {
                        len: m_start,
                        ..base_run.clone()
                    },
                    TextRun {
                        len: m_end - m_start,
                        underline: Some(UnderlineStyle {
                            color: Some(base_run.color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..base_run.clone()
                    },
                    TextRun {
                        len: slice.len() - m_end,
                        ..base_run
                    },
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect()
            } else if !is_placeholder && code_mode == CodeMode::Json && !slice.is_empty() {
                code_editor::tokenize_json_line(slice)
                    .into_iter()
                    .map(|span| {
                        let abs_pos = start + span.range.start;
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
                            color: color.into(),
                            ..base_run.clone()
                        }
                    })
                    .collect()
            } else if !is_placeholder && code_mode == CodeMode::JavaScript && !slice.is_empty() {
                code_editor::tokenize_js_line(slice)
                    .into_iter()
                    .map(|span| TextRun {
                        len: span.range.len(),
                        color: theme::syntax_color(span.kind).into(),
                        ..base_run.clone()
                    })
                    .collect()
            } else if !var_spans.is_empty() {
                let mut built = Vec::new();
                let mut pos = 0;
                for span in &var_spans {
                    if span.range.start > pos {
                        built.push(TextRun {
                            len: span.range.start - pos,
                            ..base_run.clone()
                        });
                    }
                    let is_defined = known_variables.iter().any(|v| v.key == span.name);
                    let color = if is_defined {
                        theme::var_resolved_color()
                    } else {
                        theme::var_unresolved_color()
                    };
                    built.push(TextRun {
                        len: span.range.len(),
                        color: color.into(),
                        ..base_run.clone()
                    });
                    pos = span.range.end;
                }
                if pos < slice.len() {
                    built.push(TextRun {
                        len: slice.len() - pos,
                        ..base_run
                    });
                }
                built
            } else {
                vec![base_run]
            };

            let mut shaped_text = slice.to_string();
            let mut final_runs = runs;
            if let Some(summary) = &vline.fold_summary {
                shaped_text.push_str(summary);
                final_runs.push(TextRun {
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
                .shape_line(SharedString::from(shaped_text), font_size, &final_runs, None);
            let text_width = shaped.x_for_index(slice.len());
            let top = bounds.top() + line_height * idx as f32;

            if !multiline {
                let visible_width = bounds.size.width;
                let cursor_x = if is_placeholder {
                    px(0.0)
                } else {
                    shaped.x_for_index(cursor)
                };
                if visible_width > px(0.0) {
                    let pad = px(4.0);
                    if cursor_x < scroll_x {
                        scroll_x = (cursor_x - pad).max(px(0.0));
                    } else if cursor_x + px(2.0) > scroll_x + visible_width {
                        scroll_x = (cursor_x + px(2.0) + pad - visible_width).max(px(0.0));
                    }
                    let max_scroll = (shaped.width + px(4.0) - visible_width).max(px(0.0));
                    scroll_x = scroll_x.min(max_scroll);
                } else {
                    scroll_x = px(0.0);
                }
            }
            let draw_left = bounds.left() - scroll_x;

            for span in &var_spans {
                let is_defined = known_variables.iter().any(|v| v.key == span.name);
                let bg = if is_defined {
                    theme::var_resolved_bg()
                } else {
                    theme::var_unresolved_bg()
                };
                var_highlights.push(fill(
                    Bounds::from_corners(
                        point(draw_left + shaped.x_for_index(span.range.start), top),
                        point(
                            draw_left + shaped.x_for_index(span.range.end),
                            top + line_height,
                        ),
                    ),
                    bg,
                ));
            }

            for (m_idx, m_range) in find_matches.iter().enumerate() {
                if m_range.start < end && m_range.end > start {
                    let s = m_range.start.saturating_sub(start);
                    let e = m_range.end.saturating_sub(start).min(slice.len());
                    let bg = if m_idx == current_match {
                        rgba(0xff6c3777)
                    } else {
                        rgba(0xfbbf2438)
                    };
                    match_highlights.push(fill(
                        Bounds::from_corners(
                            point(draw_left + shaped.x_for_index(s), top),
                            point(draw_left + shaped.x_for_index(e), top + line_height),
                        ),
                        bg,
                    ));
                }
            }

            if let Some(field) = active_field.as_ref()
                && field.start < end
                && field.end > start
            {
                let f_start = field.start.saturating_sub(start);
                let f_end = (field.end.saturating_sub(start)).min(slice.len());
                highlights.push(fill(
                    Bounds::from_corners(
                        point(draw_left + shaped.x_for_index(f_start), top),
                        point(
                            draw_left + shaped.x_for_index(f_end),
                            top + line_height,
                        ),
                    ),
                    theme::active_field_bg(),
                ));
            }

            if selected_range.is_empty() {
                if is_placeholder {
                    if idx == 0 {
                        cursor_quad = Some(fill(
                            Bounds::new(
                                point(draw_left, top),
                                size(px(1.5), line_height),
                            ),
                            theme::border_focused(),
                        ));
                    }
                } else if cursor >= start && cursor <= end {
                    let cursor_pos = shaped.x_for_index(cursor - start);
                    cursor_quad = Some(fill(
                        Bounds::new(
                            point(draw_left + cursor_pos, top),
                            size(px(1.5), line_height),
                        ),
                        theme::border_focused(),
                    ));
                }
            } else if !is_placeholder
                && selected_range.start < end
                && selected_range.end > start
            {
                let sel_start = selected_range.start.saturating_sub(start);
                let sel_end = (selected_range.end.saturating_sub(start)).min(slice.len());
                selections.push(fill(
                    Bounds::from_corners(
                        point(draw_left + shaped.x_for_index(sel_start), top),
                        point(
                            draw_left + shaped.x_for_index(sel_end),
                            top + line_height,
                        ),
                    ),
                    theme::selection_bg(),
                ));
            } else if !is_placeholder
                && selected_range.start <= start
                && selected_range.end > end
                && slice.is_empty()
            {
                selections.push(fill(
                    Bounds::new(point(draw_left, top), size(px(6.0), line_height)),
                    theme::selection_bg(),
                ));
            }

            if let Some(bracket) = hovered_bracket.as_ref()
                && !is_placeholder
            {
                for offset in [bracket.open_offset, bracket.close_offset] {
                    if offset >= start && offset < end {
                        let s = offset - start;
                        let e = (s + 1).min(slice.len());
                        match_highlights.push(fill(
                            Bounds::from_corners(
                                point(draw_left + shaped.x_for_index(s), top),
                                point(draw_left + shaped.x_for_index(e), top + line_height),
                            ),
                            theme::bracket_match_bg(),
                        ));
                    }
                }
            }

            lines.push((start, shaped));
            visible_meta.push((vline.line_idx, start, end, text_width, vline.is_folded));
        }

        PrepaintState {
            lines,
            visible_meta,
            cursor: cursor_quad,
            selections,
            highlights,
            var_highlights,
            match_highlights,
            line_height,
            scroll_x,
            multiline,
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
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let lines = std::mem::take(&mut prepaint.lines);
        let visible_meta = std::mem::take(&mut prepaint.visible_meta);
        let line_height = prepaint.line_height;
        let scroll_x = prepaint.scroll_x;
        let is_focused = focus_handle.is_focused(window);
        let mut paint_inner = |window: &mut Window| {
            for match_hl in prepaint.match_highlights.drain(..) {
                window.paint_quad(match_hl);
            }
            for var_hl in prepaint.var_highlights.drain(..) {
                window.paint_quad(var_hl);
            }
            if is_focused {
                for highlight in prepaint.highlights.drain(..) {
                    window.paint_quad(highlight);
                }
            } else {
                prepaint.highlights.clear();
            }
            for selection in prepaint.selections.drain(..) {
                window.paint_quad(selection);
            }
            for (idx, (_, line)) in lines.iter().enumerate() {
                let origin = point(
                    bounds.left() - scroll_x,
                    bounds.top() + line_height * idx as f32,
                );
                line.paint(origin, line_height, TextAlign::Left, None, window, cx)
                    .ok();
            }
            if is_focused
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        };

        if prepaint.multiline {
            paint_inner(window);
        } else {
            let mask = ContentMask { bounds };
            window.with_content_mask(Some(mask), paint_inner);
        }

        self.input.update(cx, |input, _cx| {
            input.last_lines = lines;
            input.last_visible_meta = visible_meta;
            input.last_bounds = Some(bounds);
            input.last_line_height = line_height;
            input.scroll_x = scroll_x;
        });
    }
}

impl Focusable for TextInputView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextInputView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let mut base = div()
            .id(("text-input", cx.entity_id()))
            .flex()
            .w_full()
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .text_sm()
            .line_height(px(20.0))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::move_word_left))
            .on_action(cx.listener(Self::move_word_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::move_line_up))
            .on_action(cx.listener(Self::move_line_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_page_up))
            .on_action(cx.listener(Self::select_page_down))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::backtab))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(Self::open_replace))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::submit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move));

        if !self.borderless {
            base = base
                .rounded(px(6.0))
                .bg(theme::bg_input())
                .border_1()
                .border_color(if is_focused {
                    theme::border_focused()
                } else {
                    theme::border_default()
                });
        }

        if self.multiline {
            let line_height_px = line_height_for_font(self.font_size_px);
            let is_json_mode = self.code_mode == CodeMode::Json;
            let mut gutter = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(if is_json_mode { px(52.0) } else { px(36.0) })
                .pr(px(8.0))
                .mr(px(8.0))
                .border_r_1()
                .border_color(theme::border_default())
                .items_end()
                .text_xs()
                .text_color(theme::gutter_text());
            if is_json_mode {
                let structure = code_editor::analyze_json_structure(&self.content);
                let visible = code_editor::compute_visible_lines(
                    &self.content,
                    &structure.brackets,
                    &self.folded_lines,
                );
                let entity_id = cx.entity_id();
                for vline in visible {
                    let line_idx = vline.line_idx;
                    let mut row = div()
                        .h(px(line_height_px))
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(2.0))
                        .child(format!("{}", line_idx + 1));
                    if vline.fold_pair.is_some() {
                        let is_folded = vline.is_folded;
                        row = row.child(
                            div()
                                .id(SharedString::from(format!("ti-fold-{entity_id}-{line_idx}")))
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
                                    this.toggle_json_fold_line(line_idx, cx);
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
            } else {
                let line_count = line_ranges(&self.content).len().max(1);
                for num in 1..=line_count {
                    gutter = gutter.child(
                        div()
                            .h(px(line_height_px))
                            .flex()
                            .items_center()
                            .child(format!("{num}")),
                    );
                }
            }

            let editor_scroll = div()
                .id(("text-scroll", cx.entity_id()))
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(8.0))
                .flex()
                .flex_row()
                .items_start()
                .overflow_y_scroll()
                .font_family(theme::mono_font())
                .text_size(px(self.font_size_px))
                .line_height(px(line_height_px))
                .child(gutter)
                .child(div().flex_1().min_w_0().child(TextElement { input: cx.entity() }));

            let mut wrapper = base
                .relative()
                .flex_1()
                .min_h_0()
                .h_full()
                .flex_col()
                .overflow_hidden();

            if self.find_bar_open {
                wrapper = wrapper.child(self.render_find_bar(cx));
            }
            wrapper = wrapper.child(editor_scroll);
            if is_focused
                && let Some((items, range)) = self.js_autocomplete_matches()
            {
                let line_idx =
                    find_line_index(&line_ranges(&self.content), self.cursor_offset());
                let popup_top = ((line_idx + 1) as f32 * line_height_px + 12.0).min(180.0);
                let selected_idx = self.autocomplete_index.min(items.len() - 1);
                let entity_id = cx.entity_id();
                let mut popup = div()
                    .id(("js-autocomplete", entity_id))
                    .absolute()
                    .top(px(popup_top))
                    .left(px(52.0))
                    .w(px(340.0))
                    .max_h(px(210.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border_default())
                    .shadow_lg();
                for (idx, item) in items.into_iter().enumerate() {
                    let is_selected = idx == selected_idx;
                    let r = range.clone();
                    popup = popup.child(
                        div()
                            .id(SharedString::from(format!(
                                "js-sugg-{entity_id}-{idx}-{}",
                                item.label
                            )))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(if is_selected {
                                theme::bg_elevated()
                            } else {
                                theme::bg_surface()
                            })
                            .hover(|s| s.bg(theme::bg_elevated()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.apply_js_completion(r.clone(), item, window, cx);
                                    this.focus_handle.focus(window, cx);
                                }),
                            )
                            .child(
                                div()
                                    .font_family(theme::mono_font())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::text_primary())
                                    .child(item.label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(item.detail),
                            ),
                    );
                }
                wrapper = wrapper.child(deferred(popup).with_priority(10));
            }
            wrapper
        } else {
            let (height, pad_x) = if self.compact {
                (rems(1.875), px(8.0))
            } else {
                (rems(2.25), px(10.0))
            };
            base.items_center()
                .min_h(height)
                .px(pad_x)
                .overflow_hidden()
                .child(TextElement { input: cx.entity() })
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    #[gpui::test]
    fn register_key_bindings_parses_all_shortcuts(cx: &mut TestAppContext) {
        cx.update(register_key_bindings);
    }

    #[gpui::test]
    async fn multiline_input_inserts_newline_pastes_and_navigates_lines(cx: &mut TestAppContext) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| TextInputView::new_multiline("Body", cx))
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();

        input.update_in(&mut vcx, |view, window, cx| {
            view.set_text("alpha", cx);
            view.submit(&Submit, window, cx);
            view.replace_text_in_range(None, "beta", window, cx);
            assert_eq!(view.text(), "alpha\nbeta");

            view.up(&Up, window, cx);
            assert_eq!(view.cursor_offset(), 4);

            view.down(&Down, window, cx);
            assert_eq!(view.cursor_offset(), 10);

            cx.write_to_clipboard(ClipboardItem::new_string("x\r\ny".to_string()));
            view.paste(&Paste, window, cx);
            assert_eq!(view.text(), "alpha\nbetax\ny");
        });
    }

    #[gpui::test]
    async fn code_input_auto_closes_indents_tabs_and_backtabs(cx: &mut TestAppContext) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| TextInputView::new_code("JSON", CodeMode::Json, cx))
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();

        input.update_in(&mut vcx, |view, window, cx| {
            view.replace_text_in_range(None, "{", window, cx);
            assert_eq!(view.text(), "{}");
            assert_eq!(view.cursor_offset(), 1);

            view.submit(&Submit, window, cx);
            assert_eq!(view.text(), "{\n  \n}");
            assert_eq!(view.cursor_offset(), 4);

            view.tab(&Tab, window, cx);
            assert_eq!(view.text(), "{\n    \n}");
            assert_eq!(view.cursor_offset(), 6);

            view.backtab(&Backtab, window, cx);
            assert_eq!(view.text(), "{\n  \n}");
            assert_eq!(view.cursor_offset(), 4);
        });
    }

    #[gpui::test]
    async fn code_input_supports_line_copy_cut_move_select_undo_redo_zoom_and_replace(
        cx: &mut TestAppContext,
    ) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| TextInputView::new_code("JSON", CodeMode::Json, cx))
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();

        input.update_in(&mut vcx, |view, window, cx| {
            view.set_text("line1\nline2\nline3", cx);

            view.move_to(7, window, cx);
            view.copy(&Copy, window, cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("line2\n")
            );

            view.move_line_up(&MoveLineUp, window, cx);
            assert_eq!(view.text(), "line2\nline1\nline3");

            view.undo(&Undo, window, cx);
            assert_eq!(view.text(), "line1\nline2\nline3");

            view.redo(&Redo, window, cx);
            assert_eq!(view.text(), "line2\nline1\nline3");

            view.move_line_down(&MoveLineDown, window, cx);
            assert_eq!(view.text(), "line1\nline2\nline3");

            view.move_to(7, window, cx);
            view.select_up(&SelectUp, window, cx);
            assert!(!view.selected_range.is_empty());

            view.move_to(7, window, cx);
            view.cut(&Cut, window, cx);
            assert_eq!(view.text(), "line1\nline3");
            view.undo(&Undo, window, cx);
            assert_eq!(view.text(), "line1\nline2\nline3");

            let initial = view.font_size_px();
            view.zoom_in(&ZoomIn, window, cx);
            assert!(view.font_size_px() > initial);
            view.zoom_out(&ZoomOut, window, cx);
            assert_eq!(view.font_size_px(), initial);

            view.open_replace(&OpenReplace, window, cx);
            view.find_query = "line".to_string();
            view.replace_query = "row".to_string();
            view.refresh_find_matches();
            assert_eq!(view.find_matches.len(), 3);
            view.replace_current(cx);
            assert_eq!(view.text(), "row1\nline2\nline3");
            view.replace_all(cx);
            assert_eq!(view.text(), "row1\nrow2\nrow3");
        });
    }

    #[gpui::test]
    async fn single_line_input_supports_fast_selection_and_variable_autocomplete(
        cx: &mut TestAppContext,
    ) {
        use crate::services::variables::VariableScopeKind;

        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| {
                        let mut input = TextInputView::new_borderless("URL", cx);
                        input.enable_variable_highlighting(cx);
                        input.set_variable_suggestions(
                            vec![
                                VariableSuggestion {
                                    key: "API_HOST".to_string(),
                                    value: "https://host".to_string(),
                                    scope: VariableScopeKind::Collection,
                                },
                                VariableSuggestion {
                                    key: "API_URL".to_string(),
                                    value: "https://api.example.com".to_string(),
                                    scope: VariableScopeKind::Global,
                                },
                            ],
                            cx,
                        );
                        input
                    })
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();
        let submitted = std::sync::Arc::new(std::sync::Mutex::new(false));
        let submitted_flag = submitted.clone();
        let _sub = vcx.update(|_, cx| {
            cx.subscribe(&input, move |_, event, _| {
                if matches!(event, TextInputEvent::Submitted(_)) {
                    *submitted_flag.lock().unwrap() = true;
                }
            })
        });

        input.update_in(&mut vcx, |view, window, cx| {
            view.set_text("https://example.com/users", cx);
            view.select_word_left(&SelectWordLeft, window, cx);
            assert_eq!(&view.text()[view.selected_range.clone()], "users");

            view.move_to(0, window, cx);
            view.select_word_right(&SelectWordRight, window, cx);
            assert_eq!(&view.text()[view.selected_range.clone()], "https");

            view.move_to(8, window, cx);
            view.select_end(&SelectEnd, window, cx);
            assert_eq!(&view.text()[view.selected_range.clone()], "example.com/users");

            view.move_to(8, window, cx);
            view.select_home(&SelectHome, window, cx);
            assert_eq!(&view.text()[view.selected_range.clone()], "https://");

            view.move_to(0, window, cx);
            view.select_page_down(&SelectPageDown, window, cx);
            assert_eq!(view.selected_range, 0..view.text().len());

            view.move_to(view.text().len(), window, cx);
            view.select_page_up(&SelectPageUp, window, cx);
            assert_eq!(view.selected_range, 0..view.text().len());

            view.set_text("{{API", cx);
            view.down(&Down, window, cx);
            view.submit(&Submit, window, cx);
            assert_eq!(view.text(), "{{API_URL}}");

            view.move_to(6, window, cx);
            view.tab(&Tab, window, cx);
            assert_eq!(view.text(), "{{API_HOST}}");

            view.move_to(6, window, cx);
            view.down(&Down, window, cx);
            view.tab(&Tab, window, cx);
            assert_eq!(view.text(), "{{API_URL}}");
        });

        assert!(!*submitted.lock().unwrap());
    }

    #[gpui::test]
    async fn tab_navigation_emits_tab_events_without_breaking_arrows(cx: &mut TestAppContext) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| {
                        let mut input = TextInputView::new_compact("Key", cx);
                        input.enable_tab_navigation(cx);
                        input
                    })
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let events_ref = events.clone();
        let _sub = vcx.update(|_, cx| {
            cx.subscribe(&input, move |_, event, _| {
                events_ref.lock().unwrap().push(event.clone());
            })
        });

        input.update_in(&mut vcx, |view, window, cx| {
            view.set_text("abc", cx);
            view.left(&Left, window, cx);
            assert_eq!(view.cursor_offset(), 2);
            view.right(&Right, window, cx);
            assert_eq!(view.cursor_offset(), 3);
            view.tab(&Tab, window, cx);
            view.backtab(&Backtab, window, cx);
        });

        let captured = events.lock().unwrap().clone();
        assert_eq!(captured, vec![TextInputEvent::TabNext, TextInputEvent::TabPrev]);
    }

    #[gpui::test]
    async fn js_script_autocomplete_suggests_and_inserts_on_tab(cx: &mut TestAppContext) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| TextInputView::new_code("Script", CodeMode::JavaScript, cx))
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();

        input.update_in(&mut vcx, |view, window, cx| {
            view.set_text("pm.glob", cx);
            let suggestions = view.active_js_completions().unwrap();
            assert!(suggestions.contains(&"pm.globals.get"));
            view.tab(&Tab, window, cx);
            assert_eq!(view.text(), "pm.globals.get('')");
            assert_eq!(view.cursor_offset(), 16);

            view.set_text("const x = 'pm.glob", cx);
            assert!(view.active_js_completions().is_none());
        });
    }

    #[gpui::test]
    async fn json_code_input_folds_and_unfolds_objects_and_arrays(cx: &mut TestAppContext) {
        let window = cx
            .update(|cx| {
                cx.open_window(Default::default(), |_, cx| {
                    cx.new(|cx| TextInputView::new_code("JSON", CodeMode::Json, cx))
                })
            })
            .await
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        let input = window.root(&mut vcx).unwrap();
        let sample = "{\n  \"a\": {\n    \"x\": 1\n  },\n  \"b\": [\n    1,\n    2\n  ]\n}";

        input.update(&mut vcx, |view, cx| {
            view.set_text(sample, cx);
            assert_eq!(view.visible_line_count(), 9);
            view.toggle_fold_line(1, cx);
            assert_eq!(view.folded_lines_count(), 1);
            assert_eq!(view.visible_line_count(), 7);
            view.toggle_fold_line(1, cx);
            assert_eq!(view.folded_lines_count(), 0);
            assert_eq!(view.visible_line_count(), 9);

            view.toggle_fold_line(0, cx);
            assert_eq!(view.visible_line_count(), 1);
            view.set_text("{}", cx);
            assert_eq!(view.folded_lines_count(), 0);
        });
    }
}
