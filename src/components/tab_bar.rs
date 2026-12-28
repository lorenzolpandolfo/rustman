use std::rc::Rc;

use gpui::{App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::components::theme;

type TabSelectCallback = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct TabBar {
    tabs: Vec<SharedString>,
    active_index: usize,
    borderless: bool,
    on_select: Option<TabSelectCallback>,
}

impl TabBar {
    pub fn new(tabs: Vec<SharedString>, active_index: usize) -> Self {
        Self {
            tabs,
            active_index,
            borderless: false,
            on_select: None,
        }
    }

    pub fn borderless(mut self) -> Self {
        self.borderless = true;
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for TabBar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .px(px(12.0));
        if !self.borderless {
            bar = bar.border_b_1().border_color(theme::border_default());
        }

        for (idx, label) in self.tabs.into_iter().enumerate() {
            let is_active = idx == self.active_index;
            let on_select = self.on_select.clone();
            let mut tab = div()
                .id(("tab", idx))
                .px(px(10.0))
                .py(px(8.0))
                .rounded_t(px(6.0))
                .text_xs()
                .font_weight(if is_active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .cursor_pointer()
                .border_b_2()
                .border_color(if is_active {
                    theme::accent_primary()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_color(if is_active {
                    theme::text_primary()
                } else {
                    theme::text_muted()
                })
                .hover(|style| style.text_color(theme::text_primary()))
                .child(label);

            if let Some(callback) = on_select {
                tab = tab.on_click(move |_, window, cx| {
                    callback(idx, window, cx);
                });
            }

            bar = bar.child(tab);
        }

        bar
    }
}
