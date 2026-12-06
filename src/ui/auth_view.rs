//! Twir Beta-styled OAuth 2.0 PKCE sign-in card.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::*;

use super::{TwirDesktopApp, theme};

impl TwirDesktopApp {
    pub(crate) fn render_auth_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut card = div()
            .w(px(460.))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .rounded_lg()
            .bg(theme::bg_card())
            .border_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        img(Arc::clone(&self.logo_image))
                            .size(px(36.))
                            .rounded_full(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::ink_primary())
                                    .child("Sign in to Twir Desktop"),
                            )
                            .child(div().text_xs().text_color(theme::ink_muted()).child(
                                "Control Song Requests and broadcast Discord Listening status.",
                            )),
                    ),
            );

        if self.auth_show_advanced {
            card = card
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::ink_muted())
                                .child("Twir Origin"),
                        )
                        .child(Input::new(&self.origin_input)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div().text_xs().text_color(theme::ink_muted()).child(
                                "Public OAuth Client ID (callback: http://127.0.0.1/callback)",
                            ),
                        )
                        .child(Input::new(&self.client_id_input)),
                );
        }

        card = card
            .children(self.auth_error.as_ref().map(|err| {
                div()
                    .p_3()
                    .rounded_md()
                    .bg(theme::status_danger_bg())
                    .border_1()
                    .border_color(theme::status_danger())
                    .text_xs()
                    .text_color(theme::status_danger_text())
                    .child(err.clone())
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .pt_1()
                    .child(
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
                    )
                    .child(
                        Button::new("oauth-toggle-advanced")
                            .ghost()
                            .label(if self.auth_show_advanced {
                                "Hide advanced"
                            } else {
                                "Custom OAuth / Origin"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.auth_show_advanced = !this.auth_show_advanced;
                                cx.notify();
                            })),
                    ),
            );

        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(card)
    }
}
