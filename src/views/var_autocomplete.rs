use gpui::{
    AnyElement, App, Entity, Focusable, MouseButton, SharedString, Window, deferred, div,
    prelude::*, px,
};

use crate::components::theme;
use crate::services::variables::VariableScopeKind;
use crate::views::text_input::TextInputView;

pub fn format_autocomplete_value_preview(value: &str) -> String {
    let single_line: String = value
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let mut chars = single_line.chars();
    let prefix: String = chars.by_ref().take(14).collect();
    if let Some(fifteenth) = chars.next() {
        if chars.next().is_some() {
            format!("{prefix}…")
        } else {
            format!("{prefix}{fifteenth}")
        }
    } else {
        prefix
    }
}

pub fn render_var_autocomplete_popup(
    id_prefix: impl Into<SharedString>,
    top_offset: f32,
    left_offset: f32,
    input: Entity<TextInputView>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let (suggestions, selected_idx, replace_range) = input.read(cx).active_autocomplete(window)?;
    let prefix = id_prefix.into();

    let mut popup = div()
        .id(SharedString::from(format!("{prefix}-var-autocomplete")))
        .absolute()
        .top(px(top_offset))
        .left(px(left_offset))
        .w(px(380.0))
        .max_h(px(220.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .p(px(4.0))
        .rounded(px(6.0))
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_default())
        .shadow_lg();

    for (idx, suggestion) in suggestions.into_iter().enumerate() {
        let is_selected = idx == selected_idx;
        let (scope_label, scope_color) = match suggestion.scope {
            VariableScopeKind::Collection => ("Collection", theme::accent_postman()),
            VariableScopeKind::Global => ("Global", theme::accent_primary()),
        };
        let key = suggestion.key.clone();
        let range = replace_range.clone();
        let target_input = input.clone();
        popup = popup.child(
            div()
                .id(SharedString::from(format!("{prefix}-sugg-{idx}-{key}")))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(if is_selected {
                    theme::bg_elevated()
                } else {
                    theme::bg_surface()
                })
                .hover(|s| s.bg(theme::bg_elevated()))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    target_input.update(cx, |input, cx| {
                        input.apply_template_completion(range.clone(), &key, window, cx);
                    });
                    target_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                })
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::var_resolved_color())
                        .flex_shrink_0()
                        .child(format!("{{{{{}}}}}", suggestion.key)),
                )
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(theme::bg_input())
                        .border_1()
                        .border_color(scope_color)
                        .text_xs()
                        .text_color(scope_color)
                        .flex_shrink_0()
                        .child(scope_label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_family(theme::mono_font())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(format_autocomplete_value_preview(&suggestion.value)),
                ),
        );
    }

    Some(deferred(popup).with_priority(10).into_any_element())
}
