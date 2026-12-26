//! Top parameter toolbar auto-generated from `Tool::options_schema()`, file I/O controls,
//! deterministic multi-row option packing (zero overlap on dense tools), and Smart Detection banner.

use std::collections::HashMap;
use std::sync::Arc;

use ferkit_core::{DetectionMatch, OptionKind, OptionSpec, OptionWidthHint, Tool, ToolOptions};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, NumberInput};
use gpui_kit::component::select::{SearchableVec, Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::shortcut_label;
use crate::views::editor_pane::render_editor_controls;
use crate::views::ToolViewLayout;
use crate::workspace::options::{OptionSelectChoice, SELECT_DROPDOWN_THRESHOLD};
use crate::workspace::FerKitWorkspace;

/// Estimates rendered pixel width of a short UI label (accounting for wider CJK/Hangul glyphs).
fn estimate_label_px(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 7.6 } else { 14.2 })
        .sum::<f32>()
}

/// Computes dynamic `(trigger_width, menu_width)` for a `Select` dropdown based on its choices
/// in the active `locale` so localized trigger labels never clip with ellipsis while keeping
/// compact toolbars tidy.
fn select_dropdown_widths(choices: &[&'static str], locale: Locale) -> (f32, f32) {
    let mut max_trigger = 0.0f32;
    let mut max_menu = 0.0f32;
    for &choice in choices {
        let lbl = locale.option_choice_label(choice);
        let lbl_px = estimate_label_px(lbl);
        max_trigger = max_trigger.max(lbl_px + 48.0);
        let row_px = if lbl == choice {
            lbl_px + 44.0
        } else {
            lbl_px + estimate_label_px(choice) + 64.0
        };
        max_menu = max_menu.max(row_px);
    }
    let trigger_w = max_trigger.clamp(164.0, 260.0);
    let menu_w = max_menu.max(trigger_w + 16.0).clamp(228.0, 348.0);
    (trigger_w, menu_w)
}

/// Returns a balanced input box width for text options driven declaratively by `OptionSpec::width_hint`.
fn text_option_width(spec: &OptionSpec) -> f32 {
    match spec.width_hint {
        OptionWidthHint::Wide => 240.0,
        OptionWidthHint::Compact => 132.0,
        OptionWidthHint::Normal => 176.0,
    }
}

/// Estimates the full outer pixel width of an option control so multi-row packing matches
/// the real viewport width without relying on Taffy's `flex_wrap` height calculation.
fn estimate_control_px(spec: &OptionSpec, localized_label: &str, locale: Locale) -> f32 {
    let label_px = estimate_label_px(localized_label);
    match &spec.kind {
        OptionKind::Bool => label_px + 60.0,
        OptionKind::Int { min, max } => {
            let wide_num = max.is_none_or(|hi| hi > 9_999) || min.is_none();
            let input_w = if wide_num { 140.0 } else { 104.0 };
            label_px + input_w + 22.0
        }
        OptionKind::Select { choices } if choices.len() > SELECT_DROPDOWN_THRESHOLD => {
            let (trigger_w, _) = select_dropdown_widths(choices, locale);
            label_px + trigger_w + 22.0
        }
        OptionKind::Select { choices } => {
            let pills_px: f32 = choices
                .iter()
                .map(|c| estimate_label_px(locale.option_choice_label(c)) + 20.0)
                .sum::<f32>()
                + (choices.len().saturating_sub(1) as f32 * 4.0)
                + 16.0;
            label_px + pills_px + 22.0
        }
        _ => label_px + text_option_width(spec) + 22.0,
    }
}

pub struct ToolbarProps<'a> {
    pub tool: Option<&'a Arc<dyn Tool>>,
    pub layout: ToolViewLayout,
    pub locale: Locale,
    pub soft_wrap: bool,
    pub editor_font_size: u16,
    pub available_width: f32,
    pub options: &'a ToolOptions,
    pub text_inputs: &'a HashMap<String, Entity<InputState>>,
    pub int_inputs: &'a HashMap<String, Entity<InputState>>,
    pub select_states: &'a HashMap<String, Entity<SelectState<SearchableVec<OptionSelectChoice>>>>,
    pub clipboard_banner: Option<&'a DetectionMatch>,
    pub auto_run: bool,
    pub is_running: bool,
    pub can_export: bool,
    pub elapsed: f32,
    pub active_step: usize,
    pub step_count: usize,
    pub copied_feedback: bool,
    pub saved_feedback: bool,
    pub last_duration_ms: Option<f64>,
    pub last_error: Option<&'a str>,
    pub options_expanded: bool,
}

const COLLAPSED_OPTION_LIMIT: usize = 5;

