//! Twir Beta-styled Discord Rich Presence & App/Velopack Update pages.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::updater::UpdateStatus;

use super::{NavTab, TwirDesktopApp, theme};

impl TwirDesktopApp {
    pub(crate) fn render_discord_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.render_beta_page_header(
            "Discord Rich Presence",
            "Cross-platform local Discord IPC (Windows, macOS, Linux) with Listening status and live progress bar.",
            None,
            Some(
                Button::new("save-discord-settings")
                    .primary()
                    .label("Save Settings")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_discord_and_app_settings(cx);
                    }))
                    .into_any_element(),
            ),
        );

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id("discord-rpc-scroll")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .py_5()
                    .overflow_y_scroll()
                    .children(self.render_banner())
                    .child(
                        beta_section("Presence Status").child(
                            div()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            Switch::new("discord-rpc-enabled")
                                                .label("Enable Discord Listening Status")
                                                .checked(self.config.discord_rpc_enabled)
                                                .on_click(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.config.discord_rpc_enabled = *checked;
                                                        let _ =
                                                            this.store.save_config(&this.config);
                                                        this.discord.configure(
                                                            *checked,
                                                            this.config.discord_app_id.clone(),
                                                        );
                                                        this.reconcile_discord_presence();
                                                        cx.notify();
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::ink_muted())
                                                .child(self.discord_status.label()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::ink_muted())
                                                .child("Discord Application ID"),
                                        )
                                        .child(Input::new(&self.discord_app_id_input)),
                                )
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
                                                        .child("Track Source"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme::ink_muted())
                                                        .child(
                                                            self.config.presence_source.label(),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            Button::new("cycle-presence-source")
                                                .label("Cycle Source")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.config.presence_source =
                                                        this.config.presence_source.next();
                                                    let _ = this.store.save_config(&this.config);
                                                    this.reconcile_discord_presence();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                    )
                    .child(
                        beta_section("Twir Now Playing Channel (Spotify / Last.fm / VK / Trula)")
                            .child(
                                div()
                                    .p_4()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(
                                        div().text_xs().text_color(theme::ink_muted()).child(
                                            "Auto-filled from your signed-in profile when available, or enter your Channel UUID / Twitch numeric user ID.",
                                        ),
                                    )
                                    .child(Input::new(&self.channel_id_input))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .child(Input::new(&self.platform_id_input)),
                                            )
                                            .child(
                                                Button::new("resolve-twitch-channel")
                                                    .label("Resolve Twitch ID")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.resolve_twitch_channel(cx);
                                                    })),
                                            ),
                                    ),
                            ),
                    ),
            )
    }

    pub(crate) fn render_app_settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ytdlp_label = match &self.audio_snapshot.ytdlp_path {
            Some(path) => format!("yt-dlp: {}", path.display()),
            None => "yt-dlp: not found — click Install below".to_owned(),
        };
        let ffmpeg_label = match &self.audio_snapshot.ffmpeg_path {
            Some(path) => format!("ffmpeg: {}", path.display()),
            None => {
                "ffmpeg: not found (bundled automatically in Velopack release builds)".to_owned()
            }
        };

        let update_available = matches!(self.update_status, UpdateStatus::Available { .. });

        let header = self.render_beta_page_header(
            "App & Updates",
            "Manage your Twir OAuth session, native audio backend, and Velopack S3 auto-updates.",
            None,
            Some(
                Button::new("save-app-settings")
                    .primary()
                    .label("Save Settings")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_discord_and_app_settings(cx);
                    }))
                    .into_any_element(),
            ),
        );

        let account_desc = if let Some(prof) = &self.profile {
            format!(
                "Signed in as {} (@{}) on {}",
                prof.display_name,
                prof.login,
                self.config.normalized_origin()
            )
        } else if self.signed_in {
            format!("Connected to {}", self.config.normalized_origin())
        } else {
            "Not signed in".to_owned()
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
                    .id("app-settings-scroll")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .py_5()
                    .overflow_y_scroll()
                    .children(self.render_banner())
                    .child(
                        beta_section("Twir OAuth Session").child(
                            div()
                                .p_4()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::ink_muted())
                                        .child(account_desc),
                                )
                                .child(if self.signed_in {
                                    Button::new("sign-out-btn")
                                        .danger()
                                        .label("Sign Out & Revoke")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.sign_out(cx);
                                        }))
                                } else {
                                    Button::new("go-login-btn")
                                        .primary()
                                        .label("Go to Sign In")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.active_tab = NavTab::SongRequests;
                                            cx.notify();
                                        }))
                                }),
                        ),
                    )
                    .child(
                        beta_section("Native YouTube Media Engine (yt-dlp + ffmpeg + Rodio)")
                            .child(
                                div()
                                    .p_4()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::ink_muted())
                                                    .child(ytdlp_label),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::ink_muted())
                                                    .child(ffmpeg_label),
                                            ),
                                    )
                                    .child(Input::new(&self.ytdlp_path_input))
                                    .child(
                                        div().flex().items_center().gap_2().child(
                                            Button::new("install-ytdlp-btn")
                                                .label(if self.ytdlp_installing {
                                                    "Downloading yt-dlp..."
                                                } else {
                                                    "Install / Update Managed yt-dlp"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.install_managed_ytdlp(cx);
                                                })),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        beta_section("Velopack Auto-Updates (S3 / HTTP Feed)").child(
                            div()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::ink_muted())
                                        .child(self.update_status.label()),
                                )
                                .child(Input::new(&self.update_url_input))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("check-updates-btn")
                                                .label("Check for Updates")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.check_velopack_updates(cx);
                                                })),
                                        )
                                        .children(update_available.then(|| {
                                            Button::new("apply-update-btn")
                                                .primary()
                                                .label("Download & Restart")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.apply_velopack_update(cx);
                                                }))
                                        })),
                                ),
                        ),
                    ),
            )
    }
}

fn beta_section(title: &str) -> Div {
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
