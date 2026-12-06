//! Twir OAuth 2.0 PKCE login view.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::*;

use super::TwirDesktopApp;

impl TwirDesktopApp {
    pub(crate) fn render_auth_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let card_bg = theme.secondary;
        let border = theme.border;
        let muted = theme.muted_foreground;

        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(520.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_6()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Sign in with Twir"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child("Create a Public OAuth app in Twir Dashboard -> Applications with redirect URI http://127.0.0.1/callback."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child("Twir Origin"))
                            .child(Input::new(&self.origin_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Public OAuth Client ID"),
                            )
                            .child(Input::new(&self.client_id_input)),
                    )
                    .children(self.auth_error.as_ref().map(|err| {
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.danger.opacity(0.18))
                            .border_1()
                            .border_color(theme.danger)
                            .text_xs()
                            .child(err.clone())
                    }))
                    .child(
                        div().flex().items_center().gap_3().child(
                            Button::new("oauth-sign-in")
                                .primary()
                                .label(if self.auth_busy {
                                    "Waiting for browser consent..."
                                } else {
                                    "Sign in with Twir"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_oauth_sign_in(cx);
                                })),
                        ),
                    ),
            )
    }
}
