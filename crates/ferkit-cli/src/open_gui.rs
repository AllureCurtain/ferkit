//! CLI-to-GUI visual handoff command (`ferkit open`) launching `ferkit-gui` detached.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use ferkit_core::{SmartDetector, ToolError, ToolRegistry};
use serde_json::json;

#[cfg(windows)]
const GUI_BIN_NAME: &str = "ferkit-gui.exe";
#[cfg(not(windows))]
const GUI_BIN_NAME: &str = "ferkit-gui";

/// Locates the `ferkit-gui` executable by checking:
/// 1. Sibling binary next to `std::env::current_exe()`
/// 2. `/Applications/FerKit.app/Contents/MacOS/ferkit-gui` on macOS
/// 3. Entries in `PATH`
pub fn resolve_gui_binary() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(GUI_BIN_NAME);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let app_bundle = PathBuf::from("/Applications/FerKit.app/Contents/MacOS/ferkit-gui");
        if app_bundle.is_file() {
            return Some(app_bundle);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(GUI_BIN_NAME);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Handoff parameters shared by [`build_gui_args`] and [`run_open`].
pub struct OpenGuiRequest<'a> {
    pub tool: Option<&'a str>,
    pub recipe: Option<&'a str>,
    pub recipes_dir: Option<&'a Path>,
    pub files: &'a [PathBuf],
    pub right_file: Option<&'a Path>,
    pub options: &'a [String],
    pub no_run: bool,
}

/// Validates requested tool/options (or auto-detects a tool from the first file via
/// [`SmartDetector::detect_file`]) and builds the CLI argument vector for `ferkit-gui`.
pub fn build_gui_args(registry: &ToolRegistry, req: &OpenGuiRequest<'_>) -> Result<Vec<String>> {
    let &OpenGuiRequest {
        tool,
        recipe,
        recipes_dir,
        files,
        right_file,
        options,
        no_run,
    } = req;
    if tool.is_some() && recipe.is_some() {
        anyhow::bail!("cannot combine `--tool` and `--recipe`; specify only one");
    }

    let mut args: Vec<String> = Vec::new();

    if let Some(raw_tool) = tool {
        let resolved = registry
            .get(raw_tool)
            .ok_or_else(|| ToolError::UnknownTool(raw_tool.to_owned()))?;
        args.push("--tool".to_owned());
        args.push(resolved.id().to_owned());
    } else if let Some(recipe_name) = recipe {
        let trimmed = recipe_name.trim();
        if trimmed.is_empty() {
            anyhow::bail!("`--recipe` value must not be empty");
        }
        args.push("--recipe".to_owned());
        args.push(trimmed.to_owned());
    } else if let Some(first_file) = files.first().map(PathBuf::as_path).or(right_file) {
        if first_file.is_file() {
            if let Ok(matches) = SmartDetector::detect_file(registry, first_file) {
                if let Some(top) = matches.first() {
                    args.push("--tool".to_owned());
                    args.push(top.tool_id.to_owned());
                }
            }
        }
    }

    if let Some(dir) = recipes_dir {
        args.push("--recipes-dir".to_owned());
        args.push(dir.display().to_string());
    }

    for f in files {
        args.push("-f".to_owned());
        args.push(f.display().to_string());
    }

    if let Some(right) = right_file {
        args.push("--right-file".to_owned());
        args.push(right.display().to_string());
    }

    for opt in options {
        let Some((k, _)) = opt.split_once('=') else {
            return Err(ToolError::InvalidInput(format!(
                "option `{opt}` must use `key=value` syntax"
            ))
            .into());
        };
        if k.trim().is_empty() {
            return Err(ToolError::InvalidInput(format!(
                "option `{opt}` has an empty key; expected `key=value`"
            ))
            .into());
        }
        args.push("-o".to_owned());
        args.push(opt.clone());
    }

    if no_run {
        args.push("--no-run".to_owned());
    }

    Ok(args)
}

