use gpui::{Context, Entity, Render, Subscription, Window, deferred, div, prelude::*, px};

use crate::components::icons::{IconName, icon};
use crate::components::tab_bar::TabBar;
use crate::components::theme;
use crate::state::request::RequestState;
use crate::views::text_input::{CodeMode, TextInputEvent, TextInputView};

const SCRIPT_HINT_TEXT: &str =
    "JavaScript: pm.globals, pm.collectionVariables, pm.request, pm.response.json(), pm.test, pm.expect, console.log";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptHook {
    PreRequest,
    PostResponse,
}

pub struct ScriptEditorView {
    request_state: Entity<RequestState>,
    active_hook: ScriptHook,
    pre_input: Entity<TextInputView>,
    post_input: Entity<TextInputView>,
    hint_hovered: bool,
    _subscriptions: Vec<Subscription>,
}

impl ScriptEditorView {
    pub fn new(request_state: Entity<RequestState>, cx: &mut Context<Self>) -> Self {
        let (initial_pre, initial_post) = {
            let s = request_state.read(cx);
            (
                s.scripts().pre_request.clone(),
                s.scripts().post_response.clone(),
            )
        };
        let pre_input = cx.new(|cx| {
            let mut input = TextInputView::new_code(
                "pm.request.headers.upsert({ key: 'X-Trace', value: '1' });",
                CodeMode::JavaScript,
                cx,
            );
            if !initial_pre.is_empty() {
                input.set_text(initial_pre, cx);
            }
            input
        });
        let post_input = cx.new(|cx| {
            let mut input = TextInputView::new_code(
                "pm.test('status 200', () => pm.response.to.have.status(200));",
                CodeMode::JavaScript,
                cx,
            );
            if !initial_post.is_empty() {
                input.set_text(initial_post, cx);
            }
            input
        });

        let obs = cx.observe(&request_state, |this, state, cx| {
            let (pre, post) = {
                let s = state.read(cx);
                (
                    s.scripts().pre_request.clone(),
                    s.scripts().post_response.clone(),
                )
            };
            if this.pre_input.read(cx).text() != pre {
                this.pre_input.update(cx, |i, cx| i.set_text(pre, cx));
            }
            if this.post_input.read(cx).text() != post {
                this.post_input.update(cx, |i, cx| i.set_text(post, cx));
            }
            cx.notify();
        });

        let req_pre = request_state.clone();
        let pre_sub = cx.subscribe(&pre_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(code) = event {
                let code = code.clone();
                req_pre.update(cx, |s, cx| s.set_pre_request_script(code, cx));
            }
        });

        let req_post = request_state.clone();
        let post_sub = cx.subscribe(&post_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(code) = event {
                let code = code.clone();
                req_post.update(cx, |s, cx| s.set_post_response_script(code, cx));
            }
        });

        Self {
            request_state,
            active_hook: ScriptHook::PostResponse,
            pre_input,
            post_input,
            hint_hovered: false,
            _subscriptions: vec![obs, pre_sub, post_sub],
        }
    }

    fn set_hook(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_hook = if index == 0 {
            ScriptHook::PreRequest
        } else {
            ScriptHook::PostResponse
        };
        cx.notify();
    }
}

impl Render for ScriptEditorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scripts = self.request_state.read(cx).scripts();
        let pre_label = if scripts.pre_request.trim().is_empty() {
            "Pre-request".into()
        } else {
            "Pre-request •".into()
        };
        let post_label = if scripts.post_response.trim().is_empty() {
            "Post-response (Tests)".into()
        } else {
            "Post-response (Tests) •".into()
        };
        let active_idx = match self.active_hook {
            ScriptHook::PreRequest => 0,
            ScriptHook::PostResponse => 1,
        };
        let view = cx.entity().clone();
        let tab_bar = TabBar::new(vec![pre_label, post_label], active_idx)
            .borderless()
            .on_select(move |idx, _, cx| {
                view.update(cx, |this, cx| this.set_hook(idx, cx));
            });

        let editor = match self.active_hook {
            ScriptHook::PreRequest => self.pre_input.clone(),
            ScriptHook::PostResponse => self.post_input.clone(),
        };

        let mut info_trigger = div()
            .relative()
            .id("script-api-hint")
            .flex()
            .items_center()
            .justify_center()
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .hover(|s| s.bg(theme::bg_elevated()))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hint_hovered = *hovered;
                cx.notify();
            }))
            .child(icon(
                IconName::Info,
                14.0,
                if self.hint_hovered {
                    theme::text_primary()
                } else {
                    theme::text_muted()
                },
            ));

        if self.hint_hovered {
            info_trigger = info_trigger.child(
                deferred(
                    div()
                        .absolute()
                        .top(px(28.0))
                        .right_0()
                        .w(px(340.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_default())
                        .shadow_lg()
                        .font_family(theme::mono_font())
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(SCRIPT_HINT_TEXT),
                )
                .with_priority(10),
            );
        }

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .pr(px(10.0))
            .border_b_1()
            .border_color(theme::border_default())
            .child(div().flex_1().min_w_0().child(tab_bar))
            .child(info_trigger);

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_surface())
            .child(header)
            .child(div().flex_1().min_h_0().p(px(8.0)).child(editor))
    }
}
