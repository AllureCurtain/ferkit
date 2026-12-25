//! Visual CyberChef-style Recipe Pipeline Composer (`PipelineCanvas`).
//!
//! Lets users search & add any of the registered tools, configure per-step `key=value` options,
//! click any step `#N` to inspect its intermediate output, and copy the equivalent `ferkit pipe` CLI command.

use ferkit_core::{StepTrace, ToolRegistry};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, Input, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectState};
use gpui_kit::component::{
    h_flex, h_resizable, resizable_panel, v_flex, ActiveTheme as _, Disableable as _, Icon,
    IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::SavedPipelineRecipe;
use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::views::editor_pane::PaneMetrics;
use crate::workspace::pipeline::PipelineToolOption;
use crate::workspace::FerKitWorkspace;

/// Common high-value atomic step IDs shown as one-click `+ Add Step` pills.
const QUICK_STEP_IDS: &[&str] = &[
    "url-decode",
    "base64-decode",
    "gzip-decompress",
    "json-format",
    "json-query",
    "json-schema-gen",
    "html-decode",
    "unicode-unescape",
    "line-tools",
    "hash",
    "base64-encode",
];

pub struct PipelineCanvasProps<'a> {
    pub registry: &'a ToolRegistry,
    pub steps: &'a [String],
    pub arg_inputs: &'a [Entity<InputState>],
    pub tool_picker: &'a Entity<SelectState<SearchableVec<PipelineToolOption>>>,
    pub saved_recipes: &'a [SavedPipelineRecipe],
    pub project_recipes: &'a [ferkit_core::ProjectRecipe],
    pub recipe_name_input: &'a Entity<InputState>,
    pub traces: &'a [StepTrace],
    pub selected_step: Option<usize>,
    pub cli_command: Result<&'a str, &'a ferkit_core::ToolError>,
    pub editing_step: Option<usize>,
    pub cli_copied: bool,
    pub locale: Locale,
    pub editor_font_size: u16,
    pub primary_input: &'a Entity<EditorState>,
    pub output_editor: &'a Entity<EditorState>,
    pub primary_metrics: PaneMetrics,
    pub output_metrics: PaneMetrics,
}

