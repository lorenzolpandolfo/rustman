use gpui::{App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::components::theme;

#[derive(IntoElement)]
pub struct StatusBadge {
    status: u16,
    status_text: SharedString,
}

impl StatusBadge {
    pub fn new(status: u16, status_text: impl Into<SharedString>) -> Self {
        Self {
            status,
            status_text: status_text.into(),
        }
    }
}

impl RenderOnce for StatusBadge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let label = if self.status_text.is_empty() {
            format!("{}", self.status)
        } else {
            format!("{} {}", self.status, self.status_text)
        };

        div()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .bg(theme::status_bg(self.status))
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::status_color(self.status))
            .child(label)
    }
}
