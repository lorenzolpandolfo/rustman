use gpui::{
    AnyElement, Context, Entity, EventEmitter, Render, SharedString, Subscription, Window, div,
    prelude::*, px, rems,
};

use crate::components::button::{Button, ButtonVariant};
use crate::components::method_badge::MethodBadge;
use crate::components::status_badge::StatusBadge;
use crate::components::theme;
use crate::models::runner::{RunnerItemResult, RunnerItemStatus};
use crate::services::code_editor;
use crate::state::collections::CollectionsState;
use crate::state::runner::RunnerState;
use crate::state::variables::VariablesState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerViewEvent {
    Closed,
}

pub struct RunnerView {
    runner_state: Entity<RunnerState>,
    collections_state: Entity<CollectionsState>,
    variables_state: Entity<VariablesState>,
    _subscription: Subscription,
}

impl EventEmitter<RunnerViewEvent> for RunnerView {}

impl RunnerView {
    pub fn new(
        runner_state: Entity<RunnerState>,
        collections_state: Entity<CollectionsState>,
        variables_state: Entity<VariablesState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&runner_state, |_, _, cx| cx.notify());
        Self {
            runner_state,
            collections_state,
            variables_state,
            _subscription: subscription,
        }
    }

    fn toggle_run(&mut self, cx: &mut Context<Self>) {
        let is_running = self.runner_state.read(cx).is_running();
        if is_running {
            self.runner_state.update(cx, |r, cx| r.cancel(cx));
            return;
        }
        let (col_id, folder_id) = {
            let r = self.runner_state.read(cx);
            (
                r.collection_id().map(ToOwned::to_owned),
                r.folder_id().map(ToOwned::to_owned),
            )
        };
        let Some(col_id) = col_id else {
            return;
        };
        let Some(collection) = self
            .collections_state
            .read(cx)
            .collection(&col_id)
            .cloned()
        else {
            return;
        };
        let globals = self.variables_state.read(cx).globals().to_vec();
        self.runner_state.update(cx, |r, cx| {
            r.start_run(collection, folder_id, globals, cx);
        });
    }

    fn render_status_pill(item: &RunnerItemResult) -> AnyElement {
        match item.status {
            RunnerItemStatus::Pending => div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(theme::bg_elevated())
                .text_xs()
                .text_color(theme::text_muted())
                .child("PENDING")
                .into_any_element(),
            RunnerItemStatus::Running => div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(theme::active_field_bg())
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme::accent_postman())
                .child("RUNNING")
                .into_any_element(),
            RunnerItemStatus::Skipped => div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(theme::bg_elevated())
                .text_xs()
                .text_color(theme::gutter_text())
                .child("SKIPPED")
                .into_any_element(),
            RunnerItemStatus::Passed | RunnerItemStatus::Failed => {
                if let Some(code) = item.http_status {
                    StatusBadge::new(code, item.status_text.clone().unwrap_or_default())
                        .into_any_element()
                } else {
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme::danger_bg())
                        .text_xs()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme::danger())
                        .child("ERR")
                        .into_any_element()
                }
            }
        }
    }

    fn render_selected_response(
        &self,
        item: Option<&RunnerItemResult>,
        round_bottom_right: bool,
    ) -> AnyElement {
        let Some(item) = item else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("Select a request row above to inspect its response.")
                .into_any_element();
        };

        if let Some(err) = &item.error {
            return div()
                .flex_1()
                .p(px(14.0))
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(6.0))
                        .bg(theme::danger_bg())
                        .border_1()
                        .border_color(theme::danger())
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(err.clone()),
                )
                .into_any_element();
        }

        let Some(resp) = &item.response else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("No response captured yet.")
                .into_any_element();
        };

        let mut script_summary = div().flex().flex_col().gap(px(4.0));
        if !item.script_report.is_empty() {
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .py(px(8.0))
                .bg(theme::bg_surface())
                .border_b_1()
                .border_color(theme::border_default())
                .text_xs();
            for err in &item.script_report.errors {
                panel = panel.child(
                    div()
                        .text_color(theme::danger())
                        .child(format!("Script error: {err}")),
                );
            }
            for test in &item.script_report.tests {
                panel = panel.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(if test.passed {
                                    theme::status_color(200)
                                } else {
                                    theme::danger()
                                })
                                .child(if test.passed { "PASS" } else { "FAIL" }),
                        )
                        .child(
                            div()
                                .text_color(theme::text_primary())
                                .child(test.name.clone()),
                        ),
                );
            }
            for log in &item.script_report.logs {
                panel = panel.child(
                    div()
                        .font_family(theme::mono_font())
                        .text_color(theme::text_muted())
                        .child(format!("[{}] {}", log.level, log.message)),
                );
            }
            script_summary = script_summary.child(panel);
        }

        let formatted = resp.formatted_body();
        let is_json = serde_json::from_str::<serde_json::Value>(&resp.body_text).is_ok();
        let mut body_scroll = div()
            .id("runner-response-scroll")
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
        let _ = round_bottom_right;

        for (idx, line) in formatted.split('\n').enumerate() {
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

            body_scroll = body_scroll.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_start()
                    .min_h(rems(1.25))
                    .child(
                        div()
                            .w(px(34.0))
                            .flex_shrink_0()
                            .pr(px(8.0))
                            .mr(px(8.0))
                            .border_r_1()
                            .border_color(theme::border_default())
                            .flex()
                            .justify_end()
                            .text_xs()
                            .text_color(theme::gutter_text())
                            .child(format!("{}", idx + 1)),
                    )
                    .child(row),
            );
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(14.0))
                    .py(px(6.0))
                    .bg(theme::bg_surface())
                    .border_b_1()
                    .border_color(theme::border_default())
                    .text_xs()
                    .child(MethodBadge::new(item.method))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child(item.request_name.clone()),
                    )
                    .child(StatusBadge::new(resp.status, resp.status_text.clone()))
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(format!("{} ms · {}", resp.duration_ms, resp.formatted_size())),
                    ),
            )
            .child(script_summary)
            .child(body_scroll)
            .into_any_element()
    }
}

