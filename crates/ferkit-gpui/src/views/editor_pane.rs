//! Dual-pane large-text editor (`DualPaneTransform`), two-pane compare (`TwoPaneCompare`),
//! and virtualized native `Diff` view (`SideBySideDiff`).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffMode, DiffState};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::{
    h_flex, h_resizable, resizable_panel, v_flex, v_resizable, ActiveTheme as _, Disableable as _,
    Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::{format_bytes, shortcut_label};
use crate::views::preview::{render_visual_preview, InteractivePreviewState, VisualPreview};
use crate::views::ToolViewLayout;
use crate::workspace::io::AttachedBinaryFile;
use crate::workspace::FerKitWorkspace;

/// Lightweight metrics parsed from `text-diff` structured output.
#[derive(Debug, Clone, Copy, Default)]
pub struct DiffStats {
    pub additions: usize,
    pub removals: usize,
    pub hunks: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PaneMetrics {
    pub lines: usize,
    pub bytes: usize,
}

pub struct EditorAreaProps<'a> {
    pub layout: ToolViewLayout,
    pub active_tool_id: &'static str,
    pub two_pane_default_labels: (&'static str, &'static str, &'static str),
    pub locale: Locale,
    pub soft_wrap: bool,
    pub editor_font_size: u16,
    pub split_ratio: f32,
    pub available_width: f32,
    pub visual_preview: Option<&'a VisualPreview>,
    pub interactive_preview: InteractivePreviewState<'a>,
    pub preview_mode_visual: bool,
    pub primary_input: &'a Entity<EditorState>,
    pub secondary_input: &'a Entity<EditorState>,
    pub output_editor: &'a Entity<EditorState>,
    pub diff_state: &'a Entity<DiffState>,
    pub diff_mode: DiffMode,
    pub primary_metrics: PaneMetrics,
    pub secondary_metrics: PaneMetrics,
    pub output_metrics: PaneMetrics,
    pub diff_stats: Option<DiffStats>,
    pub is_running: bool,
    pub last_error: Option<&'a str>,
    pub regex_match_count: Option<usize>,
    pub change_count: usize,
    pub tree: Option<AnyElement>,
    pub grid: Option<AnyElement>,
    pub apply_edit: bool,
    pub attached_binary: Option<&'a AttachedBinaryFile>,
    pub attached_multi_files: &'a [AttachedBinaryFile],
    pub supports_key_capture: bool,
    pub key_capture_focus: &'a FocusHandle,
    pub key_capture_focused: bool,
}

pub fn render_editor_area(
    props: EditorAreaProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let EditorAreaProps {
        layout,
        active_tool_id,
        two_pane_default_labels,
        locale,
        soft_wrap,
        editor_font_size,
        split_ratio,
        available_width,
        visual_preview,
        interactive_preview,
        preview_mode_visual,
        primary_input,
        secondary_input,
        output_editor,
        diff_state,
        diff_mode,
        primary_metrics,
        secondary_metrics,
        output_metrics,
        diff_stats,
        is_running,
        last_error,
        regex_match_count,
        change_count,
        tree,
        grid,
        apply_edit,
        attached_binary,
        attached_multi_files,
        supports_key_capture,
        key_capture_focus,
        key_capture_focused,
    } = props;
    let grid_toggle = (grid.is_some() || visual_preview.is_some())
        .then(|| render_preview_mode_toggle(preview_mode_visual, locale, cx));
    let grid = grid.filter(|_| preview_mode_visual);
    let font_px = px(f32::from(editor_font_size));
    let wrap_controls = render_editor_controls(soft_wrap, editor_font_size, locale, cx);

    match layout {
        ToolViewLayout::SideBySideDiff => div()
            .size_full()
            .overflow_hidden()
            .child(
                v_resizable("ferkit-diff-vertical-split")
                    .child(
                        resizable_panel().child(
                            h_resizable("ferkit-diff-inputs-split")
                                .child(
                                    resizable_panel().child(render_pane_card(
                                        PaneCardProps {
                                            title: locale.original_left(),
                                            locale,
                                            metrics: primary_metrics,
                                            regex_matches: None,
                                            attached_binary: None,
                                            header_extra: Some(wrap_controls),
                                            content: Editor::new(primary_input)
                                                .h(relative(1.0))
                                                .w_full()
                                                .text_size(font_px)
                                                .bordered(false)
                                                .into_any_element(),
                                        },
                                        cx,
                                    )),
                                )
                                .child(
                                    resizable_panel().child(render_pane_card(
                                        PaneCardProps {
                                            title: locale.modified_right(),
                                            locale,
                                            metrics: secondary_metrics,
                                            regex_matches: None,
                                            attached_binary: None,
                                            header_extra: None,
                                            content: Editor::new(secondary_input)
                                                .h(relative(1.0))
                                                .w_full()
                                                .text_size(font_px)
                                                .bordered(false)
                                                .into_any_element(),
                                        },
                                        cx,
                                    )),
                                ),
                        ),
                    )
                    .child(resizable_panel().child(render_native_diff_card(
                        &NativeDiffCardProps {
                            diff_state,
                            diff_mode,
                            soft_wrap,
                            locale,
                            metrics: output_metrics,
                            diff_stats,
                            is_running,
                            last_error,
                        },
                        cx,
                    ))),
            )
            .into_any_element(),
        ToolViewLayout::TwoPaneCompare => {
            let (left_title, right_title, out_title) =
                locale.two_pane_titles(active_tool_id, two_pane_default_labels);
            div()
                .size_full()
                .overflow_hidden()
                .child(
                    v_resizable("ferkit-compare-vertical-split")
                        .child(
                            resizable_panel().child(
                                h_resizable("ferkit-compare-inputs-split")
                                    .child(
                                        resizable_panel().child(render_pane_card(
                                            PaneCardProps {
                                                title: left_title,
                                                locale,
                                                metrics: primary_metrics,
                                                regex_matches: None,
                                                attached_binary: None,
                                                header_extra: Some(wrap_controls),
                                                content: Editor::new(primary_input)
                                                    .h(relative(1.0))
                                                    .w_full()
                                                    .text_size(font_px)
                                                    .bordered(false)
                                                    .into_any_element(),
                                            },
                                            cx,
                                        )),
                                    )
                                    .child(
                                        resizable_panel().child(render_pane_card(
                                            PaneCardProps {
                                                title: right_title,
                                                locale,
                                                metrics: secondary_metrics,
                                                regex_matches: None,
                                                attached_binary: None,
                                                header_extra: None,
                                                content: Editor::new(secondary_input)
                                                    .h(relative(1.0))
                                                    .w_full()
                                                    .text_size(font_px)
                                                    .bordered(false)
                                                    .into_any_element(),
                                            },
                                            cx,
                                        )),
                                    ),
                            ),
                        )
                        .child(
                            resizable_panel().child(render_pane_card(
                                PaneCardProps {
                                    title: out_title,
                                    locale,
                                    metrics: output_metrics,
                                    regex_matches: (change_count > 0).then_some(change_count),
                                    attached_binary: None,
                                    header_extra: grid_toggle,
                                    content: grid
                                        .or_else(|| {
                                            visual_preview.filter(|_| preview_mode_visual).map(
                                                |prev| {
                                                    render_visual_preview(
                                                        prev,
                                                        interactive_preview,
                                                        locale,
                                                        cx,
                                                    )
                                                },
                                            )
                                        })
                                        .unwrap_or_else(|| {
                                            Editor::new(output_editor)
                                                .h(relative(1.0))
                                                .w_full()
                                                .text_size(font_px)
                                                .readonly(true)
                                                .bordered(false)
                                                .into_any_element()
                                        }),
                                },
                                cx,
                            )),
                        ),
                )
                .into_any_element()
        }
        ToolViewLayout::DualPaneTransform | ToolViewLayout::PipelineCanvas => {
            let preview_toggle = if apply_edit {
                Some(
                    Button::new("apply-json")
                        .small()
                        .label(locale.ui("tree_apply"))
                        .on_click(cx.listener(|ws, _, window, cx| ws.apply_json_edit(window, cx)))
                        .into_any_element(),
                )
            } else {
                grid_toggle
            };
            let output_body = match (tree.or(grid), visual_preview, preview_mode_visual) {
                (Some(tree), _, _) => tree,
                (None, Some(prev), true) => {
                    render_visual_preview(prev, interactive_preview, locale, cx)
                }
                _ => Editor::new(output_editor)
                    .h(relative(1.0))
                    .w_full()
                    .text_size(font_px)
                    .readonly(true)
                    .bordered(false)
                    .into_any_element(),
            };

            let ws_weak = cx.weak_entity();
            let initial_left_px = (available_width * split_ratio.clamp(0.2, 0.8)).max(200.0);
            let primary_content = if !attached_multi_files.is_empty() {
                let strip = render_multi_file_strip(attached_multi_files, locale, cx);
                v_flex()
                    .size_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(strip)
                    .child(
                        div().flex_1().min_h_0().w_full().child(
                            Editor::new(primary_input)
                                .h(relative(1.0))
                                .w_full()
                                .text_size(font_px)
                                .bordered(false),
                        ),
                    )
                    .into_any_element()
            } else if supports_key_capture {
                let theme = cx.theme().clone();
                let capture_focus = key_capture_focus.clone();
                let capture_bar = h_flex()
                    .id("ferkit-key-capture")
                    .track_focus(key_capture_focus)
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .mx_3()
                    .mt_2()
                    .mb_1()
                    .px_3()
                    .py_2()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(if key_capture_focused {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        capture_focus.focus(window, cx);
                    })
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.handle_key_capture(&event.keystroke, true, event.is_held, window, cx);
                    }))
                    .on_key_up(cx.listener(|this, event: &KeyUpEvent, window, cx| {
                        cx.stop_propagation();
                        this.handle_key_capture(&event.keystroke, false, false, window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if key_capture_focused {
                                theme.primary
                            } else {
                                theme.foreground
                            })
                            .child(Icon::new(IconName::SquareTerminal).xsmall())
                            .child(locale.ui("key_capture")),
                    );
                v_flex()
                    .size_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(capture_bar)
                    .child(
                        div().flex_1().min_h_0().w_full().child(
                            Editor::new(primary_input)
                                .h(relative(1.0))
                                .w_full()
                                .text_size(font_px)
                                .bordered(false),
                        ),
                    )
                    .into_any_element()
            } else {
                Editor::new(primary_input)
                    .h(relative(1.0))
                    .w_full()
                    .text_size(font_px)
                    .bordered(false)
                    .into_any_element()
            };

            div()
                .size_full()
                .overflow_hidden()
                .child(
                    h_resizable("ferkit-dual-pane-split")
                        .on_resize(move |state, _, cx| {
                            let sizes = state.read(cx).sizes();
                            if sizes.len() >= 2 {
                                let left = f32::from(sizes[0]);
                                let total = left + f32::from(sizes[1]);
                                if total > 1.0 {
                                    let ratio = left / total;
                                    let _ = ws_weak.update(cx, |ws, _| {
                                        ws.set_split_ratio(ratio);
                                    });
                                }
                            }
                        })
                        .child(
                            resizable_panel()
                                .size(px(initial_left_px))
                                .child(render_pane_card(
                                    PaneCardProps {
                                        title: locale.input_label(),
                                        locale,
                                        metrics: primary_metrics,
                                        regex_matches: regex_match_count,
                                        attached_binary,
                                        header_extra: Some(wrap_controls),
                                        content: primary_content,
                                    },
                                    cx,
                                )),
                        )
                        .child(resizable_panel().child(render_pane_card(
                            PaneCardProps {
                                title: locale.output_label(),
                                locale,
                                metrics: output_metrics,
                                regex_matches: None,
                                attached_binary: None,
                                header_extra: preview_toggle,
                                content: output_body,
                            },
                            cx,
                        ))),
                )
                .into_any_element()
        }
    }
}

