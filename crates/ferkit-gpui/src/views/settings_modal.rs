//! Lightweight Settings modal (`Cmd+,` / `Ctrl+,` or TitleBar gear button) for language,
//! appearance, clipboard smart detection, configurable global wakeup hotkey, and workspace reset.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::GLOBAL_HOTKEY_PRESETS;
use crate::i18n::Locale;
use crate::theme::shortcut_label;
use crate::workspace::io::HotkeyStatus;
use crate::workspace::FerKitWorkspace;

pub struct SettingsModalProps<'a> {
    pub locale: Locale,
    pub dark_mode: bool,
    pub auto_detect_clipboard: bool,
    pub restore_inputs: bool,
    pub hotkey_input: &'a Entity<gpui_kit::component::input::InputState>,
    pub check_updates: bool,
    pub update_label: String,
    pub global_hotkey_enabled: bool,
    pub active_hotkey_combo: &'a str,
    pub hotkey_status: &'a HotkeyStatus,
    pub recent_count: usize,
}

pub fn render_settings_modal(
    props: SettingsModalProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let SettingsModalProps {
        locale,
        dark_mode,
        auto_detect_clipboard,
        restore_inputs,
        hotkey_input,
        check_updates,
        update_label,
        global_hotkey_enabled,
        active_hotkey_combo,
        hotkey_status,
        recent_count,
    } = props;
    let theme = cx.theme().clone();
    let settings_shortcut = shortcut_label(",");

    let (status_text, status_bg, status_fg) = match hotkey_status {
        HotkeyStatus::Active(combo) => (
            format!("{} ({combo})", locale.settings_hotkey_active()),
            theme.success,
            theme.background,
        ),
        HotkeyStatus::Disabled => (
            locale.settings_hotkey_disabled().to_owned(),
            theme.muted,
            theme.muted_foreground,
        ),
        HotkeyStatus::Unavailable(combo) => (
            format!("{} ({combo})", locale.settings_hotkey_conflict()),
            theme.danger,
            theme.background,
        ),
    };

    let mut lang_row = h_flex().flex_wrap().gap_1p5();
    for candidate in Locale::ALL {
        let is_current = candidate == locale;
        let btn = Button::new(SharedString::from(format!(
            "settings-lang-{}",
            candidate.code()
        )))
        .xsmall()
        .label(candidate.native_name());
        let btn = if is_current {
            btn.primary()
        } else {
            btn.outline()
        };
        lang_row = lang_row.child(btn.on_click(cx.listener(move |this, _, window, cx| {
            this.set_locale(candidate, window, cx);
        })));
    }

    let mut hotkey_presets_row = h_flex().flex_wrap().gap_1p5();
    for &preset in GLOBAL_HOTKEY_PRESETS {
        let is_selected = active_hotkey_combo.eq_ignore_ascii_case(preset);
        let btn = Button::new(SharedString::from(format!("settings-hotkey-{preset}")))
            .xsmall()
            .label(preset);
        let btn = if is_selected {
            btn.primary()
        } else {
            btn.outline()
        };
        hotkey_presets_row =
            hotkey_presets_row.child(btn.on_click(cx.listener(move |this, _, window, cx| {
                this.set_global_hotkey_preset(Some(preset.to_owned()), window, cx);
            })));
    }

    let dark_btn = {
        let b = Button::new("settings-theme-dark")
            .xsmall()
            .icon(IconName::Moon)
            .label(locale.dark_label());
        if dark_mode {
            b.primary()
        } else {
            b.outline()
        }
    };
    let light_btn = {
        let b = Button::new("settings-theme-light")
            .xsmall()
            .icon(IconName::Sun)
            .label(locale.light_label());
        if !dark_mode {
            b.primary()
        } else {
            b.outline()
        }
    };

    let custom_shortcut = h_flex()
        .gap_2()
        .child(
            div()
                .flex_1()
                .child(gpui_kit::component::input::Input::new(hotkey_input).small()),
        )
        .child(
            Button::new("custom-hotkey")
                .outline()
                .small()
                .label(locale.ui("apply_hotkey"))
                .on_click(cx.listener(|this, _, window, cx| this.apply_hotkey(window, cx))),
        );
    let restore_row = h_flex()
        .gap_3()
        .items_center()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .gap_1()
                .text_xs()
                .child(locale.ui("restore_inputs"))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(locale.ui("restore_detail")),
                ),
        )
        .child(
            Switch::new("restore-inputs")
                .small()
                .checked(restore_inputs)
                .on_change(cx.listener(|this, on: &bool, _, cx| this.set_restore_inputs(*on, cx))),
        );
    let update_row = h_flex()
        .justify_between()
        .gap_2()
        .items_center()
        .child(
            Switch::new("auto-check-updates")
                .small()
                .checked(check_updates)
                .label(locale.ui("startup_updates"))
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    this.check_updates = *on;
                    this.persist_config();
                    cx.notify();
                })),
        )
        .child(
            Button::new("check-update")
                .outline()
                .small()
                .label(update_label)
                .on_click(cx.listener(|this, _, _, cx| this.check_release(cx))),
        );

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(0.0, 0.0, 0.0, 0.45))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_settings(window, cx);
            }),
        )
        .child(
            v_flex()
                .id("settings-modal-dialog")
                .w(px(520.0))
                .max_h(relative(0.9))
                .max_w(px(560.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_xl()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Header
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Settings).small())
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(locale.settings_title()),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(theme.muted)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(settings_shortcut),
                                ),
                        )
                        .child(
                            Button::new("settings-close-x")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_settings(window, cx);
                                })),
                        ),
                )
                // Body
                .child(
                    v_flex()
                        .id("settings-scroll")
                        .overflow_y_scroll()
                        .min_h_0()
                        .px_4()
                        .py_3()
                        .gap_4()
                        // Language
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(locale.settings_language()),
                                )
                                .child(lang_row),
                        )
                        // Appearance
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(locale.settings_appearance()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .child(dark_btn.on_click(cx.listener(
                                            |this, _, window, cx| {
                                                if !this.dark_mode {
                                                    this.toggle_theme(window, cx);
                                                }
                                            },
                                        )))
                                        .child(light_btn.on_click(cx.listener(
                                            |this, _, window, cx| {
                                                if this.dark_mode {
                                                    this.toggle_theme(window, cx);
                                                }
                                            },
                                        ))),
                                ),
                        )
                        // Clipboard auto-detect
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border)
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.foreground)
                                                .child(locale.settings_clipboard_auto()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(locale.settings_clipboard_desc()),
                                        ),
                                )
                                .child(
                                    Switch::new("settings-clipboard-switch")
                                        .small()
                                        .checked(auto_detect_clipboard)
                                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                            this.set_auto_detect_clipboard(*checked, cx);
                                        })),
                                ),
                        )
                        // Global wakeup hotkey
                        .child(
                            v_flex()
                                .gap_2()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_0p5()
                                                .child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(theme.foreground)
                                                                .child(locale.settings_hotkey()),
                                                        )
                                                        .child(
                                                            div()
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(4.0))
                                                                .bg(status_bg)
                                                                .text_xs()
                                                                .text_color(status_fg)
                                                                .child(status_text),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(locale.settings_hotkey_desc()),
                                                ),
                                        )
                                        .child(
                                            Switch::new("settings-hotkey-switch")
                                                .small()
                                                .checked(global_hotkey_enabled)
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, window, cx| {
                                                        this.set_global_hotkey_enabled(
                                                            *checked, window, cx,
                                                        );
                                                    },
                                                )),
                                        ),
                                )
                                .when(global_hotkey_enabled, |section| {
                                    section.child(
                                        v_flex()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(locale.settings_hotkey_preset()),
                                            )
                                            .child(hotkey_presets_row)
                                            .child(custom_shortcut),
                                    )
                                }),
                        )
                        .child(restore_row)
                        .child(update_row)
                        // Workspace Data
                        .child(
                            v_flex()
                                .gap_2()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(locale.settings_data()),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("settings-clear-recents")
                                                .outline()
                                                .xsmall()
                                                .label(format!(
                                                    "{} ({recent_count})",
                                                    locale.settings_clear_recents()
                                                ))
                                                .disabled(recent_count == 0)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.clear_recent_tools(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("settings-reset-options")
                                                .outline()
                                                .xsmall()
                                                .label(locale.settings_reset_options())
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.reset_saved_tool_options(window, cx);
                                                })),
                                        ),
                                ),
                        ),
                )
                // Footer
                .child(
                    h_flex()
                        .items_center()
                        .justify_end()
                        .px_4()
                        .py_2p5()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.list_head)
                        .child(
                            Button::new("settings-done-btn")
                                .primary()
                                .small()
                                .label(locale.settings_close())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_settings(window, cx);
                                })),
                        ),
                ),
        )
}
