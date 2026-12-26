use gpui::{
    Context, Entity, EventEmitter, Focusable, Render, Window, actions, div, prelude::*, px,
};

use crate::components::button::{Button, ButtonVariant};
use crate::components::icons::{IconName, icon};
use crate::components::tab_bar::TabBar;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportMode {
    Curl,
    Collection,
}

pub struct CurlImportModalView {
    collections_state: Entity<CollectionsState>,
    request_state: Entity<RequestState>,
    mode: ImportMode,
    input: Entity<TextInputView>,
    collection_input: Entity<TextInputView>,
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
                "curl -X POST https://api.example.com/items -H \"Content-Type: application/json\" -d '{\"name\":\"rustman\"}'",
                CodeMode::Plain,
                cx,
            )
        });
        let collection_input = cx.new(|cx| {
            TextInputView::new_code(
                "Paste Rustman or Postman Collection v2.1 JSON here, or click Choose JSON File...",
                CodeMode::Json,
                cx,
            )
        });
        input.read(cx).focus_handle(cx).focus(window, cx);
        Self {
            collections_state,
            request_state,
            mode: ImportMode::Curl,
            input,
            collection_input,
            error: None,
        }
    }

    #[cfg(test)]
    pub fn set_text_for_import(&mut self, text: String, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    pub fn import(&mut self, cx: &mut Context<Self>) {
        match self.mode {
            ImportMode::Curl => {
                let raw = self.input.read(cx).text().to_string();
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
            ImportMode::Collection => {
                let raw = self.collection_input.read(cx).text().to_string();
                if raw.trim().is_empty() {
                    self.error = Some("Paste a JSON collection or choose a file.".to_string());
                    cx.notify();
                    return;
                }
                let result = self
                    .collections_state
                    .update(cx, |cols, cx| cols.import_collection_from_json(&raw, cx));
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
            }
        }
    }

    fn set_mode(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let next = if index == 0 {
            ImportMode::Curl
        } else {
            ImportMode::Collection
        };
        if self.mode != next {
            self.mode = next;
            self.error = None;
            match next {
                ImportMode::Curl => self.input.read(cx).focus_handle(cx).focus(window, cx),
                ImportMode::Collection => self
                    .collection_input
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx),
            }
            cx.notify();
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(CurlImportModalEvent::Closed);
    }
}

impl Render for CurlImportModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_idx = match self.mode {
            ImportMode::Curl => 0,
            ImportMode::Collection => 1,
        };
        let view = cx.entity().clone();
        let tabs = TabBar::new(
            vec!["Import cURL".into(), "Import Collection".into()],
            active_idx,
        )
        .on_select(move |idx, window, cx| {
            view.update(cx, |this, cx| this.set_mode(idx, window, cx));
        });

        let subtitle = match self.mode {
            ImportMode::Curl => "Paste a cURL command (Ctrl+Enter to import, Esc to close)",
            ImportMode::Collection => {
                "Import Rustman or Postman Collection v2.1 JSON (with scripts)"
            }
        };

        let mut card = div()
            .id("curl-import-card")
            .w(px(680.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_default())
            .shadow_lg()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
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
                                    .child(subtitle),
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
            .child(tabs);

        match self.mode {
            ImportMode::Curl => {
                card = card.child(div().h(px(200.0)).flex().flex_col().child(self.input.clone()));
            }
            ImportMode::Collection => {
                card = card
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child("Choose a .json file from disk or paste JSON below:"),
                            )
                            .child(
                                div()
                                    .id("import-col-file-btn")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(theme::bg_elevated())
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
                    )
                    .child(
                        div()
                            .h(px(190.0))
                            .flex()
                            .flex_col()
                            .child(self.collection_input.clone()),
                    );
            }
        }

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
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.close(cx);
            }))
            .child(card)
    }
}