pub fn render_pipeline_canvas(
    props: PipelineCanvasProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let PipelineCanvasProps {
        registry,
        steps,
        arg_inputs,
        tool_picker,
        saved_recipes,
        project_recipes,
        recipe_name_input,
        traces,
        selected_step,
        cli_command,
        editing_step,
        cli_copied,
        locale,
        editor_font_size,
        primary_input,
        output_editor,
        primary_metrics,
        output_metrics,
    } = props;
    let theme = cx.theme().clone();
    let total_tools = registry.list().len();

    // Dynamically pack quick-step pills to fit inside the 368px recipe panel without right-edge clipping
    let mut quick_rows = v_flex().w_full().flex_shrink_0().gap_1();
    let mut pill_row: Vec<AnyElement> = Vec::new();
    let mut used_px = 0.0f32;
    const PANEL_PILL_BUDGET: f32 = 336.0;
    const PILL_GAP: f32 = 4.0;
    for &tool_id in QUICK_STEP_IDS {
        let label = locale.quick_step_label(tool_id);
        let pill_w: f32 = label
            .chars()
            .map(|c| if c.is_ascii() { 7.0 } else { 13.0 })
            .sum::<f32>()
            + 20.0;
        if !pill_row.is_empty() && used_px + PILL_GAP + pill_w > PANEL_PILL_BUDGET {
            let mut row = h_flex().w_full().flex_shrink_0().items_center().gap_1();
            for el in pill_row.drain(..) {
                row = row.child(el);
            }
            quick_rows = quick_rows.child(row);
            used_px = 0.0;
        }
        if !pill_row.is_empty() {
            used_px += PILL_GAP;
        }
        used_px += pill_w;
        pill_row.push(
            Button::new(SharedString::from(format!("pipe-quick-add-{tool_id}")))
                .outline()
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pipeline_add_step(tool_id, window, cx);
                }))
                .into_any_element(),
        );
    }
    if !pill_row.is_empty() {
        let mut row = h_flex().w_full().flex_shrink_0().items_center().gap_1();
        for el in pill_row {
            row = row.child(el);
        }
        quick_rows = quick_rows.child(row);
    }

    let mut steps_list = v_flex()
        .id("pipeline-steps-scroll")
        .gap_2()
        .flex_1()
        .min_h(px(140.0))
        .overflow_y_scroll()
        .p_3();

    if steps.is_empty() {
        steps_list = steps_list.child(
            div()
                .py_8()
                .text_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(locale.pipeline_empty()),
        );
    } else {
        let step_count = steps.len();
        for (idx, tool_id) in steps.iter().enumerate() {
            let resolved_tool = registry.get(tool_id);
            let has_options = resolved_tool
                .as_ref()
                .map(|t| !t.options_schema().is_empty())
                .unwrap_or(false);
            let tool_name = SharedString::from(
                resolved_tool
                    .map(|t| locale.tool_name(t.id(), t.name()))
                    .unwrap_or(tool_id.as_str())
                    .to_owned(),
            );
            let trace = traces.get(idx);
            let is_inspected = selected_step == Some(idx);

            let inspect_btn = Button::new(SharedString::from(format!("pipe-inspect-{idx}")))
                .xsmall()
                .icon(IconName::Eye)
                .label(if is_inspected {
                    locale.viewing_label()
                } else {
                    locale.inspect_label()
                });
            let inspect_btn = if is_inspected {
                inspect_btn.primary()
            } else {
                inspect_btn.ghost()
            };

            steps_list = steps_list.child(
                v_flex()
                    .gap_1p5()
                    .p_2p5()
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(if is_inspected {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .bg(theme.list_head)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(4.0))
                                            .bg(theme.primary)
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.primary_foreground)
                                            .child(format!("#{}", idx + 1)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .truncate()
                                            .child(tool_name),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_0p5()
                                    .child(inspect_btn.on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            let next = if this.pipeline_selected_step() == Some(idx)
                                            {
                                                None
                                            } else {
                                                Some(idx)
                                            };
                                            this.pipeline_select_step(next, window, cx);
                                        },
                                    )))
                                    .when(idx > 0, |row| {
                                        row.child(
                                            Button::new(SharedString::from(format!(
                                                "pipe-up-{idx}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::ArrowUp)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.pipeline_move_step(idx, idx - 1, window, cx);
                                            })),
                                        )
                                    })
                                    .when(idx + 1 < step_count, |row| {
                                        row.child(
                                            Button::new(SharedString::from(format!(
                                                "pipe-down-{idx}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::ArrowDown)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.pipeline_move_step(idx, idx + 1, window, cx);
                                            })),
                                        )
                                    })
                                    .child(
                                        Button::new(SharedString::from(format!("pipe-del-{idx}")))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Close)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.pipeline_remove_step(idx, window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .when(has_options, |card| {
                        if let Some(arg_state) = arg_inputs.get(idx) {
                            card.child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .child(Input::new(arg_state).xsmall()),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("edit-step-{idx}")))
                                            .outline()
                                            .xsmall()
                                            .label(if editing_step == Some(idx) {
                                                locale.ui("done_edit")
                                            } else {
                                                locale.ui("edit_params")
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.edit_step(idx, window, cx)
                                            })),
                                    ),
                            )
                        } else {
                            card
                        }
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tool_id.clone())
                            .when_some(trace, |row, tr| {
                                row.child(format!(
                                    "{:.2} ms · {}",
                                    (tr.duration_us as f64) / 1000.0,
                                    format_bytes(tr.output_bytes)
                                ))
                            }),
                    ),
            );
        }
    }

    let output_header_title = match selected_step {
        Some(idx) => {
            let step_tool = steps.get(idx).map(String::as_str).unwrap_or("step");
            locale.pipeline_step_output(idx + 1, step_tool)
        }
        None => locale.pipeline_final_output().to_owned(),
    };

    let mut saved_recipe_rows = v_flex()
        .id("pipeline-saved-recipes-scroll")
        .gap_1()
        .max_h(px(96.0))
        .overflow_y_scroll();
    for (idx, recipe) in saved_recipes.iter().enumerate() {
        let step_badge = format!("{}", recipe.steps.len());
        let recipe_name = recipe.name.clone();
        saved_recipe_rows = saved_recipe_rows.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    div()
                        .id(SharedString::from(format!("pipe-load-recipe-{idx}")))
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_between()
                        .gap_1p5()
                        .cursor_pointer()
                        .hover(|h| h.text_color(theme.primary))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.pipeline_load_recipe(idx, window, cx);
                        }))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.foreground)
                                .truncate()
                                .child(recipe_name),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1()
                                .rounded(px(3.0))
                                .bg(theme.secondary)
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(step_badge),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("pipe-del-recipe-{idx}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .tooltip(locale.delete_recipe_tip())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pipeline_delete_recipe(idx, cx);
                        })),
                ),
        );
    }

    let mut project_recipe_badges = h_flex().w_full().flex_wrap().items_center().gap_1();
    for (idx, recipe) in project_recipes.iter().enumerate() {
        let label = format!("{} ({})", recipe.name, recipe.steps.len());
        project_recipe_badges = project_recipe_badges.child(
            Button::new(SharedString::from(format!(
                "pipe-load-project-recipe-{idx}"
            )))
            .outline()
            .xsmall()
            .icon(IconName::FolderOpen)
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pipeline_load_project_recipe(idx, window, cx);
            })),
        );
    }

    let saved_recipes_section = v_flex()
        .id("pipeline-recipes-scroll")
        .flex_shrink_0()
        .max_h(px(155.0))
        .overflow_y_scroll()
        .gap_1p5()
        .p_3()
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.list_head)
        .child(
            h_flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground)
                .child(Icon::new(IconName::BookOpen).xsmall())
                .child(locale.saved_recipes_label(saved_recipes.len())),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(recipe_name_input).xsmall()),
                )
                .child(
                    Button::new("pipe-save-recipe")
                        .outline()
                        .xsmall()
                        .icon(IconName::Plus)
                        .label(locale.save_recipe_btn())
                        .disabled(cli_command.is_err())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pipeline_save_current_recipe(window, cx);
                        })),
                ),
        )
        .when(!saved_recipes.is_empty(), |box_el| {
            box_el.child(saved_recipe_rows)
        })
        .when(!project_recipes.is_empty(), |box_el| {
            box_el.child(
                v_flex()
                    .gap_1()
                    .pt_1p5()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(Icon::new(IconName::FolderOpen).xsmall())
                            .child(locale.project_recipes_label(project_recipes.len())),
                    )
                    .child(project_recipe_badges),
            )
        });

    let recipe_column =
        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .p_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.list_head)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(locale.recipe_steps(steps.len())),
                            )
                            .child(
                                Button::new("pipe-clear-steps")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .label(locale.clear_label())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pipeline_clear_steps(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div().w_full().child(
                            Select::new(tool_picker)
                                .id("pipe-all-tools-picker")
                                .small()
                                .placeholder(locale.pipeline_add_placeholder(total_tools))
                                .search_placeholder(locale.pipeline_search_placeholder())
                                .accessibility_label(locale.add_pipeline_step_a11y()),
                        ),
                    )
                    .child(quick_rows)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("import-recipe")
                                    .xsmall()
                                    .outline()
                                    .label(locale.ui("import_recipe"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_recipe(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("export-recipe")
                                    .xsmall()
                                    .outline()
                                    .disabled(cli_command.is_err())
                                    .label(locale.ui("export_recipe"))
                                    .on_click(cx.listener(|this, _, _, cx| this.export_recipe(cx))),
                            ),
                    ),
            )
            .child(steps_list)
            .child(saved_recipes_section)
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_1p5()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.list_head)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(Icon::new(IconName::SquareTerminal).xsmall())
                                    .child(locale.equivalent_cli()),
                            )
                            .child(
                                Button::new("pipe-copy-cli")
                                    .disabled(cli_command.is_err())
                                    .outline()
                                    .xsmall()
                                    .icon(if cli_copied {
                                        IconName::Check
                                    } else {
                                        IconName::Copy
                                    })
                                    .label(if cli_copied {
                                        locale.copied_label()
                                    } else {
                                        locale.copy_cli()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_pipeline_cli(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .p_2()
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(cli_command.map(str::to_owned).unwrap_or_else(|e| {
                                locale.localize_error(&e.to_string()).to_string()
                            })),
                    ),
            );

    div().size_full().overflow_hidden().child(
        h_resizable("ferkit-pipeline-three-column")
            .child(resizable_panel().size(px(368.0)).child(recipe_column))
            .child(
                resizable_panel().child(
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
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(locale.pipeline_input_title()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(locale.lines_and_bytes(
                                            primary_metrics.lines,
                                            &format_bytes(primary_metrics.bytes),
                                        )),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    Editor::new(primary_input)
                                        .h(relative(1.0))
                                        .w_full()
                                        .text_size(px(f32::from(editor_font_size)))
                                        .bordered(false),
                                ),
                        ),
                ),
            )
            .child(
                resizable_panel().child(
                    v_flex()
                        .size_full()
                        .overflow_hidden()
                        .bg(theme.background)
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_between()
                                .gap_2()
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
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if selected_step.is_some() {
                                                    theme.info
                                                } else {
                                                    theme.foreground
                                                })
                                                .truncate()
                                                .child(output_header_title),
                                        )
                                        .when(selected_step.is_some(), |row| {
                                            row.child(
                                                Button::new("pipe-view-final-output")
                                                    .outline()
                                                    .xsmall()
                                                    .label(locale.show_final())
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.pipeline_select_step(
                                                                None, window, cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        }),
                                )
                                .child(div().text_xs().text_color(theme.muted_foreground).child(
                                    locale.lines_and_bytes(
                                        output_metrics.lines,
                                        &format_bytes(output_metrics.bytes),
                                    ),
                                )),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    Editor::new(output_editor)
                                        .h(relative(1.0))
                                        .w_full()
                                        .text_size(px(f32::from(editor_font_size)))
                                        .readonly(true)
                                        .bordered(false),
                                ),
                        ),
                ),
            ),
    )
}
