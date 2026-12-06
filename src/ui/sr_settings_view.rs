//! Twir Beta Song Requests settings tab (`GET/PUT /api/v1/song-requests/settings`).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use super::{TwirDesktopApp, theme};

impl TwirDesktopApp {
    pub(crate) fn render_sr_settings_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(settings) = &self.sr_settings else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::ink_muted())
                        .child("Loading Song Requests settings from Twir..."),
                )
                .child(
                    Button::new("reload-sr-settings")
                        .label("Reload")
                        .on_click(cx.listener(|this, _, _, _| {
                            this.fetch_sr_settings();
                        })),
                )
                .into_any_element();
        };

        let mode_label = settings.mode.label();

        div()
            .id("sr-settings-scroll")
            .flex_1()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .child("All changes sync directly with your Twir channel."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("sr-settings-reload")
                                    .ghost()
                                    .label("Reload")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.fetch_sr_settings();
                                    })),
                            )
                            .child(
                                Button::new("sr-settings-save")
                                    .primary()
                                    .label(if self.sr_settings_saving {
                                        "Saving..."
                                    } else {
                                        "Save Changes"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_sr_settings(cx);
                                    })),
                            ),
                    ),
            )
            // General Beta card
            .child(
                beta_card("General").child(
                    div()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme::ink_primary())
                                                .child(format!("Playback source: {mode_label}")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::ink_muted())
                                                .child("Switch between YouTube and Spotify mode."),
                                        ),
                                )
                                .child(
                                    Button::new("sr-toggle-mode")
                                        .label("Switch YouTube / Spotify")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(s) = this.sr_settings.as_mut() {
                                                s.mode = s.mode.toggle();
                                                cx.notify();
                                            }
                                        })),
                                ),
                        )
                        .child(
                            Switch::new("sr-enabled")
                                .label("Enable Song Requests")
                                .checked(settings.enabled)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(s) = this.sr_settings.as_mut() {
                                        s.enabled = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Switch::new("sr-online-only")
                                .label("Accept requests only when stream is online")
                                .checked(settings.accept_only_when_online)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(s) = this.sr_settings.as_mut() {
                                        s.accept_only_when_online = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Switch::new("sr-announce")
                                .label("Announce now playing song in chat")
                                .checked(settings.announce_play)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(s) = this.sr_settings.as_mut() {
                                        s.announce_play = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Switch::new("sr-prioritize-cp")
                                .label("Prioritize Channel Points requests ahead of !sr")
                                .checked(settings.prioritize_channel_points_requests)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(s) = this.sr_settings.as_mut() {
                                        s.prioritize_channel_points_requests = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Switch::new("sr-donations")
                                .label("Take song requests from donation messages")
                                .checked(settings.take_song_from_donation_messages)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(s) = this.sr_settings.as_mut() {
                                        s.take_song_from_donation_messages = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_4()
                                .child(labeled_input("Max queue size", &self.sr_max_requests_input))
                                .child(labeled_input(
                                    "Votes needed to skip",
                                    &self.sr_skip_votes_input,
                                )),
                        ),
                ),
            )
            // Viewer restrictions card
            .child(
                beta_card("Viewer Limits").child(
                    div()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .gap_4()
                                .child(labeled_input(
                                    "Max requests per user",
                                    &self.sr_user_max_input,
                                ))
                                .child(labeled_input("Min messages", &self.sr_user_messages_input)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_4()
                                .child(labeled_input(
                                    "Min watch time (min)",
                                    &self.sr_user_watch_input,
                                ))
                                .child(labeled_input(
                                    "Min follow time (min)",
                                    &self.sr_user_follow_input,
                                )),
                        ),
                ),
            )
            // Track restrictions card
            .child(
                beta_card("Track Limits").child(
                    div()
                        .p_4()
                        .flex()
                        .gap_4()
                        .child(labeled_input(
                            "Min length (sec)",
                            &self.sr_song_min_len_input,
                        ))
                        .child(labeled_input(
                            "Max length (sec)",
                            &self.sr_song_max_len_input,
                        ))
                        .child(labeled_input("Min views", &self.sr_song_min_views_input)),
                ),
            )
            .into_any_element()
    }
}

fn beta_card(title: &str) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded_lg()
        .bg(theme::bg_card())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(theme::border_subtle())
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::ink_primary())
                .child(title.to_owned()),
        )
}

fn labeled_input(label: &str, state: &Entity<InputState>) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(theme::ink_muted())
                .child(label.to_owned()),
        )
        .child(Input::new(state))
}
