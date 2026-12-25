//! CLI and AI Agent visual handoff launch parsing and workspace initialization.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ferkit_core::{Pipeline, SmartDetector, ToolOptions};
use gpui_kit::{Context, Window};

use crate::config::SavedPipelineRecipe;
use crate::theme::PIPELINE_TARGET_ID;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::FerKitWorkspace;

const USAGE: &str = "Usage: ferkit-gui [OPTIONS] [FILE...]\n\
Options:\n\
  -t, --tool <ID_OR_ALIAS>    Open directly to a tool\n\
  -r, --recipe <NAME>         Load a .ferkit/recipes/ recipe (or path to .json)\n\
      --recipes-dir <DIR>     Discover project recipes from <DIR>/.ferkit/recipes\n\
  -f, --file <PATH>           Load input file (repeatable)\n\
      --right-file <PATH>     Load right-pane file for two-pane diff tools\n\
  -o, --opt <KEY=VAL>         Set tool option (repeatable)\n\
      --no-run                Do not auto-run after loading\n\
      --smoke-test            Run isolated startup smoke check\n\
      --frame-bench           Run frame rendering benchmark (requires frame-bench feature)\n\
      --capture-shots <DIR>   Capture showcase screenshots (requires frame-bench feature)";

/// Parsed CLI launch arguments for `ferkit-gui`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchRequest {
    pub smoke: bool,
    pub benchmark: bool,
    pub capture_dir: Option<PathBuf>,
    pub tool: Option<String>,
    pub recipe: Option<String>,
    pub recipes_dir: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    pub right_file: Option<PathBuf>,
    pub options: Vec<(String, String)>,
    pub auto_run: bool,
}

impl LaunchRequest {
    /// Parses CLI arguments (excluding argv[0]) into a [`LaunchRequest`].
    pub fn parse_args<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let mut req = Self::default();
        let mut no_run = false;
        let mut positional_only = false;
        let mut iter = args.into_iter().map(Into::into);

