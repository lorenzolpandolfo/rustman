use gpui::{
    AnyElement, ClipboardItem, Context, Entity, EventEmitter, MouseButton, MouseDownEvent, Pixels,
    Point, Render, SharedString, Subscription, Window, div, prelude::*, px, rems,
};

use crate::components::icons::{IconName, icon};
use crate::components::status_badge::StatusBadge;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::http::HttpResponseData;
use crate::models::script::ScriptRunReport;
use crate::services::code_editor;
use crate::state::request::RequestState;

#[derive(Debug, Clone)]
pub enum ResponsePanelEvent {
    OpenValueContextMenu {
        position: Point<Pixels>,
        value: String,
    },
}

pub(crate) fn decode_json_quoted_token(raw: &str) -> Option<String> {
    serde_json::from_str::<String>(raw).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseTab {
    Body,
    Headers,
    TestsAndConsole,
}

pub struct ResponsePanelView {
    request_state: Entity<RequestState>,
    active_tab: ResponseTab,
    _subscription: Subscription,
}

impl EventEmitter<ResponsePanelEvent> for ResponsePanelView {}

impl ResponsePanelView {
    pub fn new(request_state: Entity<RequestState>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&request_state, |_, _, cx| cx.notify());
        Self {
            request_state,
            active_tab: ResponseTab::Body,
            _subscription: subscription,
        }
    }

    fn set_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_tab = match index {
            0 => ResponseTab::Body,
            1 => ResponseTab::Headers,
            _ => ResponseTab::TestsAndConsole,
        };
        cx.notify();
    }

    fn tests_tab_label(report: &ScriptRunReport) -> gpui::SharedString {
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

    fn render_body_lines(
        &self,
        response: &HttpResponseData,
        _round_bottom_right: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let formatted = response.formatted_body();
        let is_json = serde_json::from_str::<serde_json::Value>(&response.body_text).is_ok();

        let mut container = div()
            .id("response-body-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(12.0))
            .rounded_b(px(11.0))
            .bg(theme::bg_input())
            .text_sm()
            .line_height(rems(1.25))
            .font_family(theme::mono_font());

        for (idx, line) in formatted.split('\n').enumerate() {
            let line_num = div()
                .w(px(38.0))
                .flex_shrink_0()
                .pr(px(10.0))
                .mr(px(10.0))
                .border_r_1()
                .border_color(theme::border_default())
                .flex()
                .justify_end()
                .text_xs()
                .text_color(theme::gutter_text())
                .child(format!("{}", idx + 1));

            let mut text_row = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start();

            if is_json && !line.is_empty() {
                for (span_idx, span) in code_editor::tokenize_json_line(line).into_iter().enumerate()
                {
                    let slice = &line[span.range];
                    let color = theme::syntax_color(span.kind);
                    let is_quoted = matches!(
                        span.kind,
                        code_editor::SyntaxTokenKind::JsonString
                            | code_editor::SyntaxTokenKind::JsonKey
                    );
                    if is_quoted && let Some(decoded) = decode_json_quoted_token(slice) {
                        text_row = text_row.child(
                            div()
                                .id(SharedString::from(format!("resp-tok-{idx}-{span_idx}")))
                                .max_w_full()
                                .min_w_0()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .text_color(color)
                                .hover(|s| s.bg(theme::active_field_bg()))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        cx.emit(ResponsePanelEvent::OpenValueContextMenu {
                                            position: event.position,
                                            value: decoded.clone(),
                                        });
                                    }),
                                )
                                .child(slice.to_string()),
                        );
                    } else {
                        text_row = text_row.child(
                            div()
                                .max_w_full()
                                .min_w_0()
                                .text_color(color)
                                .child(slice.to_string()),
                        );
                    }
                }
            } else {
                text_row = text_row.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_color(theme::text_primary())
                        .child(line.to_string()),
                );
            }

            container = container.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_start()
                    .min_h(rems(1.25))
                    .child(line_num)
                    .child(text_row),
            );
        }

        container
    }

    fn render_response(
        &self,
        response: &HttpResponseData,
        report: &ScriptRunReport,
        round_bottom_right: bool,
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
        let body_to_copy = response.formatted_body();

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
            .child(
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
                    .border_color(theme::border_default())
                    .text_color(theme::text_primary())
                    .hover(|style| style.bg(theme::border_default()))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(body_to_copy.clone()));
                    })
                    .child(icon(IconName::Copy, 12.0, theme::text_muted()))
                    .child("Copy"),
            );

        let view = cx.entity().clone();
        let tab_bar = TabBar::new(tabs, active_index).on_select(move |idx, _, cx| {
            view.update(cx, |this, cx| {
                this.set_tab(idx, cx);
            });
        });

        let content = match self.active_tab {
            ResponseTab::Body => self
                .render_body_lines(response, round_bottom_right, cx)
                .into_any_element(),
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

                for header in &response.headers {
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
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(theme::text_primary())
                                    .child(header.value.clone()),
                            ),
                    );
                }

                list.into_any_element()
            }
            ResponseTab::TestsAndConsole => Self::render_script_report(report),
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(meta_bar)
            .child(tab_bar)
            .child(content)
    }
}

impl Render for ResponsePanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let round_bottom_right = theme::should_round_window(window);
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
            self.render_response(&response, &report, round_bottom_right, cx)
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Enter a URL and click Send (or press Ctrl+O to import a cURL command).")
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::decode_json_quoted_token;

    #[test]
    fn decodes_json_quoted_tokens_and_rejects_unquoted_values() {
        assert_eq!(decode_json_quoted_token("\"hello\""), Some("hello".to_string()));
        assert_eq!(
            decode_json_quoted_token("\"line1\\n\\\"quoted\\\"\\\\\\u0041\""),
            Some("line1\n\"quoted\"\\A".to_string())
        );
        assert_eq!(decode_json_quoted_token("\"\""), Some(String::new()));
        assert_eq!(decode_json_quoted_token("123"), None);
        assert_eq!(decode_json_quoted_token("true"), None);
        assert_eq!(decode_json_quoted_token("null"), None);
        assert_eq!(decode_json_quoted_token(":"), None);
    }
}