impl Render for RunnerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let round_bottom_right = theme::should_round_window(window);
        let (
            target_name,
            stop_on_error,
            is_running,
            results,
            selected_index,
            total_ms,
            passed,
            failed,
            skipped,
        ) = {
            let r = self.runner_state.read(cx);
            (
                r.target_name().to_string(),
                r.stop_on_error(),
                r.is_running(),
                r.results().to_vec(),
                r.selected_index(),
                r.total_duration_ms(),
                r.passed_count(),
                r.failed_count(),
                r.skipped_count(),
            )
        };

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
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::text_primary())
                            .child(format!("Runner: {target_name}")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("runner-stop-on-error")
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(if stop_on_error {
                                        theme::active_field_bg()
                                    } else {
                                        theme::bg_elevated()
                                    })
                                    .border_1()
                                    .border_color(if stop_on_error {
                                        theme::accent_postman()
                                    } else {
                                        theme::border_default()
                                    })
                                    .text_color(theme::text_primary())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.runner_state.update(cx, |r, cx| {
                                            r.set_stop_on_error(!r.stop_on_error(), cx);
                                        });
                                    }))
                                    .child(if stop_on_error {
                                        "Stop on error: ON"
                                    } else {
                                        "Stop on error: OFF"
                                    }),
                            )
                            .child(
                                Button::new(
                                    "runner-start-cancel",
                                    if is_running { "Cancel" } else { "Run" },
                                )
                                .variant(if is_running {
                                    ButtonVariant::Danger
                                } else {
                                    ButtonVariant::Primary
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_run(cx);
                                })),
                            )
                            .child(
                                div()
                                    .id("runner-close-btn")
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.runner_state.update(cx, |r, cx| r.cancel(cx));
                                        cx.emit(RunnerViewEvent::Closed);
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
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(format!("{} requests", results.len())),
                    )
                    .child(
                        div()
                            .text_color(theme::status_color(200))
                            .child(format!("Passed: {passed}")),
                    )
                    .child(
                        div()
                            .text_color(theme::danger())
                            .child(format!("Failed: {failed}")),
                    )
                    .child(
                        div()
                            .text_color(theme::gutter_text())
                            .child(format!("Skipped: {skipped}")),
                    )
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(format!("Total: {total_ms} ms")),
                    ),
            );

        let mut list = div()
            .id("runner-items-scroll")
            .h(px(280.0))
            .flex_shrink_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(10.0))
            .border_b_1()
            .border_color(theme::border_default());

        if results.is_empty() {
            list = list.child(
                div()
                    .p(px(16.0))
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("No requests in this folder or collection."),
            );
        } else {
            for (idx, item) in results.iter().enumerate() {
                let is_selected = selected_index == Some(idx);
                let breadcrumb = if item.folder_path.is_empty() {
                    String::new()
                } else {
                    format!("{} / ", item.folder_path.join(" / "))
                };
                let duration = item
                    .duration_ms
                    .map(|ms| format!("{ms} ms"))
                    .unwrap_or_default();

                list = list.child(
                    div()
                        .id(SharedString::from(format!("runner-row-{idx}-{}", item.request_id)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(if is_selected {
                            theme::bg_elevated()
                        } else {
                            theme::bg_surface()
                        })
                        .border_1()
                        .border_color(if is_selected {
                            theme::accent_postman()
                        } else {
                            theme::border_default()
                        })
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.runner_state
                                .update(cx, |r, cx| r.select_result(idx, cx));
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .w(px(22.0))
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(theme::gutter_text())
                                        .child(format!("{}.", idx + 1)),
                                )
                                .child(MethodBadge::new(item.method))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .flex_shrink_0()
                                        .child(format!("{breadcrumb}{}", item.request_name)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(item.url.clone()),
                                ),
                        )
                        .child({
                            let mut right = div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .flex_shrink_0();
                            if !item.script_report.tests.is_empty() {
                                let ok = item.script_report.failed_tests() == 0
                                    && item.script_report.errors.is_empty();
                                right = right.child(
                                    div()
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(3.0))
                                        .bg(theme::bg_input())
                                        .text_xs()
                                        .text_color(if ok {
                                            theme::status_color(200)
                                        } else {
                                            theme::danger()
                                        })
                                        .child(format!(
                                            "{}/{} tests",
                                            item.script_report.passed_tests(),
                                            item.script_report.tests.len()
                                        )),
                                );
                            }
                            right
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(duration),
                                )
                                .child(Self::render_status_pill(item))
                        }),
                );
            }
        }

        let selected_item = selected_index.and_then(|idx| results.get(idx));

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(list)
            .child(self.render_selected_response(selected_item, round_bottom_right))
    }
}