pub fn render_toolbar(
    props: &ToolbarProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let &ToolbarProps {
        tool,
        layout,
        locale,
        soft_wrap,
        editor_font_size,
        available_width,
        options,
        text_inputs,
        int_inputs,
        select_states,
        clipboard_banner,
        auto_run,
        is_running,
        can_export,
        elapsed,
        active_step,
        step_count,
        copied_feedback,
        saved_feedback,
        last_duration_ms,
        last_error,
        options_expanded,
    } = props;
    let theme = cx.theme().clone();

    let (title, badge_id, summary, specs) = match tool {
        Some(t) => (
            locale.tool_name(t.id(), t.name()),
            t.id(),
            locale.tool_summary(t.id(), t.summary()),
            t.options_schema(),
        ),
        None => (
            locale.recipe_pipeline_composer(),
            "ferkit pipe",
            locale.pipeline_summary(),
            Vec::new(),
        ),
    };

    // Pack parameter controls into deterministic fixed-height horizontal rows so multi-option
    // toolbars (e.g. list-convert, webhook-verify, regex-test) expand their container cleanly
    // and NEVER bleed over the Input / Output pane header below.
    let row_budget = (available_width - 72.0).max(360.0);
    let mut param_rows_container = v_flex().w_full().flex_shrink_0().gap_2();

    if specs.is_empty() {
        if layout == ToolViewLayout::PipelineCanvas {
            param_rows_container = param_rows_container.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(locale.pipeline_toolbar_hint()),
                    )
                    .child(render_editor_controls(
                        soft_wrap,
                        editor_font_size,
                        locale,
                        cx,
                    )),
            );
        } else {
            param_rows_container = param_rows_container.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(locale.no_configurable_params()),
            );
        }
    } else if let Some(t) = tool {
        let total_specs = specs.len();
        let has_overflow = total_specs > COLLAPSED_OPTION_LIMIT;
        let visible_limit = if has_overflow && !options_expanded {
            COLLAPSED_OPTION_LIMIT
        } else {
            total_specs
        };
        let hidden_count = total_specs.saturating_sub(COLLAPSED_OPTION_LIMIT);

        let mut current_row: Vec<AnyElement> = Vec::new();
        let mut used_px = 0.0f32;
        const ITEM_GAP: f32 = 14.0;

        for (idx, spec) in specs.into_iter().take(visible_limit).enumerate() {
            let localized_label = locale.option_label(spec.key, spec.label);
            let item_w = estimate_control_px(&spec, localized_label, locale);
            if !current_row.is_empty() && used_px + ITEM_GAP + item_w > row_budget {
                let mut row_el = h_flex().w_full().flex_shrink_0().items_center().gap_3();
                for child in current_row.drain(..) {
                    row_el = row_el.child(child);
                }
                param_rows_container = param_rows_container.child(row_el);
                used_px = 0.0;
            }
            if !current_row.is_empty() {
                used_px += ITEM_GAP;
            }
            used_px += item_w;
            current_row.push(render_option_control(
                OptionControlProps {
                    index: idx,
                    tool_id: t.id(),
                    spec,
                    localized_label,
                    locale,
                    options,
                    text_inputs,
                    int_inputs,
                    select_states,
                },
                cx,
            ));
        }

        if has_overflow {
            let toggle_label = if options_expanded {
                locale.less_options().to_owned()
            } else {
                locale.more_options(hidden_count)
            };
            let toggle_w = estimate_label_px(&toggle_label) + 28.0;
            if !current_row.is_empty() && used_px + ITEM_GAP + toggle_w > row_budget {
                let mut row_el = h_flex().w_full().flex_shrink_0().items_center().gap_3();
                for child in current_row.drain(..) {
                    row_el = row_el.child(child);
                }
                param_rows_container = param_rows_container.child(row_el);
            }
            current_row.push(
                Button::new("toolbar-toggle-options")
                    .ghost()
                    .xsmall()
                    .label(toggle_label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_options_expanded(cx);
                    }))
                    .into_any_element(),
            );
        }

        if !current_row.is_empty() {
            let mut row_el = h_flex().w_full().flex_shrink_0().items_center().gap_3();
            for child in current_row {
                row_el = row_el.child(child);
            }
            param_rows_container = param_rows_container.child(row_el);
        }
    }

    let status_chip = if is_running {
        let label = if active_step > 0 {
            format!("{active_step}/{step_count} · {elapsed:.1}s")
        } else {
            format!("{} · {elapsed:.1}s", locale.running_status())
        };
        Some((label, theme.info))
    } else if let Some(ms) = last_duration_ms {
        Some((locale.completed_in(ms), theme.muted_foreground))
    } else if last_error.is_none() {
        Some((locale.ready_status().to_owned(), theme.muted_foreground))
    } else {
        None
    };

    let open_tip = locale.open_tip(&shortcut_label("O"));
    let clear_tip = locale.clear_tip(&shortcut_label("⇧K"));
    let save_tip = locale.save_tip(&shortcut_label("S"));
    let copy_tip = locale.copy_tip(&shortcut_label("⇧C"));
    let run_tip = locale.run_tip(&shortcut_label("↵"));
    let swap_info: Option<(&'static str, String)> = match layout {
        ToolViewLayout::SideBySideDiff | ToolViewLayout::TwoPaneCompare => {
            Some((locale.swap_lr_label(), locale.swap_lr_tip().to_owned()))
        }
        ToolViewLayout::DualPaneTransform => {
            if let Some(inv) = tool.and_then(|t| t.inverse_tool_id()) {
                Some((locale.swap_flip_label(), locale.swap_flip_tool_tip(inv)))
            } else if tool.is_some_and(|t| t.can_invert_options(options)) {
                Some((
                    locale.swap_flip_label(),
                    locale.swap_flip_dir_tip().to_owned(),
                ))
            } else {
                Some((locale.swap_label(), locale.swap_tip().to_owned()))
            }
        }
        ToolViewLayout::PipelineCanvas => None,
    };

    v_flex()
        .w_full()
        .flex_shrink_0()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.background)
        .when_some(clipboard_banner, |bar, matched| {
            let localized_match_name = locale.tool_name(matched.tool_id, matched.tool_name);
            bar.child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_4()
                    .py_1p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(Icon::new(IconName::Info).xsmall())
                            .child(div().min_w_0().truncate().child(locale.smart_banner_msg(
                                localized_match_name,
                                matched.confidence * 100.0,
                            ))),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Button::new("toolbar-banner-apply")
                                    .primary()
                                    .xsmall()
                                    .label(locale.paste_and_run())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.apply_clipboard_match(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("toolbar-banner-dismiss")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dismiss_clipboard_banner(cx);
                                    })),
                            ),
                    ),
            )
        })
        .child(
            // Tool header & primary actions
            h_flex()
                .w_full()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .gap_3()
                .px_4()
                .py_2p5()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(theme.muted)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(badge_id),
                                )
                                .when_some(status_chip, |row, (label, color)| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(color)
                                            .child(label),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(summary),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .flex_shrink_0()
                        .child(
                            Switch::new("toolbar-auto-run")
                                .small()
                                .checked(auto_run)
                                .label(locale.auto_label())
                                .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                    this.set_auto_run(*checked, window, cx);
                                })),
                        )
                        .child(
                            Button::new("toolbar-open-file")
                                .outline()
                                .small()
                                .icon(IconName::FolderOpen)
                                .label(locale.open_label())
                                .tooltip(open_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt_open_file(window, cx);
                                })),
                        )
                        .child(
                            Button::new("toolbar-clear-input")
                                .ghost()
                                .small()
                                .icon(IconName::Delete)
                                .tooltip(clear_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_input(window, cx);
                                })),
                        )
                        .when_some(swap_info, |row, (label, tip)| {
                            row.child(
                                Button::new("toolbar-swap")
                                    .outline()
                                    .small()
                                    .icon(IconName::Replace)
                                    .label(label)
                                    .tooltip(tip)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.swap_io(window, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("toolbar-save-file")
                                .disabled(!can_export)
                                .outline()
                                .small()
                                .icon(if saved_feedback {
                                    IconName::Check
                                } else {
                                    IconName::HardDrive
                                })
                                .label(if saved_feedback {
                                    locale.saved_label()
                                } else {
                                    locale.save_label()
                                })
                                .tooltip(save_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt_save_output(window, cx);
                                })),
                        )
                        .child(
                            Button::new("toolbar-copy")
                                .disabled(!can_export)
                                .outline()
                                .small()
                                .icon(if copied_feedback {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                })
                                .label(if copied_feedback {
                                    locale.copied_label()
                                } else {
                                    locale.copy_label()
                                })
                                .tooltip(copy_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.copy_output(window, cx);
                                })),
                        )
                        .child(
                            Button::new("toolbar-run")
                                .primary()
                                .small()
                                .icon(if is_running {
                                    IconName::Close
                                } else {
                                    IconName::Play
                                })
                                .label(if is_running {
                                    locale.ui("cancel_action")
                                } else {
                                    locale.run_label()
                                })
                                .tooltip(if is_running {
                                    locale.ui("cancel_action").to_owned()
                                } else {
                                    run_tip
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.is_running {
                                        this.cancel_execution(cx);
                                    } else {
                                        this.trigger_execute_immediate(window, cx);
                                    }
                                })),
                        ),
                ),
        )
        .child(
            // Auto-generated options_schema parameter rows (explicitly stacked, zero overlap)
            v_flex()
                .w_full()
                .flex_shrink_0()
                .px_4()
                .py_2()
                .bg(theme.list_head)
                .child(param_rows_container),
        )
        .when_some(last_error, |bar, err| {
            bar.child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_1p5()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .text_xs()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::TriangleAlert).xsmall())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(locale.error_prefix(&locale.localize_error(err))),
                    ),
            )
        })
}