fn render_multi_file_strip(
    files: &[AttachedBinaryFile],
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let total = files.len();
    let total_bytes: usize = files.iter().map(|f| f.bytes_len).sum();
    let mut rows = v_flex()
        .id("multi-file-attachment-list")
        .w_full()
        .max_h(px(140.0))
        .overflow_y_scroll()
        .gap_1();

    for (idx, file) in files.iter().enumerate() {
        let name = file
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let size = format_bytes(file.bytes_len);
        rows = rows.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_0p5()
                .rounded(px(4.0))
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}.", idx + 1)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.foreground)
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .child(size),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_0p5()
                        .child(
                            Button::new(SharedString::from(format!("multi-file-up-{idx}")))
                                .ghost()
                                .xsmall()
                                .disabled(idx == 0)
                                .label("↑")
                                .tooltip(locale.ui("move_up"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.move_multi_file_up(idx, window, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("multi-file-down-{idx}")))
                                .ghost()
                                .xsmall()
                                .disabled(idx + 1 >= total)
                                .label("↓")
                                .tooltip(locale.ui("move_down"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.move_multi_file_down(idx, window, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("multi-file-remove-{idx}")))
                                .ghost()
                                .xsmall()
                                .label("×")
                                .tooltip(locale.ui("remove_file"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.remove_multi_file(idx, window, cx);
                                })),
                        ),
                ),
        );
    }

    v_flex()
        .flex_shrink_0()
        .w_full()
        .gap_1p5()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(format!("{} ({total})", locale.ui("attached_files")))
                        .child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(theme.muted_foreground)
                                .child(format_bytes(total_bytes)),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("multi-file-add")
                                .outline()
                                .xsmall()
                                .icon(IconName::FolderOpen)
                                .label(locale.ui("add_files"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt_open_file(window, cx);
                                })),
                        )
                        .child(
                            Button::new("multi-file-clear")
                                .ghost()
                                .xsmall()
                                .label(locale.ui("clear_files"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_multi_files(window, cx);
                                })),
                        ),
                ),
        )
        .child(rows)
        .into_any_element()
}

