//! Twir Beta-styled Global Hotkeys settings page.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::hotkeys::{HotkeyAction, HotkeysStatus, is_linux_wayland_session};

use super::{TwirDesktopApp, theme};

impl TwirDesktopApp {
    pub(crate) fn render_hotkeys_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let header_actions = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("reset-hotkeys-defaults")
                    .ghost()
                    .label("Reset Defaults")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.reset_hotkeys_defaults(window, cx);
                    })),
            )
            .child(
                Button::new("save-hotkeys")
                    .primary()
                    .label("Save Hotkeys")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_hotkeys(cx);
                    })),
            )
            .into_any_element();

        let header = self.render_beta_page_header(
            "Global Hotkeys",
            "Control Song Requests playback, volume, and intake from anywhere on your desktop.",
            None,
            Some(header_actions),
        );

        let status = self.hotkeys.status();
        let (badge_bg, badge_fg) = match status {
            HotkeysStatus::Active(n) if *n > 0 => {
                (theme::status_success_bg(), theme::status_success_text())
            }
            HotkeysStatus::Active(_) | HotkeysStatus::Disabled => {
                (theme::bg_muted(), theme::ink_muted())
            }
            HotkeysStatus::Unavailable(_) => {
                (theme::status_warning_bg(), theme::status_warning_text())
            }
        };

        let platform_note: Option<&'static str> = match status {
            HotkeysStatus::Unavailable(_) => Some(
                "Global hotkeys are unavailable in this session. On Linux, global grabs require an X11 or XWayland display.",
            ),
            HotkeysStatus::Active(_) if is_linux_wayland_session() => Some(
                "Running on Wayland via XWayland: global shortcuts capture input from XWayland windows; native Wayland windows may require compositor keybind forwarding.",
            ),
            _ => None,
        };

        let mut rows = div().flex().flex_col();
        for (idx, action) in HotkeyAction::ALL.into_iter().enumerate() {
            let is_last = idx + 1 == HotkeyAction::ALL.len();
            rows = rows.child(self.render_hotkey_row(action, is_last, cx));
        }

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id("hotkeys-scroll")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .py_5()
                    .overflow_y_scroll()
                    .children(self.render_banner())
                    .child(
                        beta_section("Registration Status").child(
                            div()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            Switch::new("hotkeys-enabled")
                                                .label("Enable Global Hotkeys")
                                                .checked(self.config.hotkeys.enabled)
                                                .on_click(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.toggle_hotkeys_enabled(*checked, cx);
                                                    },
                                                )),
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
                                                .child(status.label()),
                                        ),
                                )
                                .children(platform_note.map(|note| {
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(theme::bg_muted())
                                        .border_1()
                                        .border_color(theme::border_popover())
                                        .text_xs()
                                        .text_color(theme::ink_secondary())
                                        .child(note)
                                })),
                        ),
                    )
                    .child(
                        beta_section("Song Request Keybinds")
                            .child(
                                div()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(theme::border_subtle())
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child(
                                        "Use modifiers (Ctrl, Shift, Alt, Super/Cmd) + a key (e.g. Ctrl+Shift+Space, Super+Shift+F9) or standalone media keys (MediaPlayPause, MediaTrackNext). Leave empty to unbind, then click Save Hotkeys.",
                                    ),
                            )
                            .child(rows),
                    ),
            )
    }

    fn render_hotkey_row(
        &self,
        action: HotkeyAction,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let error_msg = self
            .hotkey_validation_errors
            .get(&action)
            .map(String::as_str)
            .or_else(|| self.hotkeys.binding_error(action))
            .map(ToOwned::to_owned);

        let mut row = div()
            .w_full()
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_4();

        if !is_last {
            row = row.border_b_1().border_color(theme::border_subtle());
        }

        row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::ink_primary())
                        .child(action.label()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::ink_muted())
                        .child(action.description()),
                )
                .children(error_msg.map(|err| {
                    div()
                        .pt_0p5()
                        .text_xs()
                        .text_color(theme::status_danger_text())
                        .child(err)
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(236.))
                        .child(Input::new(self.hotkey_input(action))),
                )
                .child(
                    Button::new(("clear-hotkey", action.index()))
                        .ghost()
                        .label("Clear")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.clear_hotkey_input(action, window, cx);
                        })),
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
