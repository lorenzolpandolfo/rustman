use gpui::{
    Context, Entity, EventEmitter, Focusable, MouseButton, Render, Window, actions, div,
    prelude::*, px,
};

use crate::components::button::{Button, ButtonVariant};
use crate::components::icons::{IconName, icon};
use crate::components::theme;
use crate::state::collections::CollectionsState;
use crate::state::request::RequestState;
use crate::views::text_input::{CodeMode, TextInputView};

actions!(curl_modal, [ConfirmCurlImport]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurlImportModalEvent {
    Closed,
    Imported,
    ImportedCollection,
    PromptImportCollectionFile,
}

pub struct CurlImportModalView {
    collections_state: Entity<CollectionsState>,
    request_state: Entity<RequestState>,
    input: Entity<TextInputView>,
    error: Option<String>,
}

impl EventEmitter<CurlImportModalEvent> for CurlImportModalView {}

impl CurlImportModalView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        request_state: Entity<RequestState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextInputView::new_code(
                "Paste a cURL command or JSON Collection",
                CodeMode::Plain,
                cx,
            )
        });
        input.read(cx).focus_handle(cx).focus(window, cx);
        Self {
            collections_state,
            request_state,
            input,
            error: None,
        }
    }

    #[cfg(test)]
    pub fn set_text_for_import(&mut self, text: String, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    pub fn import(&mut self, cx: &mut Context<Self>) {
        let raw = self.input.read(cx).text().to_string();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.error =
                Some("Paste a cURL command or Collection JSON, or choose a file.".to_string());
            cx.notify();
            return;
        }
        let is_json = trimmed.starts_with('{')
            || serde_json::from_str::<serde_json::Value>(trimmed).is_ok();
        if is_json {
            let result = self
                .collections_state
                .update(cx, |cols, cx| cols.import_collection_from_json(trimmed, cx));
            match result {
                Ok(_) => {
                    self.error = None;
                    cx.emit(CurlImportModalEvent::ImportedCollection);
                }
                Err(err) => {
                    self.error = Some(err);
                    cx.notify();
                }
            }
        } else {
            let result = self
                .request_state
                .update(cx, |state, cx| state.load_parsed_curl(&raw, cx));
            match result {
                Ok(()) => {
                    self.error = None;
                    cx.emit(CurlImportModalEvent::Imported);
                }
                Err(err) => {
                    self.error = Some(err);
                    cx.notify();
                }
            }
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(CurlImportModalEvent::Closed);
    }
}

impl Render for CurlImportModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut card = div()
            .id("curl-import-card")
            .w(px(680.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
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
                                    .child("Import"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("Paste a cURL command or Collection JSON, or choose a file below (Ctrl+Enter to import, Esc to close)"),
                            ),
                    )
                    .child(
                        div()
                            .id("curl-modal-close")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::bg_elevated()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close(cx);
                            }))
                            .child(icon(IconName::Close, 15.0, theme::text_muted())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child("Import cURL or Collection JSON"),
                    )
                    .child(div().h(px(200.0)).flex().flex_col().child(self.input.clone())),
            )
            .child(div().h(px(1.0)).w_full().bg(theme::border_default()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .bg(theme::bg_elevated())
                    .border_1()
                    .border_color(theme::border_default())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::text_primary())
                                    .child("Import Collection from File"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("Rustman or Postman Collection v2.1 JSON"),
                            ),
                    )
                    .child(
                        div()
                            .id("import-col-file-btn")
                            .flex()
                            .flex_row()
                            .items_center()
                            .flex_shrink_0()
                            .gap(px(6.0))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .bg(theme::bg_surface())
                            .border_1()
                            .border_color(theme::border_default())
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .hover(|s| s.border_color(theme::accent_primary()))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(CurlImportModalEvent::PromptImportCollectionFile);
                            }))
                            .child(icon(IconName::Upload, 13.0, theme::accent_primary()))
                            .child("Choose JSON File..."),
                    ),
            );

        if let Some(error) = &self.error {
            card = card.child(
                div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(theme::danger_bg())
                    .border_1()
                    .border_color(theme::danger())
                    .text_xs()
                    .text_color(theme::text_primary())
                    .child(error.clone()),
            );
        }

        card = card.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .id("curl-cancel-btn")
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(14.0))
                        .h(px(36.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_default())
                        .text_sm()
                        .text_color(theme::text_primary())
                        .hover(|style| style.bg(theme::border_default()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close(cx);
                        }))
                        .child("Cancel"),
                )
                .child(
                    Button::new("curl-import-btn", "Import")
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.import(cx);
                        })),
                ),
        );

        div()
            .id("curl-import-backdrop")
            .key_context("CurlImportModal")
            .on_action(cx.listener(|this, _: &ConfirmCurlImport, _, cx| {
                this.import(cx);
            }))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close(cx);
            }))
            .child(card)
    }
}
