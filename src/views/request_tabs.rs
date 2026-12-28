use gpui::{
    Context, Entity, EventEmitter, MouseButton, MouseDownEvent, Pixels, Point, Render,
    SharedString, Subscription, Window, div, prelude::*, px, rems,
};

use crate::components::icons::{IconName, icon};
use crate::components::method_badge::MethodBadge;
use crate::components::theme;
use crate::models::http::HttpMethod;
use crate::state::request::RequestState;
use crate::state::tabs::{TabKind, TabsState};

#[derive(Clone)]
struct DraggedTab {
    tab_id: String,
    name: SharedString,
    method: Option<HttpMethod>,
    position: Point<Pixels>,
}

impl DraggedTab {
    fn positioned(mut self, position: Point<Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for DraggedTab {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut chip = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(theme::bg_elevated())
            .border_1()
            .border_color(theme::accent_primary())
            .shadow_md()
            .text_xs()
            .text_color(theme::text_primary());
        if let Some(method) = self.method {
            chip = chip.child(MethodBadge::new(method));
        } else {
            chip = chip.child(icon(IconName::BookOpen, 13.0, theme::accent_primary()));
        }
        chip = chip.child(self.name.clone());

        div()
            .pl(self.position.x + px(8.0))
            .pt(self.position.y + px(8.0))
            .child(chip)
    }
}

#[derive(Debug, Clone)]
pub enum RequestTabsEvent {
    SelectedTab,
    OpenTabContextMenu {
        position: Point<Pixels>,
        tab_id: Option<String>,
    },
}

pub struct RequestTabsView {
    tabs_state: Entity<TabsState>,
    request_state: Entity<RequestState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RequestTabsEvent> for RequestTabsView {}

impl RequestTabsView {
    pub fn new(
        tabs_state: Entity<TabsState>,
        request_state: Entity<RequestState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let tabs_obs = cx.observe(&tabs_state, |_, _, cx| cx.notify());
        let req_obs = cx.observe(&request_state, |this, req, cx| {
            this.tabs_state
                .update(cx, |tabs, cx| tabs.sync_from_request_state(&req, cx));
        });
        Self {
            tabs_state,
            request_state,
            _subscriptions: vec![tabs_obs, req_obs],
        }
    }
}

impl Render for RequestTabsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tabs, active_id) = {
            let state = self.tabs_state.read(cx);
            (
                state.tabs().to_vec(),
                state.active_tab_id().map(ToOwned::to_owned),
            )
        };

        let mut strip = div()
            .id("request-tabs-strip")
            .flex()
            .flex_row()
            .items_center()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_x_scroll()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RequestTabsEvent::OpenTabContextMenu {
                        position: event.position,
                        tab_id: None,
                    });
                }),
            );

        for tab in tabs {
            let is_active = active_id.as_deref() == Some(tab.tab_id.as_str());
            let is_collection = matches!(tab.kind, TabKind::Collection { .. });
            let select_id = tab.tab_id.clone();
            let pin_id = tab.tab_id.clone();
            let close_id = tab.tab_id.clone();
            let ctx_id = tab.tab_id.clone();
            let drop_id = tab.tab_id.clone();
            let drag_data = DraggedTab {
                tab_id: tab.tab_id.clone(),
                name: tab.name.clone().into(),
                method: match tab.kind {
                    TabKind::Collection { .. } => None,
                    TabKind::Request | TabKind::History { .. } => Some(tab.definition.method),
                },
                position: Point::default(),
            };

            let mut label = div()
                .max_w(px(150.0))
                .overflow_hidden()
                .pr(px(2.0))
                .text_xs()
                .font_weight(if is_active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if is_active {
                    theme::text_primary()
                } else {
                    theme::text_muted()
                })
                .child(tab.name.clone());
            if tab.is_preview {
                label = label.italic();
            }

            let leading = if is_collection {
                icon(IconName::BookOpen, 13.0, theme::accent_primary()).into_any_element()
            } else {
                MethodBadge::new(tab.definition.method).into_any_element()
            };

            let mut item = div()
                .id(SharedString::from(format!("open-tab-{}", tab.tab_id)))
                .relative()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .h_full()
                .px(px(10.0))
                .flex_shrink_0()
                .cursor_pointer()
                .bg(if is_active {
                    theme::bg_app()
                } else {
                    theme::bg_surface()
                })
                .border_r_1()
                .border_color(theme::border_default())
                .hover(|s| s.bg(theme::bg_elevated()))
                .on_drag(drag_data, |info: &DraggedTab, pos, _, cx| {
                    cx.new(|_| info.clone().positioned(pos))
                })
                .drag_over::<DraggedTab>(|style, _, _, _| {
                    style
                        .bg(theme::bg_elevated())
                        .border_l_2()
                        .border_color(theme::accent_primary())
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                    if dragged.tab_id != drop_id {
                        this.tabs_state.update(cx, |tabs, cx| {
                            tabs.reorder_tab(&dragged.tab_id, &drop_id, cx);
                        });
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        if event.click_count >= 2 {
                            this.tabs_state.update(cx, |tabs, cx| {
                                tabs.pin_tab(&pin_id, cx);
                            });
                        }
                        let req = this.request_state.clone();
                        this.tabs_state.update(cx, |tabs, cx| {
                            tabs.select_tab(&select_id, &req, cx);
                        });
                        cx.emit(RequestTabsEvent::SelectedTab);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(RequestTabsEvent::OpenTabContextMenu {
                            position: event.position,
                            tab_id: Some(ctx_id.clone()),
                        });
                    }),
                )
                .child(leading)
                .child(label);

            if tab.is_dirty {
                item = item.child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .flex_shrink_0()
                        .bg(theme::accent_primary()),
                );
            }

            item = item.child(
                div()
                    .id(SharedString::from(format!("close-tab-{}", tab.tab_id)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded(px(4.0))
                    .hover(|s| s.bg(theme::danger_bg()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let req = this.request_state.clone();
                        this.tabs_state.update(cx, |tabs, cx| {
                            tabs.close_tab(&close_id, &req, cx);
                        });
                        cx.emit(RequestTabsEvent::SelectedTab);
                    }))
                    .child(icon(IconName::Close, 11.0, theme::text_muted())),
            );

            if is_active {
                item = item.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(2.0))
                        .bg(theme::accent_primary()),
                );
            }

            strip = strip.child(item);
        }

        div()
            .flex()
            .flex_row()
            .items_center()
            .h(rems(2.25))
            .w_full()
            .flex_shrink_0()
            .rounded_t(px(11.0))
            .bg(theme::bg_surface())
            .border_b_1()
            .border_color(theme::border_default())
            .child(strip)
            .child(
                div()
                    .id("new-request-tab-btn")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(rems(2.25))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .border_l_1()
                    .border_color(theme::border_default())
                    .hover(|s| s.bg(theme::bg_elevated()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let target_col = this.tabs_state.read(cx).active_tab().and_then(|tab| {
                            match &tab.kind {
                                TabKind::Collection { collection_id } => {
                                    Some(collection_id.clone())
                                }
                                TabKind::Request => tab.collection_id.clone(),
                                TabKind::History { .. } => None,
                            }
                        });
                        let req = this.request_state.clone();
                        this.tabs_state.update(cx, |tabs, cx| {
                            tabs.open_new_tab_in_collection(target_col, &req, cx);
                        });
                        cx.emit(RequestTabsEvent::SelectedTab);
                    }))
                    .child(icon(IconName::Plus, 14.0, theme::text_muted())),
            )
    }
}
