//! Song Requests settings editor synced with `GET/PUT /api/v1/song-requests/settings`.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use super::TwirDesktopApp;

impl TwirDesktopApp {
    pub(crate) fn render_sr_settings_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let card_bg = theme.secondary;
        let border = theme.border;
        let muted = theme.muted_foreground;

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
                        .text_color(muted)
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
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Song Requests Settings"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Changes sync directly with your Twir channel."),
                            ),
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
                                        "Save to Twir"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_sr_settings(cx);
                                    })),
                            ),
                    ),
            )
            // General toggles card
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("General"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_sm().child(format!("Player Mode: {mode_label}")))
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
                            .child(labeled_input(
                                "Max queue size",
                                &self.sr_max_requests_input,
                                muted,
                            ))
                            .child(labeled_input(
                                "Votes needed to skip",
                                &self.sr_skip_votes_input,
                                muted,
                            )),
                    ),
            )
            // User restrictions card
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Viewer Limits"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .child(labeled_input(
                                "Max requests per user",
                                &self.sr_user_max_input,
                                muted,
                            ))
                            .child(labeled_input(
                                "Min messages",
                                &self.sr_user_messages_input,
                                muted,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .child(labeled_input(
                                "Min watch time (min)",
                                &self.sr_user_watch_input,
                                muted,
                            ))
                            .child(labeled_input(
                                "Min follow time (min)",
                                &self.sr_user_follow_input,
                                muted,
                            )),
                    ),
            )
            // Song restrictions card
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Track Limits"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .child(labeled_input(
                                "Min length (sec)",
                                &self.sr_song_min_len_input,
                                muted,
                            ))
                            .child(labeled_input(
                                "Max length (sec)",
                                &self.sr_song_max_len_input,
                                muted,
                            ))
                            .child(labeled_input(
                                "Min views",
                                &self.sr_song_min_views_input,
                                muted,
                            )),
                    ),
            )
            .into_any_element()
    }
}

fn labeled_input(label: &str, state: &Entity<InputState>, muted: Hsla) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().text_color(muted).child(label.to_owned()))
        .child(Input::new(state))
}
