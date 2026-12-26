use gpui::{
    AnyElement, ClipboardItem, Context, Entity, EventEmitter, Render, SharedString, Subscription,
    Window, div, prelude::*, px, rems,
};

use crate::components::icons::{IconName, icon};
use crate::components::method_badge::MethodBadge;
use crate::components::status_badge::StatusBadge;
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::models::history::{HistoryEntry, format_timestamp_utc};
use crate::models::http::{FormDataFieldType, HttpHeader, HttpResponseData, RequestBody};
use crate::services::code_editor;
use crate::state::history::HistoryState;

#[derive(Debug, Clone)]
pub enum HistoryDetailEvent {
    ReopenInEditor(HistoryEntry),
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryDetailTab {
    Response,
    Request,
}

pub struct HistoryDetailView {
    history_state: Entity<HistoryState>,
    active_tab: HistoryDetailTab,
    _subscription: Subscription,
}

impl EventEmitter<HistoryDetailEvent> for HistoryDetailView {}

impl HistoryDetailView {
    pub fn new(history_state: Entity<HistoryState>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&history_state, |_, _, cx| cx.notify());
        Self {
            history_state,
            active_tab: HistoryDetailTab::Response,
            _subscription: subscription,
        }
    }

    fn set_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_tab = if index == 0 {
            HistoryDetailTab::Response
        } else {
            HistoryDetailTab::Request
        };
        cx.notify();
    }

    fn render_code_block(id: &'static str, text: &str, is_json: bool) -> AnyElement {
        let mut container = div()
            .id(SharedString::from(id))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(12.0))
            .rounded(px(6.0))
            .bg(theme::bg_input())
            .border_1()
            .border_color(theme::border_default())
            .text_sm()
            .line_height(rems(1.25))
            .font_family(theme::mono_font());

        for (idx, line) in text.split('\n').enumerate() {
            let line_num = div()
                .w(px(36.0))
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

            let mut row = div().flex_1().min_w_0().flex().flex_row().flex_wrap();
            if is_json && !line.is_empty() {
                for span in code_editor::tokenize_json_line(line) {
                    row = row.child(
                        div()
                            .max_w_full()
                            .min_w_0()
                            .text_color(theme::syntax_color(span.kind))
                            .child(line[span.range].to_string()),
                    );
                }
            } else {
                row = row.child(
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
                    .child(row),
            );
        }

        container.into_any_element()
    }

    fn render_headers_list(headers: &[HttpHeader]) -> AnyElement {
        if headers.is_empty() {
            return div()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No headers.")
                .into_any_element();
        }
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .font_family(theme::mono_font());
        for header in headers {
            list = list.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(theme::bg_surface())
                    .border_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .child(
                        div()
                            .w(px(200.0))
                            .max_w_full()
                            .min_w_0()
                            .flex_shrink_0()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::syntax_color(code_editor::SyntaxTokenKind::JsonKey))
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

    fn render_response_tab(&self, entry: &HistoryEntry, response: Option<&HttpResponseData>) -> AnyElement {
        let Some(resp) = response else {
            let msg = entry
                .summary
                .error
                .clone()
                .unwrap_or_else(|| "Request failed without a response.".to_string());
            return div()
                .flex_1()
                .p(px(16.0))
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(6.0))
                        .bg(theme::danger_bg())
                        .border_1()
                        .border_color(theme::danger())
                        .text_sm()
                        .text_color(theme::text_primary())
                        .child(msg),
                )
                .into_any_element();
        };

        let formatted = resp.formatted_body();
        let is_json = serde_json::from_str::<serde_json::Value>(&resp.body_text).is_ok();
        let body_to_copy = formatted.clone();

        let mut content = div()
            .id("history-response-tab")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(14.0));

        if entry.body_truncated {
            content = content.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(theme::danger_bg())
                    .border_1()
                    .border_color(theme::accent_postman())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .child("Response body was truncated to 1 MB when saved to local history."),
            );
        }

        content = content
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_muted())
                            .child("BODY"),
                    )
                    .child(
                        div()
                            .id("history-copy-body")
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
                            .hover(|s| s.bg(theme::border_default()))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    body_to_copy.clone(),
                                ));
                            })
                            .child(icon(IconName::Copy, 12.0, theme::text_muted()))
                            .child("Copy"),
                    ),
            )
            .child(
                div()
                    .h(px(260.0))
                    .flex()
                    .flex_col()
                    .child(Self::render_code_block(
                        "history-response-body-scroll",
                        &formatted,
                        is_json,
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(format!("HEADERS ({})", resp.headers.len())),
            )
            .child(Self::render_headers_list(&resp.headers));

        content.into_any_element()
    }

    fn render_request_tab(&self, entry: &HistoryEntry) -> AnyElement {
        let req = &entry.resolved_request;
        let body_section = match &req.body {
            RequestBody::None => div()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No request body.")
                .into_any_element(),
            RequestBody::Raw { content, .. } => {
                let (text, is_json) = match serde_json::from_str::<serde_json::Value>(content) {
                    Ok(v) => (
                        serde_json::to_string_pretty(&v).unwrap_or_else(|_| content.clone()),
                        true,
                    ),
                    Err(_) => (content.clone(), false),
                };
                div()
                    .h(px(240.0))
                    .flex()
                    .flex_col()
                    .child(Self::render_code_block(
                        "history-request-body-scroll",
                        &text,
                        is_json,
                    ))
                    .into_any_element()
            }
            RequestBody::FormUrlEncoded(items) => {
                let headers: Vec<HttpHeader> = items
                    .iter()
                    .filter(|i| i.is_active())
                    .map(|i| HttpHeader {
                        name: i.key.clone(),
                        value: i.value.clone(),
                    })
                    .collect();
                Self::render_headers_list(&headers)
            }
            RequestBody::FormData(fields) => {
                let headers: Vec<HttpHeader> = fields
                    .iter()
                    .filter(|f| f.is_active())
                    .map(|f| HttpHeader {
                        name: f.key.clone(),
                        value: match f.field_type {
                            FormDataFieldType::Text => f.value.clone(),
                            FormDataFieldType::File => format!("[File] {}", f.value),
                        },
                    })
                    .collect();
                Self::render_headers_list(&headers)
            }
            RequestBody::Binary { file_path } => div()
                .text_xs()
                .text_color(theme::text_primary())
                .child(
                    file_path
                        .as_ref()
                        .map(|p| format!("[Binary] {}", p.display()))
                        .unwrap_or_else(|| "[Binary] (no file)".to_string()),
                )
                .into_any_element(),
            RequestBody::GraphQL { query, variables } => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .h(px(160.0))
                        .flex()
                        .flex_col()
                        .child(Self::render_code_block(
                            "history-request-gql-query",
                            query,
                            false,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("GraphQL Variables"),
                )
                .child(
                    div()
                        .h(px(100.0))
                        .flex()
                        .flex_col()
                        .child(Self::render_code_block(
                            "history-request-gql-vars",
                            variables,
                            true,
                        )),
                )
                .into_any_element(),
        };

        div()
            .id("history-request-tab")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(14.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme::bg_input())
                    .border_1()
                    .border_color(theme::border_default())
                    .child(MethodBadge::new(req.method))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme::text_primary())
                            .child(req.url.clone()),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(format!("HEADERS ({})", req.headers.len())),
            )
            .child(Self::render_headers_list(&req.headers))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child("BODY"),
            )
            .child(body_section)
            .into_any_element()
    }
}