pub(crate) fn render_editor_controls(
    soft_wrap: bool,
    editor_font_size: u16,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let wrap_shortcut = if cfg!(target_os = "macos") {
        "⌥Z"
    } else {
        "Alt+Z"
    };
    let wrap_btn = Button::new("editor-toggle-wrap")
        .xsmall()
        .label(locale.wrap_label())
        .tooltip(locale.wrap_tip(wrap_shortcut));
    let wrap_btn = if soft_wrap {
        wrap_btn.primary()
    } else {
        wrap_btn.ghost()
    };

    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .child(wrap_btn.on_click(cx.listener(|this, _, window, cx| {
            this.toggle_soft_wrap(window, cx);
        })))
        .child(
            h_flex()
                .items_center()
                .gap_0p5()
                .px_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    Button::new("editor-font-dec")
                        .ghost()
                        .xsmall()
                        .label("A-")
                        .tooltip(locale.font_zoom_dec_tip(&shortcut_label("-")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.adjust_editor_font_size(-1, cx);
                        })),
                )
                .child(
                    Button::new("editor-font-reset")
                        .ghost()
                        .xsmall()
                        .label(format!("{editor_font_size}px"))
                        .tooltip(locale.font_zoom_reset_tip(&shortcut_label("0")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reset_editor_font_size(cx);
                        })),
                )
                .child(
                    Button::new("editor-font-inc")
                        .ghost()
                        .xsmall()
                        .label("A+")
                        .tooltip(locale.font_zoom_inc_tip(&shortcut_label("+")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.adjust_editor_font_size(1, cx);
                        })),
                ),
        )
        .into_any_element()
}