        while let Some(raw) = iter.next() {
            if positional_only {
                req.files.push(PathBuf::from(raw));
                continue;
            }

            let Some(arg) = raw.to_str() else {
                // Non-UTF-8 OS paths are treated as positional file paths.
                if req.capture_dir.is_some() {
                    return Err(format!(
                        "Unexpected positional argument with --capture-shots.\n{USAGE}"
                    ));
                }
                req.files.push(PathBuf::from(raw));
                continue;
            };

            if arg == "--" {
                positional_only = true;
                continue;
            }

            if !arg.starts_with('-') || arg == "-" {
                if req.capture_dir.is_some() {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` with --capture-shots.\n{USAGE}"
                    ));
                }
                req.files.push(PathBuf::from(raw));
                continue;
            }

            let (flag, inline_val) = match arg.split_once('=') {
                Some((f, v)) => (f, Some(OsString::from(v))),
                None => (arg, None),
            };

            match flag {
                "--smoke-test" => {
                    if inline_val.is_some() {
                        return Err(format!(
                            "Flag `--smoke-test` does not take a value.\n{USAGE}"
                        ));
                    }
                    req.smoke = true;
                }
                "--frame-bench" => {
                    if inline_val.is_some() {
                        return Err(format!(
                            "Flag `--frame-bench` does not take a value.\n{USAGE}"
                        ));
                    }
                    req.benchmark = true;
                }
                "--no-run" => {
                    if inline_val.is_some() {
                        return Err(format!("Flag `--no-run` does not take a value.\n{USAGE}"));
                    }
                    no_run = true;
                }
                "--capture-shots" => {
                    let val = take_value(flag, inline_val, &mut iter)?;
                    req.capture_dir = Some(PathBuf::from(val));
                }
                "--tool" | "-t" => {
                    let val = take_utf8_value(flag, inline_val, &mut iter)?;
                    req.tool = Some(val);
                }
                "--recipe" | "-r" => {
                    let val = take_utf8_value(flag, inline_val, &mut iter)?;
                    req.recipe = Some(val);
                }
                "--recipes-dir" => {
                    let val = take_value(flag, inline_val, &mut iter)?;
                    req.recipes_dir = Some(PathBuf::from(val));
                }
                "--file" | "-f" => {
                    let val = take_value(flag, inline_val, &mut iter)?;
                    req.files.push(PathBuf::from(val));
                }
                "--right-file" => {
                    let val = take_value(flag, inline_val, &mut iter)?;
                    req.right_file = Some(PathBuf::from(val));
                }
                "--opt" | "-o" => {
                    let val = take_utf8_value(flag, inline_val, &mut iter)?;
                    let Some((k, v)) = val.split_once('=') else {
                        return Err(format!(
                            "Invalid option `{val}` for `{flag}`: expected `KEY=VAL`.\n{USAGE}"
                        ));
                    };
                    let key = k.trim();
                    if key.is_empty() {
                        return Err(format!(
                            "Empty option key in `{val}` for `{flag}`: expected `KEY=VAL`.\n{USAGE}"
                        ));
                    }
                    req.options.push((key.to_owned(), v.to_owned()));
                }
                _ => {
                    return Err(format!("Unknown argument `{arg}`.\n{USAGE}"));
                }
            }
        }

        req.auto_run = !no_run && req.has_handoff();
        Ok(req)
    }

    /// Returns `true` when any visual handoff parameter (`tool`, `recipe`, `files`, or `right_file`)
    /// was supplied on the command line.
    pub fn has_handoff(&self) -> bool {
        self.tool.is_some()
            || self.recipe.is_some()
            || !self.files.is_empty()
            || self.right_file.is_some()
    }
}

fn take_value(
    flag: &str,
    inline_val: Option<OsString>,
    iter: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    let val = match inline_val {
        Some(v) => v,
        None => iter
            .next()
            .ok_or_else(|| format!("Missing value for `{flag}`.\n{USAGE}"))?,
    };
    if val.is_empty() {
        return Err(format!("Empty value for `{flag}`.\n{USAGE}"));
    }
    Ok(val)
}

fn take_utf8_value(
    flag: &str,
    inline_val: Option<OsString>,
    iter: &mut impl Iterator<Item = OsString>,
) -> Result<String, String> {
    let val = take_value(flag, inline_val, iter)?;
    let s = val
        .into_string()
        .map_err(|_| format!("Value for `{flag}` must be valid UTF-8.\n{USAGE}"))?;
    if s.trim().is_empty() {
        return Err(format!("Empty value for `{flag}`.\n{USAGE}"));
    }
    Ok(s)
}

/// Applies a parsed [`LaunchRequest`] to an initialized [`FerKitWorkspace`].
pub(crate) fn apply_launch_request(
    ws: &mut FerKitWorkspace,
    req: &LaunchRequest,
    window: &mut Window,
    cx: &mut Context<FerKitWorkspace>,
) {
    if let Some(dir) = &req.recipes_dir {
        ws.reload_project_recipes_from(dir, cx);
    }

    if req.has_handoff() {
        ws.auto_run = req.auto_run;
    }

    if let Some(recipe_query) = &req.recipe {
        apply_recipe_handoff(ws, recipe_query, req, window, cx);
        return;
    }

    let target_tool = if let Some(raw_tool) = &req.tool {
        match ws.registry.get(raw_tool) {
            Some(tool) => Some(tool.id()),
            None => {
                ws.last_error = Some(format!("Unknown tool: `{raw_tool}`"));
                cx.notify();
                return;
            }
        }
    } else if let Some(first_file) = req.files.first().or(req.right_file.as_ref()) {
        SmartDetector::detect_file(&ws.registry, first_file)
            .ok()
            .and_then(|mut matches| matches.drain(..).next())
            .map(|m| m.tool_id)
    } else {
        None
    };

    if let Some(canonical_id) = target_tool {
        ws.select_tool(canonical_id, false, window, cx);
    }

    if !req.options.is_empty() {
        if let Err(err) = apply_tool_options(ws, &req.options, window, cx) {
            ws.last_error = Some(err);
            cx.notify();
            return;
        }
    }

    if let Some(right) = &req.right_file {
        if let Some(left) = req.files.first() {
            let paths = vec![left.clone(), right.clone()];
            ws.handle_external_paths_drop(&paths, window, cx);
        } else {
            ws.handle_external_paths_drop(std::slice::from_ref(right), window, cx);
        }
    } else if !req.files.is_empty() {
        ws.handle_external_paths_drop(&req.files, window, cx);
    } else if req.auto_run {
        ws.trigger_execute_immediate(window, cx);
    }
}

fn apply_recipe_handoff(
    ws: &mut FerKitWorkspace,
    recipe_query: &str,
    req: &LaunchRequest,
    window: &mut Window,
    cx: &mut Context<FerKitWorkspace>,
) {
    ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);

    let trimmed = recipe_query.trim();
    let stem = trimmed
        .strip_suffix(".json")
        .or_else(|| trimmed.strip_suffix(".JSON"))
        .unwrap_or(trimmed);

    let matched_idx = ws.project_recipes.iter().position(|r| {
        r.name.eq_ignore_ascii_case(trimmed)
            || r.name.eq_ignore_ascii_case(stem)
            || r.path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|file_stem| file_stem.eq_ignore_ascii_case(stem))
            || r.path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|file_name| file_name.eq_ignore_ascii_case(trimmed))
    });

    if let Some(idx) = matched_idx {
        ws.pipeline_load_project_recipe(idx, window, cx);
    } else {
        let candidate_path = Path::new(trimmed);
        if candidate_path.is_file() {
            match load_recipe_file(candidate_path, &ws.registry) {
                Ok(recipe) => {
                    ws.pipeline_steps = recipe.steps;
                    ws.pipeline_step_args = recipe.step_args;
                    ws.pipeline_selected_step = None;
                    ws.editing_step = None;
                    ws.pipeline_cli_copied = false;
                    ws.rebuild_option_inputs(window, cx);
                    ws.rebuild_pipeline_arg_inputs(window, cx);
                    if req.auto_run {
                        ws.trigger_execute_immediate(window, cx);
                    }
                    cx.notify();
                }
                Err(err) => {
                    ws.last_error = Some(format!("Failed to load recipe `{trimmed}`: {err}"));
                    cx.notify();
                    return;
                }
            }
        } else {
            ws.last_error = Some(format!("Recipe not found: `{trimmed}`"));
            cx.notify();
            return;
        }
    }

    if let Some(first_file) = req.files.first() {
        ws.handle_external_paths_drop(std::slice::from_ref(first_file), window, cx);
    }
}

fn load_recipe_file(
    path: &Path,
    registry: &ferkit_core::ToolRegistry,
) -> Result<SavedPipelineRecipe, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let recipe: SavedPipelineRecipe = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if recipe.steps.is_empty() || recipe.step_args.len() > recipe.steps.len() {
        return Err("Invalid pipeline steps".to_owned());
    }
    for (idx, id) in recipe.steps.iter().enumerate() {
        let tool = registry
            .get(id)
            .ok_or_else(|| format!("Unknown tool `{id}` in recipe"))?;
        let args = recipe
            .step_args
            .get(idx)
            .map(String::as_str)
            .unwrap_or_default();
        let pairs = Pipeline::parse_step_options(args).map_err(|e| e.to_string())?;
        ToolOptions::from_pairs(
            &tool.options_schema(),
            pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(recipe.known_steps(registry).sanitized(registry))
}

fn apply_tool_options(
    ws: &mut FerKitWorkspace,
    options: &[(String, String)],
    window: &mut Window,
    cx: &mut Context<FerKitWorkspace>,
) -> Result<(), String> {
    let active_id = ws.active_tool_id;
    let Some(tool) = ws.registry.get(active_id) else {
        return Err(format!("No active tool for options: `{active_id}`"));
    };
    let schema = tool.options_schema();
    let opts = ws
        .option_values
        .entry(active_id)
        .or_insert_with(|| default_options_for_tool(tool.as_ref()));

    for (key, raw_val) in options {
        let Some(spec) = schema.iter().find(|s| s.key == key.as_str()) else {
            return Err(format!("Unknown option `{key}` for tool `{active_id}`"));
        };
        let parsed = spec.parse_raw(raw_val).map_err(|e| e.to_string())?;
        opts.insert(spec.key, parsed);
    }

    ws.rebuild_option_inputs(window, cx);
    ws.sync_editor_highlighters(cx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WorkspaceConfig;

    #[test]
    fn parse_existing_modes_preserved() {
        let smoke = LaunchRequest::parse_args(["--smoke-test"]).expect("parse --smoke-test");
        assert!(smoke.smoke);
        assert!(!smoke.benchmark);
        assert!(smoke.capture_dir.is_none());
        assert!(!smoke.has_handoff());
        assert!(!smoke.auto_run);

        let bench = LaunchRequest::parse_args(["--frame-bench"]).expect("parse --frame-bench");
        assert!(bench.benchmark);
        assert!(!bench.smoke);
        assert!(!bench.has_handoff());

        let capture = LaunchRequest::parse_args(["--capture-shots", "/tmp/out"])
            .expect("parse --capture-shots");
        assert_eq!(capture.capture_dir, Some(PathBuf::from("/tmp/out")));
        assert!(!capture.has_handoff());
    }

    #[test]
    fn parse_tool_two_pane_and_options() {
        let req = LaunchRequest::parse_args([
            "--tool",
            "openapi-diff",
            "-f",
            "a.yaml",
            "--right-file",
            "b.yaml",
            "-o",
            "output=json",
        ])
        .expect("parse tool handoff");

        assert_eq!(req.tool.as_deref(), Some("openapi-diff"));
        assert_eq!(req.files, vec![PathBuf::from("a.yaml")]);
        assert_eq!(req.right_file, Some(PathBuf::from("b.yaml")));
        assert_eq!(req.options, vec![("output".to_owned(), "json".to_owned())]);
        assert!(req.has_handoff());
        assert!(req.auto_run);
    }

    #[test]
    fn parse_recipe_with_recipes_dir_and_file() {
        let req = LaunchRequest::parse_args([
            "--recipe",
            "env-security-audit",
            "--recipes-dir",
            ".",
            "-f",
            ".env",
        ])
        .expect("parse recipe handoff");

        assert_eq!(req.recipe.as_deref(), Some("env-security-audit"));
        assert_eq!(req.recipes_dir, Some(PathBuf::from(".")));
        assert_eq!(req.files, vec![PathBuf::from(".env")]);
        assert!(req.has_handoff());
        assert!(req.auto_run);

        let no_run = LaunchRequest::parse_args(["-r", "env-security-audit", "--no-run", ".env"])
            .expect("parse --no-run and positional file");
        assert_eq!(no_run.recipe.as_deref(), Some("env-security-audit"));
        assert_eq!(no_run.files, vec![PathBuf::from(".env")]);
        assert!(no_run.has_handoff());
        assert!(!no_run.auto_run);
    }

    #[test]
    fn reject_missing_values_malformed_opts_and_unknown_flags() {
        assert!(LaunchRequest::parse_args(["--capture-shots"]).is_err());
        assert!(LaunchRequest::parse_args(["--tool"]).is_err());
        assert!(LaunchRequest::parse_args(["-f"]).is_err());
        assert!(LaunchRequest::parse_args(["--right-file"]).is_err());
        assert!(LaunchRequest::parse_args(["-o"]).is_err());
        assert!(LaunchRequest::parse_args(["-o", "missing_equals"]).is_err());
        assert!(LaunchRequest::parse_args(["-o", "=val"]).is_err());
        assert!(LaunchRequest::parse_args(["--bogus-flag"]).is_err());
    }

    #[gpui_kit::test]
    fn headless_apply_launch_request_switches_to_openapi_diff_and_applies_options(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        let req = LaunchRequest::parse_args(["--tool", "openapi-diff", "-o", "output=json"])
            .expect("valid launch request");

        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                apply_launch_request(ws, &req, window, cx);
                assert_eq!(ws.active_tool_id, "openapi-diff");
                assert!(ws.last_error.is_none(), "{:?}", ws.last_error);
                let out_opt = ws
                    .option_values
                    .get("openapi-diff")
                    .map(|o| o.get_str("output", "").to_owned());
                assert_eq!(out_opt.as_deref(), Some("json"));
            });
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(ws.last_error.is_none(), "{:?}", ws.last_error);
            assert!(ws.output_editor.read(cx).text().len() > 0);
        });
    }
}
