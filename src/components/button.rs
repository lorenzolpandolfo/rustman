use gpui::{
    App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
};

use crate::components::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Danger,
}

type ClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    on_click: Option<ClickCallback>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::default(),
            on_click: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (bg, hover_bg, text_color, border_color) = match self.variant {
            ButtonVariant::Primary => (
                theme::accent_primary(),
                theme::accent_primary_hover(),
                theme::text_primary(),
                theme::accent_primary(),
            ),
            ButtonVariant::Danger => (
                theme::danger(),
                theme::danger_hover(),
                theme::text_primary(),
                theme::danger(),
            ),
        };

        let mut el = div()
            .id(self.id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.0))
            .h(px(36.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(border_color)
            .bg(bg)
            .text_sm()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(text_color)
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .child(self.label);

        if let Some(on_click) = self.on_click {
            el = el.on_click(on_click);
        }

        el
    }
}
