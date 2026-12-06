//! Discord Rich Presence & App/Velopack Update settings views.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::updater::UpdateStatus;

use super::TwirDesktopApp;

impl TwirDesktopApp {
    pub(crate) fn render_discord_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let card_bg = theme.secondary;
        let border = theme.border;
        let muted = theme.muted_foreground;

        div()
            .id("discord-rpc-scroll")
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
                                    .child("Discord Rich Presence"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Cross-platform local Discord IPC (Windows, macOS, Linux) with Listening status & live progress bar."),
                            ),
                    )
                    .child(
                        Button::new("save-discord-settings")
                            .primary()
                            .label("Save Settings")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_discord_and_app_settings(cx);
                            })),
                    ),
            )
            .child(
                div()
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
                                Switch::new("discord-rpc-enabled")
                                    .label("Enable Discord Listening Status")
                                    .checked(self.config.discord_rpc_enabled)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.config.discord_rpc_enabled = *checked;
                                        let _ = this.store.save_config(&this.config);
                                        this.discord.configure(
                                            *checked,
                                            this.config.discord_app_id.clone(),
                                        );
                                        this.reconcile_discord_presence();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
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
                                    .text_color(muted)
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
                                    .child(div().text_sm().child("Track Source"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(self.config.presence_source.label()),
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
            )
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
                            .child("Twir Now Playing Channel (Spotify / Last.fm / VK / Trula)"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("Optional: set your Twir Channel UUID (or resolve it by Twitch numeric user ID) so Discord RPC also works with Spotify, Last.fm, VK, and Trula."),
                    )
                    .child(Input::new(&self.channel_id_input))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.platform_id_input)))
                            .child(
                                Button::new("resolve-twitch-channel")
                                    .label("Resolve Twitch ID")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.resolve_twitch_channel(cx);
                                    })),
                            ),
                    ),
            )
    }

    pub(crate) fn render_app_settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let card_bg = theme.secondary;
        let border = theme.border;
        let muted = theme.muted_foreground;

        let ytdlp_label = match &self.audio_snapshot.ytdlp_path {
            Some(path) => format!("Detected: {}", path.display()),
            None => "Not found — install system yt-dlp or click Install yt-dlp below".to_owned(),
        };

        let update_available = matches!(self.update_status, UpdateStatus::Available { .. });

        div()
            .id("app-settings-scroll")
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
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child("App, Audio Engine & Updates"),
                    )
                    .child(
                        Button::new("save-app-settings")
                            .primary()
                            .label("Save Settings")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_discord_and_app_settings(cx);
                            })),
                    ),
            )
            // Account card
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_5()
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
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Twir OAuth Session"),
                            )
                            .child(div().text_xs().text_color(muted).child(if self.signed_in {
                                format!("Connected to {}", self.config.normalized_origin())
                            } else {
                                "Not signed in".to_owned()
                            })),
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
                                this.active_tab = super::NavTab::Player;
                                cx.notify();
                            }))
                    }),
            )
            // yt-dlp card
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
                            .child("Native YouTube Audio Engine (yt-dlp + Rodio)"),
                    )
                    .child(div().text_xs().text_color(muted).child(ytdlp_label))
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
            )
            // Velopack Updates card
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
                            .child("Velopack Auto-Updates (S3 / HTTP Feed)"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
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
            )
    }
}