/// Launches `ferkit-gui` detached with validated handoff arguments (or prints the planned
/// invocation without spawning when `dry_run` is `true`).
pub fn run_open(
    registry: &ToolRegistry,
    req: &OpenGuiRequest<'_>,
    dry_run: bool,
    output_json: bool,
) -> Result<()> {
    let args = build_gui_args(registry, req)?;
    let gui_bin = resolve_gui_binary();

    if dry_run {
        let bin_display = gui_bin
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| GUI_BIN_NAME.to_owned());
        if output_json {
            let payload = json!({
                "ok": true,
                "dry_run": true,
                "binary": bin_display,
                "binary_found": gui_bin.is_some(),
                "args": args,
            });
            writeln!(
                io::stdout().lock(),
                "{}",
                serde_json::to_string_pretty(&payload)?
            )?;
        } else {
            writeln!(
                io::stdout().lock(),
                "[dry-run] Would launch: {} {}",
                bin_display,
                args.join(" ")
            )?;
        }
        return Ok(());
    }

    let bin_path = gui_bin.ok_or_else(|| {
        anyhow::anyhow!(
            "could not locate `{GUI_BIN_NAME}` next to `ferkit`, in `/Applications/FerKit.app`, or on `PATH`"
        )
    })?;

    let child = Command::new(&bin_path)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to launch `{}`", bin_path.display()))?;

    let pid = child.id();
    if output_json {
        let payload = json!({
            "ok": true,
            "dry_run": false,
            "binary": bin_path,
            "args": args,
            "pid": pid,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else {
        writeln!(
            io::stdout().lock(),
            "Launched `{}` (pid {pid}).",
            bin_path.display()
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn build_gui_args_resolves_alias_and_formats_flags() {
        let registry = ToolRegistry::with_builtin_tools();
        let args = build_gui_args(
            &registry,
            &OpenGuiRequest {
                tool: Some("jwt"),
                recipe: None,
                recipes_dir: Some(Path::new("/repo")),
                files: &[PathBuf::from("a.txt")],
                right_file: Some(Path::new("b.txt")),
                options: &["indent=2".to_owned()],
                no_run: true,
            },
        )
        .unwrap();

        assert_eq!(args[0], "--tool");
        assert!(args.contains(&"--recipes-dir".to_owned()));
        assert!(args.contains(&"-f".to_owned()));
        assert!(args.contains(&"a.txt".to_owned()));
        assert!(args.contains(&"--right-file".to_owned()));
        assert!(args.contains(&"b.txt".to_owned()));
        assert!(args.contains(&"-o".to_owned()));
        assert!(args.contains(&"indent=2".to_owned()));
        assert!(args.contains(&"--no-run".to_owned()));
    }

    #[test]
    fn build_gui_args_auto_detects_tool_from_file_when_omitted() {
        let tmp = TempDir::new().unwrap();
        let json_file = tmp.path().join("sample.json");
        fs::write(&json_file, r#"{"hello": "world", "items": [1, 2, 3]}"#).unwrap();

        let registry = ToolRegistry::with_builtin_tools();
        let args = build_gui_args(
            &registry,
            &OpenGuiRequest {
                tool: None,
                recipe: None,
                recipes_dir: None,
                files: &[json_file],
                right_file: None,
                options: &[],
                no_run: false,
            },
        )
        .unwrap();

        assert_eq!(args.first().map(String::as_str), Some("--tool"));
        assert!(args.len() >= 4);
    }

    #[test]
    fn build_gui_args_rejects_unknown_tool_and_bad_options() {
        let registry = ToolRegistry::with_builtin_tools();
        assert!(build_gui_args(
            &registry,
            &OpenGuiRequest {
                tool: Some("definitely-not-a-tool"),
                recipe: None,
                recipes_dir: None,
                files: &[],
                right_file: None,
                options: &[],
                no_run: false,
            },
        )
        .is_err());

        assert!(build_gui_args(
            &registry,
            &OpenGuiRequest {
                tool: Some("json-format"),
                recipe: Some("env-security-audit"),
                recipes_dir: None,
                files: &[],
                right_file: None,
                options: &[],
                no_run: false,
            },
        )
        .is_err());

        assert!(build_gui_args(
            &registry,
            &OpenGuiRequest {
                tool: Some("json-format"),
                recipe: None,
                recipes_dir: None,
                files: &[],
                right_file: None,
                options: &["missing_equals".to_owned()],
                no_run: false,
            },
        )
        .is_err());
    }

    #[test]
    fn run_open_dry_run_succeeds_without_spawning() {
        let registry = ToolRegistry::with_builtin_tools();
        run_open(
            &registry,
            &OpenGuiRequest {
                tool: Some("json-format"),
                recipe: None,
                recipes_dir: None,
                files: &[],
                right_file: None,
                options: &[],
                no_run: false,
            },
            true,
            true,
        )
        .unwrap();
    }
}
