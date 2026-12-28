use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, RenderOnce, Window, div, prelude::*, px,
};

use crate::components::icons::{IconName, icon};
use crate::components::theme;

type ClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct KeyValueRow {
    id: ElementId,
    enabled: bool,
    leading_element: Option<AnyElement>,
    key_element: AnyElement,
    value_element: AnyElement,
    on_toggle: Option<ClickCallback>,
    on_remove: Option<ClickCallback>,
}

impl KeyValueRow {
    pub fn new(
        id: impl Into<ElementId>,
        enabled: bool,
        key_element: AnyElement,
        value_element: AnyElement,
    ) -> Self {
        Self {
            id: id.into(),
            enabled,
            leading_element: None,
            key_element,
            value_element,
            on_toggle: None,
            on_remove: None,
        }
    }

    pub fn leading(mut self, element: AnyElement) -> Self {
        self.leading_element = Some(element);
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    pub fn on_remove(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_remove = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for KeyValueRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut toggle = div()
            .id((self.id.clone(), "toggle"))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .w(px(20.0))
            .h(px(20.0))
            .rounded(px(4.0))
            .border_1()
            .cursor_pointer()
            .text_xs()
            .font_weight(gpui::FontWeight::BOLD)
            .border_color(if self.enabled {
                theme::accent_primary()
            } else {
                theme::border_default()
            })
            .bg(if self.enabled {
                theme::accent_primary()
            } else {
                theme::bg_input()
            })
            .text_color(theme::text_primary());

        if self.enabled {
            toggle = toggle.child(icon(IconName::Check, 12.0, theme::text_primary()));
        }
        if let Some(on_toggle) = self.on_toggle {
            toggle = toggle.on_click(on_toggle);
        }

        let mut remove = div()
            .id((self.id.clone(), "remove"))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .w(px(28.0))
            .h(px(28.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .text_color(theme::text_muted())
            .hover(|style| style.bg(theme::danger_bg()).text_color(theme::danger()))
            .child(icon(IconName::Close, 13.0, theme::text_muted()));

        if let Some(on_remove) = self.on_remove {
            remove = remove.on_click(on_remove);
        }

        let mut key_wrap = div().flex_1().min_w_0().child(self.key_element);
        let mut value_wrap = div().flex_1().min_w_0().child(self.value_element);
        if !self.enabled {
            key_wrap = key_wrap.opacity(0.55);
            value_wrap = value_wrap.opacity(0.55);
        }

        let mut row = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0));
        if let Some(leading) = self.leading_element {
            row = row.child(leading);
        }
        row.child(toggle)
            .child(key_wrap)
            .child(value_wrap)
            .child(remove)
    }
}