fn render_preview_mode_toggle(
    preview_mode_visual: bool,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let visual_btn = Button::new("output-mode-visual")
        .xsmall()
        .icon(IconName::Eye)
        .label(locale.preview_label());
    let visual_btn = if preview_mode_visual {
        visual_btn.primary()
    } else {
        visual_btn.ghost()
    };

    let code_btn = Button::new("output-mode-code")
        .xsmall()
        .icon(IconName::SquareTerminal)
        .label(locale.code_label());
    let code_btn = if !preview_mode_visual {
        code_btn.primary()
    } else {
        code_btn.ghost()
    };

    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap_0p5()
        .p_0p5()
        .rounded(px(5.0))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(visual_btn.on_click(cx.listener(|this, _, _, cx| {
            this.set_preview_mode_visual(true, cx);
        })))
        .child(code_btn.on_click(cx.listener(|this, _, _, cx| {
            this.set_preview_mode_visual(false, cx);
        })))
        .into_any_element()
}

struct PaneCardProps<'a> {
    title: &'static str,
    locale: Locale,
    metrics: PaneMetrics,
    regex_matches: Option<usize>,
    attached_binary: Option<&'a AttachedBinaryFile>,
    header_extra: Option<AnyElement>,
    content: AnyElement,
}

fn render_pane_card(
    props: PaneCardProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let PaneCardProps {
        title,
        locale,
        metrics,
        regex_matches,
        attached_binary,
        header_extra,
        content,
    } = props;
    let theme = cx.theme().clone();
    let binary_badge = attached_binary.map(|bin| {
        let name = bin
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("binary file");
        let size = format_bytes(bin.bytes_len);
        locale.binary_badge(name, &size)
    });

    v_flex()
        .size_full()
        .overflow_hidden()
        .bg(theme.background)
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .px_3()
                .py_1p5()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.list_head)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(title),
                        )
                        .when_some(binary_badge, |row, label| {
                            row.child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .child(label)
                                    .child(
                                        Button::new("detach-binary-file")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Close)
                                            .tooltip(locale.detach_binary_tip())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.clear_input(window, cx);
                                            })),
                                    ),
                            )
                        })
                        .when_some(regex_matches, |row, count| {
                            row.child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(theme.info)
                                    .text_xs()
                                    .text_color(theme.info_foreground)
                                    .child(locale.highlighted_matches(count)),
                            )
                            .when(count > 0, |row| {
                                row.child(
                                    Button::new("previous-match")
                                        .xsmall()
                                        .ghost()
                                        .label("↑")
                                        .on_click(cx.listener(|ws, _, window, cx| {
                                            ws.navigate_match(false, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("next-match")
                                        .xsmall()
                                        .ghost()
                                        .label("↓")
                                        .on_click(cx.listener(|ws, _, window, cx| {
                                            ws.navigate_match(true, window, cx);
                                        })),
                                )
                            })
                        }),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .when_some(header_extra, |row, extra| row.child(extra))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(
                                    locale.lines_and_bytes(
                                        metrics.lines,
                                        &format_bytes(metrics.bytes),
                                    ),
                                ),
                        ),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(content),
        )
}