struct OptionControlProps<'a> {
    index: usize,
    tool_id: &'static str,
    spec: OptionSpec,
    localized_label: &'static str,
    locale: Locale,
    options: &'a ToolOptions,
    text_inputs: &'a HashMap<String, Entity<InputState>>,
    int_inputs: &'a HashMap<String, Entity<InputState>>,
    select_states: &'a HashMap<String, Entity<SelectState<SearchableVec<OptionSelectChoice>>>>,
}

fn render_option_label(
    index: usize,
    localized_label: &'static str,
    description: &'static str,
    muted_foreground: Hsla,
) -> impl IntoElement {
    div()
        .id(("opt-label", index))
        .flex_shrink_0()
        .cursor_default()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(muted_foreground)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(description).build(window, cx)
        })
        .child(localized_label)
}

fn render_option_control(
    props: OptionControlProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let OptionControlProps {
        index,
        tool_id,
        spec,
        localized_label,
        locale,
        options,
        text_inputs,
        int_inputs,
        select_states,
    } = props;
    let theme = cx.theme().clone();
    let key = spec.key;
    let description = locale.option_description(key, spec.description);

    match spec.kind {
        OptionKind::Bool => {
            let default_bool = spec.default.as_bool().unwrap_or(false);
            let current = options.get_bool(key, default_bool);
            Switch::new(SharedString::from(format!("opt-{tool_id}-{key}")))
                .small()
                .checked(current)
                .label(localized_label)
                .tooltip(description)
                .on_change(cx.listener(move |this, checked: &bool, window, cx| {
                    this.set_bool_option(key, *checked, window, cx);
                }))
                .into_any_element()
        }
        OptionKind::Int { min, max } => {
            let wide_num = max.is_none_or(|hi| hi > 9_999) || min.is_none();
            let width = if wide_num { px(140.0) } else { px(104.0) };

            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .child(render_option_label(
                    index,
                    localized_label,
                    description,
                    theme.muted_foreground,
                ))
                .child(match int_inputs.get(key) {
                    Some(int_state) => div()
                        .w(width)
                        .flex_shrink_0()
                        .child(
                            NumberInput::new(int_state)
                                .small()
                                .accessibility_label(localized_label),
                        )
                        .into_any_element(),
                    None => div().into_any_element(),
                })
                .into_any_element()
        }
        OptionKind::Select { choices } if choices.len() > SELECT_DROPDOWN_THRESHOLD => {
            let (trigger_w, menu_w) = select_dropdown_widths(&choices, locale);
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .child(render_option_label(
                    index,
                    localized_label,
                    description,
                    theme.muted_foreground,
                ))
                .child(match select_states.get(key) {
                    Some(select_state) => div()
                        .w(px(trigger_w))
                        .flex_shrink_0()
                        .child(
                            Select::new(select_state)
                                .id(SharedString::from(format!("opt-{tool_id}-{key}-select")))
                                .small()
                                .menu_width(px(menu_w))
                                .search_placeholder(locale.option_search_placeholder())
                                .accessibility_label(localized_label),
                        )
                        .into_any_element(),
                    None => div().into_any_element(),
                })
                .into_any_element()
        }
        OptionKind::Select { choices } => {
            let default_str = spec.default.as_str().unwrap_or("");
            let current = options.get_str(key, default_str).to_owned();

            let mut seg = h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_0p5()
                .p_0p5()
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background);

            for choice in choices {
                let is_selected = current == choice;
                let choice_str = choice.to_owned();
                let btn = Button::new(SharedString::from(format!("opt-{tool_id}-{key}-{choice}")))
                    .xsmall()
                    .label(locale.option_choice_label(choice));

                let btn = if is_selected {
                    btn.primary()
                } else {
                    btn.ghost()
                };

                seg = seg.child(btn.on_click(cx.listener(move |this, _, window, cx| {
                    this.set_select_option(key, choice_str.clone(), window, cx);
                })));
            }

            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .child(render_option_label(
                    index,
                    localized_label,
                    description,
                    theme.muted_foreground,
                ))
                .child(seg)
                .into_any_element()
        }
        OptionKind::Text => {
            let width = px(text_option_width(&spec));
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .child(render_option_label(
                    index,
                    localized_label,
                    description,
                    theme.muted_foreground,
                ))
                .child(match text_inputs.get(key) {
                    Some(input_state) => {
                        let input = Input::new(input_state).small();
                        let input = if spec.secret {
                            input.mask_toggle()
                        } else {
                            input
                        };
                        div()
                            .w(width)
                            .flex_shrink_0()
                            .child(input)
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                })
                .into_any_element()
        }
        _ => div().into_any_element(),
    }
}
