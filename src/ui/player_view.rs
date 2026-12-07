//! Twir Beta Song Requests page (underline tabs + 2-column Player & Queue split).

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::player::PlaybackStatus;
use crate::twir_api::{PlaybackOutput, QueueItem};

use super::{SongRequestsSubTab, TwirDesktopApp, theme};

impl TwirDesktopApp {
    pub(crate) fn render_song_requests_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab_btn = |id: &'static str, label: &'static str, tab: SongRequestsSubTab| {
            let active = self.sr_sub_tab == tab;
            div()
                .id(id)
                .pb_2p5()
                .px_1()
                .cursor_pointer()
                .border_b_2()
                .border_color(if active {
                    theme::primary()
                } else {
                    gpui_kit::transparent_black()
                })
                .text_sm()
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    theme::ink_primary()
                } else {
                    theme::ink_muted()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sr_sub_tab = tab;
                    if tab == SongRequestsSubTab::Settings {
                        this.fetch_sr_settings();
                    }
                    cx.notify();
                }))
                .child(label)
        };

        let tabs_bar = div()
            .flex()
            .items_center()
            .gap_5()
            .child(tab_btn(
                "sr-tab-playback",
                "Playback",
                SongRequestsSubTab::Playback,
            ))
            .child(tab_btn(
                "sr-tab-settings",
                "Settings",
                SongRequestsSubTab::Settings,
            ));

        let header = self.render_beta_page_header(
            "Song Requests",
            "Requests play on the selected platform — native desktop YouTube player or your connected Spotify device.",
            Some(tabs_bar),
            None,
        );

        let body: AnyElement = match self.sr_sub_tab {
            SongRequestsSubTab::Playback => self.render_playback_split(cx).into_any_element(),
            SongRequestsSubTab::Settings => self.render_sr_settings_view(cx),
        };

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .py_5()
                    .overflow_hidden()
                    .children(self.render_banner())
                    .child(body),
            )
    }

    fn render_playback_split(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .flex()
            .gap_4()
            .overflow_hidden()
            .child(self.render_player_card(cx))
            .child(self.render_queue_card(cx))
    }

    fn render_player_card(&self, cx: &mut Context<Self>) -> Div {
        let current = self.remote_playback.as_ref();
        let current_queue_item =
            current.and_then(|p| self.queue.iter().find(|item| item.id == p.video_id));

        let current_title = current
            .map(|p| p.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Nothing playing".to_owned());

        let is_playing = current.is_some_and(|p| p.is_playing);
        let play_pause_video = current
            .map(|p| p.video_id.clone())
            .filter(|id| !id.is_empty())
            .or_else(|| self.queue.first().map(|q| q.id.clone()));

        let subtitle = if let Some(item) = current_queue_item {
            let requester = if item.ordered_by_display_name.is_empty() {
                &item.ordered_by_name
            } else {
                &item.ordered_by_display_name
            };
            format!("Requested by {requester} · youtu.be/{}", item.id)
        } else if let Some(p) = current.filter(|p| !p.video_id.is_empty()) {
            format!("youtu.be/{}", p.video_id)
        } else {
            "Add a song via chat to start playback.".to_owned()
        };

        let duration_secs = current_queue_item.map(|q| q.duration_seconds).unwrap_or(0);
        let live_position_secs = if self.audio_snapshot.status == PlaybackStatus::Playing
            || self.audio_snapshot.status == PlaybackStatus::Paused
        {
            self.audio_snapshot.position_secs
        } else {
            current.map(|p| p.position).unwrap_or(0.0)
        };
        let display_position_secs = match self.seek_dragging_ratio {
            Some(ratio) if duration_secs > 0 => f64::from(ratio) * (duration_secs as f64),
            _ => live_position_secs,
        };

        let (badge_label, badge_bg, badge_fg) = match &self.audio_snapshot.status {
            PlaybackStatus::Playing => (
                "Playing",
                theme::status_success_bg(),
                theme::status_success_text(),
            ),
            PlaybackStatus::Loading(_) => (
                "Loading...",
                theme::status_accent_bg(),
                theme::status_accent_text(),
            ),
            PlaybackStatus::Paused => (
                "Paused",
                theme::status_warning_bg(),
                theme::status_warning_text(),
            ),
            PlaybackStatus::Error(_) => (
                "Audio error",
                theme::status_danger_bg(),
                theme::status_danger_text(),
            ),
            PlaybackStatus::Idle => ("Idle", theme::bg_muted(), theme::ink_muted()),
        };

        div()
            .w(px(332.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(theme::bg_card())
            .border_1()
            .border_color(theme::border_subtle())
            // Card header
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme::border_subtle())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::ink_primary())
                            .child("Player"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(badge_bg)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(badge_fg)
                            .child(badge_label),
                    ),
            )
            // Card body
            .child(
                div()
                    .flex_1()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3p5()
                    // Live native GPU video (or YouTube thumbnail while loading / audio-only)
                    .child(
                        div()
                            .w_full()
                            .h(px(176.))
                            .rounded_md()
                            .bg(theme::bg_canvas())
                            .border_1()
                            .border_color(theme::border_subtle())
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if let Some(frame) = &self.video_frame {
                                img(Arc::clone(frame))
                                    .size_full()
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element()
                            } else if let Some(thumb) = &self.thumb_image {
                                img(Arc::clone(thumb))
                                    .size_full()
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element()
                            } else {
                                div()
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child("No active track")
                                    .into_any_element()
                            }),
                    )
                    // Track info inner surface (matches beta-sr-player-card)
                    .child(
                        div()
                            .w_full()
                            .rounded_md()
                            .bg(theme::bg_canvas())
                            .px_3()
                            .py_2p5()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::ink_primary())
                                    .truncate()
                                    .child(current_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .truncate()
                                    .child(subtitle),
                            ),
                    )
                    // Transport + interactive seek slider
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                Slider::new(&self.seek_slider)
                                    .disabled(current.is_none() || duration_secs <= 0),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Button::new("sr-play-pause")
                                                    .primary()
                                                    .label(if is_playing {
                                                        "Pause"
                                                    } else {
                                                        "Play"
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, _| {
                                                        if is_playing {
                                                            this.pause_playback();
                                                        } else if let Some(vid) =
                                                            play_pause_video.clone()
                                                        {
                                                            this.play_video(vid);
                                                        }
                                                    })),
                                            )
                                            .child(Button::new("sr-skip").label("Skip").on_click(
                                                cx.listener(|this, _, _, _| {
                                                    this.skip_track();
                                                }),
                                            )),
                                    )
                                    .child(div().text_xs().text_color(theme::ink_muted()).child(
                                        if duration_secs > 0 {
                                            format!(
                                                "{} / {}",
                                                format_secs(display_position_secs as i64),
                                                format_secs(duration_secs)
                                            )
                                        } else {
                                            format_secs(display_position_secs as i64)
                                        },
                                    )),
                            ),
                    )
                    // Volume control (matches beta-sr-player-card)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::ink_muted())
                                            .child("Volume"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme::ink_primary())
                                            .child(format!("{}%", self.config.volume)),
                                    ),
                            )
                            .child(Slider::new(&self.volume_slider)),
                    ),
            )
            // Card footer: local audio, video toggle, and OS audio output device selector
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(theme::border_subtle())
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::ink_muted())
                                            .child("Desktop audio output"),
                                    )
                                    .children(self.playback_lease_hint().map(|(label, color)| {
                                        div().text_xs().text_color(color).truncate().child(label)
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .children(
                                        (self.lease_supported
                                            && self.config.local_audio_enabled
                                            && self.playback_lease.is_some_and(|l| {
                                                l.output != PlaybackOutput::Desktop
                                            }))
                                        .then(|| {
                                            Button::new("take-over-desktop-output")
                                                .label("Use Desktop")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.claim_desktop_playback_output(cx);
                                                }))
                                        }),
                                    )
                                    .child(
                                        Switch::new("toggle-local-audio")
                                            .checked(self.config.local_audio_enabled)
                                            .on_click(cx.listener(
                                                |this, checked: &bool, _, cx| {
                                                    this.toggle_local_audio(*checked, cx);
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(theme::ink_muted()).child(
                                if self.audio_snapshot.ffmpeg_path.is_some() {
                                    "Show YouTube video"
                                } else {
                                    "Video (install ffmpeg)"
                                },
                            ))
                            .child(
                                Switch::new("toggle-video-enabled")
                                    .checked(
                                        self.config.video_enabled
                                            && self.audio_snapshot.ffmpeg_path.is_some(),
                                    )
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.toggle_video_enabled(*checked, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::ink_muted())
                                            .child("Output device"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::ink_secondary())
                                            .truncate()
                                            .child(
                                                self.config
                                                    .audio_output_device
                                                    .clone()
                                                    .unwrap_or_else(|| "System Default".to_owned()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("cycle-audio-device").label("Switch").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.cycle_output_device(cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new("refresh-audio-devices")
                                            .ghost()
                                            .label("↻")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_output_devices(cx);
                                            })),
                                    ),
                            ),
                    ),
            )
    }

    fn render_queue_card(&self, cx: &mut Context<Self>) -> Div {
        let total_secs: i64 = self.queue.iter().map(|q| q.duration_seconds.max(0)).sum();
        let accept_requests = self.sr_settings.as_ref().is_some_and(|s| s.enabled);

        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(theme::bg_card())
            .border_1()
            .border_color(theme::border_subtle())
            .overflow_hidden()
            // Queue header (matches beta-sr-queue-card)
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme::border_subtle())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::ink_primary())
                                    .child("Queue"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child(format!(
                                        "{} · {}",
                                        self.queue.len(),
                                        format_secs(total_secs)
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Switch::new("queue-accept-requests")
                                    .label("Accept")
                                    .checked(accept_requests)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.toggle_accept_requests(*checked, cx);
                                    })),
                            )
                            .child(Button::new("sr-refresh").ghost().label("↻").on_click(
                                cx.listener(|this, _, _, _| {
                                    this.trigger_background_sync();
                                }),
                            ))
                            .child(Button::new("sr-clear-queue").label("Clear").on_click(
                                cx.listener(|this, _, _, _| {
                                    this.clear_queue();
                                }),
                            )),
                    ),
            )
            .child(self.render_queue_list(cx))
    }

    fn render_queue_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let active_vid = self.remote_playback.as_ref().map(|p| p.video_id.as_str());

        if self.queue.is_empty() {
            return div()
                .flex_1()
                .p_6()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::ink_primary())
                        .child("Queue is empty"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::ink_muted())
                        .child("Songs requested in chat will appear here."),
                )
                .into_any_element();
        }

        let mut list = div()
            .id("sr-queue-scroll")
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll();

        for (idx, item) in self.queue.iter().enumerate() {
            let is_current = active_vid == Some(item.id.as_str());
            list = list.child(self.render_queue_row(idx, item, is_current, cx));
        }
        list.into_any_element()
    }

    fn render_queue_row(
        &self,
        idx: usize,
        item: &QueueItem,
        is_current: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let play_id = item.id.clone();
        let delete_id = item.id.clone();
        let requester = if item.ordered_by_display_name.is_empty() {
            &item.ordered_by_name
        } else {
            &item.ordered_by_display_name
        };

        div()
            .w_full()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme::border_subtle())
            .bg(if is_current {
                theme::bg_muted()
            } else {
                gpui_kit::transparent_black()
            })
            .hover(|s| s.bg(theme::bg_accent_hover()))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .w(px(22.))
                    .text_xs()
                    .text_color(if is_current {
                        theme::primary()
                    } else {
                        theme::ink_muted()
                    })
                    .child(format!("{}", idx + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if is_current {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(theme::ink_primary())
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .truncate()
                            .child(format!(
                                "{requester} · {}",
                                format_secs(item.duration_seconds)
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Button::new(("play-row", idx))
                            .ghost()
                            .label("Play")
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.play_video(play_id.clone());
                            })),
                    )
                    .child(
                        Button::new(("del-row", idx))
                            .ghost()
                            .label("Remove")
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.delete_queue_item(delete_id.clone());
                            })),
                    ),
            )
    }
}

fn format_secs(secs: i64) -> String {
    let s = secs.max(0);
    let mins = s / 60;
    let rem = s % 60;
    format!("{mins}:{rem:02}")
}