struct NativeDiffCardProps<'a> {
    diff_state: &'a Entity<DiffState>,
    diff_mode: DiffMode,
    soft_wrap: bool,
    locale: Locale,
    metrics: PaneMetrics,
    diff_stats: Option<DiffStats>,
    is_running: bool,
    last_error: Option<&'a str>,
}

fn render_native_diff_card(
    props: &NativeDiffCardProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let &NativeDiffCardProps {
        diff_state,
        diff_mode,
        soft_wrap,
        locale,
        metrics,
        diff_stats,
        is_running,
        last_error,
    } = props;
    let theme = cx.theme().clone();
    let is_split = matches!(diff_mode, DiffMode::Split);

    let stats_badge = diff_stats.map(|stats| {
        h_flex()
            .items_center()
            .gap_2()
            .text_xs()
            .child(
                div()
                    .text_color(theme.success)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("+{}", stats.additions)),
            )
            .child(
                div()
                    .text_color(theme.danger)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("-{}", stats.removals)),
            )
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(locale.hunks_label(stats.hunks)),
            )
    });

    let body = if is_running {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(locale.computing_diff())
            .into_any_element()
    } else if let Some(err) = last_error {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px_6()
            .text_sm()
            .text_color(theme.danger)
            .child(locale.diff_error(&locale.localize_error(err)))
            .into_any_element()
    } else {
        match diff_stats {
            Some(stats) if stats.additions > 0 || stats.removals > 0 => Diff::new(diff_state)
                .size_full()
                .soft_wrap(soft_wrap)
                .header_visible(false)
                .line_number(true)
                .change_background(true)
                .into_any_element(),
            Some(_) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(locale.buffers_identical())
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(locale.diff_ready_hint())
                .into_any_element(),
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .bg(theme.background)
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .px_3()
                .py_1p5()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.list_head)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(locale.virtualized_diff_view()),
                        )
                        .when_some(stats_badge, |row, badge| row.child(badge)),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_0p5()
                                .p_0p5()
                                .rounded(px(5.0))
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .child({
                                    let b = Button::new("diff-mode-split")
                                        .xsmall()
                                        .label(locale.split_mode());
                                    let b = if is_split { b.primary() } else { b.ghost() };
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.set_diff_mode(DiffMode::Split, cx);
                                    }))
                                })
                                .child({
                                    let b = Button::new("diff-mode-unified")
                                        .xsmall()
                                        .label(locale.unified_mode());
                                    let b = if !is_split { b.primary() } else { b.ghost() };
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.set_diff_mode(DiffMode::Unified, cx);
                                    }))
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(locale.patch_bytes(&format_bytes(metrics.bytes))),
                        ),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(body),
        )
}
