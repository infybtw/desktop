//! Song Requests native player and live queue view.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::player::PlaybackStatus;
use crate::twir_api::QueueItem;

use super::TwirDesktopApp;

impl TwirDesktopApp {
    pub(crate) fn render_player_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let card_bg = theme.secondary;
        let border = theme.border;
        let muted = theme.muted_foreground;

        let current_title = self
            .remote_playback
            .as_ref()
            .map(|p| p.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Nothing playing".to_owned());

        let is_playing = self.remote_playback.as_ref().is_some_and(|p| p.is_playing);
        let current_video_id = self
            .remote_playback
            .as_ref()
            .map(|p| p.video_id.clone())
            .or_else(|| self.queue.first().map(|q| q.id.clone()));

        let audio_state_text = match &self.audio_snapshot.status {
            PlaybackStatus::Idle => "Audio idle".to_owned(),
            PlaybackStatus::Loading(_) => "Resolving YouTube audio stream...".to_owned(),
            PlaybackStatus::Playing => format!(
                "Playing natively • {}",
                format_secs(self.audio_snapshot.position_secs as i64)
            ),
            PlaybackStatus::Paused => format!(
                "Paused • {}",
                format_secs(self.audio_snapshot.position_secs as i64)
            ),
            PlaybackStatus::Error(err) => format!("Audio error: {err}"),
        };

        let play_pause_video = current_video_id.clone();

        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_hidden()
            .child(
                // Now Playing + Controls card
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child("NOW PLAYING • SONG REQUESTS"),
                                    )
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_weight(FontWeight::BOLD)
                                            .child(current_title),
                                    )
                                    .child(
                                        div().text_xs().text_color(muted).child(audio_state_text),
                                    ),
                            )
                            .child(
                                Switch::new("toggle-local-audio")
                                    .label("Play audio in desktop app")
                                    .checked(self.config.local_audio_enabled)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.toggle_local_audio(*checked, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("sr-play-pause")
                                            .primary()
                                            .label(if is_playing { "Pause" } else { "Play" })
                                            .on_click(cx.listener(move |this, _, _, _| {
                                                if is_playing {
                                                    this.pause_playback();
                                                } else if let Some(vid) = play_pause_video.clone() {
                                                    this.play_video(vid);
                                                }
                                            })),
                                    )
                                    .child(Button::new("sr-skip").label("Skip").on_click(
                                        cx.listener(|this, _, _, _| {
                                            this.skip_track();
                                        }),
                                    ))
                                    .child(
                                        Button::new("sr-refresh")
                                            .ghost()
                                            .label("Refresh")
                                            .on_click(cx.listener(|this, _, _, _| {
                                                this.trigger_background_sync();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(240.))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("Vol {}%", self.config.volume)),
                                    )
                                    .child(div().flex_1().child(Slider::new(&self.volume_slider))),
                            ),
                    ),
            )
            .child(
                // Queue Header + List
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("Queue ({})", self.queue.len())),
                            )
                            .child(
                                Button::new("sr-clear-queue")
                                    .danger()
                                    .label("Clear Queue")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.clear_queue();
                                    })),
                            ),
                    )
                    .child(self.render_queue_list(cx)),
            )
    }

    fn render_queue_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let border = theme.border;
        let active_vid = self.remote_playback.as_ref().map(|p| p.video_id.as_str());

        if self.queue.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(muted)
                .child("Song request queue is empty. Viewers can request songs in chat!")
                .into_any_element();
        }

        let mut list = div()
            .id("sr-queue-scroll")
            .flex_1()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();

        for (idx, item) in self.queue.iter().enumerate() {
            let is_current = active_vid == Some(item.id.as_str());
            list = list.child(self.render_queue_row(idx, item, is_current, border, muted, cx));
        }
        list.into_any_element()
    }

    fn render_queue_row(
        &self,
        idx: usize,
        item: &QueueItem,
        is_current: bool,
        border: Hsla,
        muted: Hsla,
        cx: &mut Context<Self>,
    ) -> Div {
        let play_id = item.id.clone();
        let delete_id = item.id.clone();
        let requester = if item.ordered_by_display_name.is_empty() {
            &item.ordered_by_name
        } else {
            &item.ordered_by_display_name
        };

        let row_border = if is_current {
            cx.theme().primary
        } else {
            border
        };

        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(row_border)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if is_current {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(format!("{}. {}", idx + 1, item.title)),
                    )
                    .child(div().text_xs().text_color(muted).child(format!(
                        "Requested by {requester} • {}",
                        format_secs(item.duration_seconds)
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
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