impl Render for HistoryDetailView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (is_loading, error, entry) = {
            let state = self.history_state.read(cx);
            (
                state.is_loading_entry(),
                state.error().map(ToOwned::to_owned),
                state.selected_entry().cloned(),
            )
        };

        let body = if is_loading {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Loading history entry...")
                .into_any_element()
        } else if let Some(entry) = entry {
            let reopen_entry = entry.clone();
            let status_el = if let Some(resp) = &entry.response {
                StatusBadge::new(resp.status, resp.status_text.clone()).into_any_element()
            } else {
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(theme::danger_bg())
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::danger())
                    .child("ERROR")
                    .into_any_element()
            };
            let meta_duration = entry
                .summary
                .duration_ms
                .map(|ms| format!("{ms} ms"))
                .unwrap_or_else(|| "-".to_string());
            let meta_size = entry
                .response
                .as_ref()
                .map(HttpResponseData::formatted_size)
                .unwrap_or_else(|| "-".to_string());
            let meta_time = format_timestamp_utc(entry.summary.timestamp_ms);

            let header = div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(14.0))
                .bg(theme::bg_surface())
                .border_b_1()
                .border_color(theme::border_default())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .flex_1()
                                .min_w_0()
                                .child(MethodBadge::new(entry.summary.method))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .child(entry.summary.url.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("history-open-in-editor")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .bg(theme::accent_primary())
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .hover(|s| s.bg(theme::accent_primary_hover()))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(HistoryDetailEvent::ReopenInEditor(
                                                reopen_entry.clone(),
                                            ));
                                        }))
                                        .child("Open in Editor"),
                                )
                                .child(
                                    div()
                                        .id("history-detail-close")
                                        .px(px(8.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .bg(theme::bg_elevated())
                                        .border_1()
                                        .border_color(theme::border_default())
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .hover(|s| s.text_color(theme::text_primary()))
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            cx.emit(HistoryDetailEvent::Closed);
                                        }))
                                        .child("Close"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(status_el)
                        .child(meta_duration)
                        .child(meta_size)
                        .child(format!("{meta_time} UTC"))
                        .child(entry.summary.request_name.clone()),
                );

            let active_idx = match self.active_tab {
                HistoryDetailTab::Response => 0,
                HistoryDetailTab::Request => 1,
            };
            let view = cx.entity().clone();
            let tabs = TabBar::new(vec!["Response".into(), "Request".into()], active_idx)
                .on_select(move |idx, _, cx| {
                    view.update(cx, |this, cx| this.set_tab(idx, cx));
                });

            let tab_content = match self.active_tab {
                HistoryDetailTab::Response => {
                    self.render_response_tab(&entry, entry.response.as_ref())
                }
                HistoryDetailTab::Request => self.render_request_tab(&entry),
            };

            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(header)
                .child(tabs)
                .child(tab_content)
                .into_any_element()
        } else if let Some(err) = error {
            div()
                .flex_1()
                .p(px(16.0))
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(6.0))
                        .bg(theme::danger_bg())
                        .border_1()
                        .border_color(theme::danger())
                        .text_sm()
                        .text_color(theme::text_primary())
                        .child(err),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme::text_muted())
                .child("Select a history entry to inspect its request and response.")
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
