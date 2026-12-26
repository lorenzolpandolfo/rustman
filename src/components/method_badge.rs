use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rems};

use crate::components::theme;
use crate::models::http::HttpMethod;

#[derive(IntoElement)]
pub struct MethodBadge {
    method: HttpMethod,
    compact: bool,
}

impl MethodBadge {
    pub fn new(method: HttpMethod) -> Self {
        Self {
            method,
            compact: false,
        }
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

impl RenderOnce for MethodBadge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let base = div()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::method_bg(self.method))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(theme::method_color(self.method))
            .child(self.method.as_str());

        if self.compact {
            base.px(px(5.0))
                .py(px(1.5))
                .rounded(px(4.5))
                .text_size(rems(0.675))
                .min_w(px(43.0))
        } else {
            base.px(px(6.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .text_xs()
                .min_w(px(48.0))
        }
    }
}
