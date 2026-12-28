use gpui::{Context, Entity, Render, SharedString, Subscription, Window, div, prelude::*, px};

use crate::components::theme;
use crate::models::auth::{AuthConfig, AuthKind};
use crate::services::variables::{self, EffectiveAuth};
use crate::state::collections::CollectionsState;
use crate::state::request::RequestState;
use crate::state::variables::VariablesState;
use crate::views::text_input::{TextInputEvent, TextInputView};
use crate::views::var_autocomplete::render_var_autocomplete_popup;

pub struct AuthEditorView {
    collections_state: Entity<CollectionsState>,
    variables_state: Entity<VariablesState>,
    request_state: Entity<RequestState>,
    token_input: Entity<TextInputView>,
    _subscriptions: Vec<Subscription>,
}

impl AuthEditorView {
    pub fn new(
        collections_state: Entity<CollectionsState>,
        variables_state: Entity<VariablesState>,
        request_state: Entity<RequestState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_token = match request_state.read(cx).auth() {
            AuthConfig::Bearer { token } => token.clone(),
            _ => String::new(),
        };
        let token_input = cx.new(|cx| {
            let mut input = TextInputView::new_compact("Token or {{auth_token}}", cx);
            input.enable_monospace(cx);
            input.enable_variable_highlighting(cx);
            if !initial_token.is_empty() {
                input.set_text(initial_token, cx);
            }
            input
        });

        let req_obs = cx.observe(&request_state, |this, req, cx| {
            if let AuthConfig::Bearer { token } = req.read(cx).auth().clone()
                && this.token_input.read(cx).text() != token
            {
                this.token_input.update(cx, |input, cx| input.set_text(token, cx));
            }
            this.sync_token_variables(cx);
            cx.notify();
        });
        let col_obs = cx.observe(&collections_state, |this, _, cx| {
            this.sync_token_variables(cx);
            cx.notify();
        });
        let vars_obs = cx.observe(&variables_state, |this, _, cx| {
            this.sync_token_variables(cx);
            cx.notify();
        });
        let token_obs = cx.observe(&token_input, |_, _, cx| cx.notify());

        let req_for_token = request_state.clone();
        let token_sub = cx.subscribe(&token_input, move |_, _, event, cx| {
            if let TextInputEvent::Changed(value) = event {
                let value = value.clone();
                req_for_token.update(cx, |req, cx| {
                    req.set_auth(AuthConfig::Bearer { token: value }, cx);
                });
            }
        });

        let view = Self {
            collections_state,
            variables_state,
            request_state,
            token_input,
            _subscriptions: vec![req_obs, col_obs, vars_obs, token_obs, token_sub],
        };
        view.sync_token_variables(cx);
        view
    }

    fn sync_token_variables(&self, cx: &mut Context<Self>) {
        let globals = self.variables_state.read(cx).globals().to_vec();
        let col_id = self
            .request_state
            .read(cx)
            .active_collection_id()
            .map(ToOwned::to_owned);
        let col_vars = col_id
            .as_deref()
            .map(|cid| self.collections_state.read(cx).collection_variables(cid))
            .unwrap_or_default();
        let suggestions = variables::collect_variable_suggestions(&globals, &col_vars, "");
        self.token_input.update(cx, |input, cx| {
            input.set_variable_suggestions(suggestions, cx);
        });
    }

    fn select_kind(&mut self, kind: AuthKind, cx: &mut Context<Self>) {
        let token = self.token_input.read(cx).text().to_string();
        let next = match kind {
            AuthKind::Inherit => AuthConfig::Inherit,
            AuthKind::None => AuthConfig::None,
            AuthKind::Bearer => AuthConfig::Bearer { token },
        };
        self.request_state.update(cx, |req, cx| req.set_auth(next, cx));
    }
}

impl Render for AuthEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (auth, active_col, active_req) = {
            let req = self.request_state.read(cx);
            (
                req.auth().clone(),
                req.active_collection_id().map(ToOwned::to_owned),
                req.active_request_id().map(ToOwned::to_owned),
            )
        };
        let active_kind = auth.kind();

        let mut kind_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(theme::border_default());

        for kind in AuthKind::all().iter().copied() {
            let is_active = kind == active_kind;
            kind_bar = kind_bar.child(
                div()
                    .id(SharedString::from(format!("auth-kind-{}", kind.as_str())))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_xs()
                    .border_1()
                    .border_color(if is_active {
                        theme::accent_postman()
                    } else {
                        theme::border_default()
                    })
                    .bg(if is_active {
                        theme::bg_elevated()
                    } else {
                        theme::bg_app()
                    })
                    .text_color(if is_active {
                        theme::text_primary()
                    } else {
                        theme::text_muted()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_kind(kind, cx);
                    }))
                    .child(kind.as_str()),
            );
        }

        let body = match active_kind {
            AuthKind::None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("This request does not use any authorization.")
                .into_any_element(),
            AuthKind::Bearer => {
                let mut input_wrap = div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(self.token_input.clone());
                if let Some(popup) = render_var_autocomplete_popup(
                    "auth-token",
                    34.0,
                    0.0,
                    self.token_input.clone(),
                    window,
                    cx,
                ) {
                    input_wrap = input_wrap.child(popup);
                }
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::text_muted())
                                    .w(px(54.0))
                                    .child("Token"),
                            )
                            .child(input_wrap),
                    )
                    .into_any_element()
            }
            AuthKind::Inherit => {
                let ancestors = if let (Some(col_id), Some(req_id)) = (active_col, active_req) {
                    self.collections_state
                        .read(cx)
                        .ancestor_auths_for_request(&col_id, &req_id)
                } else {
                    Vec::new()
                };
                let resolved = variables::resolve_effective_auth(&ancestors, &AuthConfig::Inherit);
                let message = match (&resolved.auth, &resolved.inherited_from) {
                    (EffectiveAuth::Bearer(_), Some(source)) => {
                        format!("Inherited Bearer Token from {source}.")
                    }
                    (EffectiveAuth::None, Some(source)) => {
                        format!("Inherited No Auth from {source}.")
                    }
                    _ => "No authorization configured on parent collection or folders.".to_string(),
                };
                let accent = matches!(resolved.auth, EffectiveAuth::Bearer(_));
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(6.0))
                    .p(px(16.0))
                    .child(
                        div()
                            .text_sm()
                            .text_color(if accent {
                                theme::accent_postman()
                            } else {
                                theme::text_muted()
                            })
                            .child(message),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Click the collection in the sidebar to configure its Bearer Token."),
                    )
                    .into_any_element()
            }
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_app())
            .child(kind_bar)
            .child(body)
    }
}
