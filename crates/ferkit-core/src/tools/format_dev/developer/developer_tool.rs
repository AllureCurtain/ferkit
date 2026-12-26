use serde_json::{json, Value};

use super::{git, measurements, packages};
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolRegistry, ToolResult, ToolSample,
};

enum Developer {
    Key,
    Benchmark,
    Log,
    Branch,
    Packages,
    Human,
}

pub(super) fn register(registry: &mut ToolRegistry) {
    for tool in [
        Developer::Key,
        Developer::Benchmark,
        Developer::Log,
        Developer::Branch,
        Developer::Packages,
        Developer::Human,
    ] {
        registry.register(tool);
    }
}

impl Tool for Developer {
    fn id(&self) -> &'static str {
        match self {
            Self::Key => "keycode-info",
            Self::Benchmark => "benchmark",
            Self::Log => "git-log-format",
            Self::Branch => "git-branch-name",
            Self::Packages => "package-diff",
            Self::Human => "human-readable",
        }
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Key => "Keyboard Event",
            Self::Benchmark => "Benchmark Statistics",
            Self::Log => "Git Log Formatter",
            Self::Branch => "Git Branch Name",
            Self::Packages => "Dependency Diff",
            Self::Human => "Human-readable Units",
        }
    }
    fn summary(&self) -> &'static str {
        match self {
            Self::Key => "Inspect key presses, releases, modifiers and repeat events",
            Self::Benchmark => "Compare sample timings, percentiles and changes against a baseline",
            Self::Log => "Group Conventional Commits into Markdown release notes",
            Self::Branch => "Create a branch name and commit title from an issue description",
            Self::Packages => "Compare Cargo and npm manifests or lockfiles",
            Self::Human => "Format or parse SI and IEC numbers, bytes, durations and measurements",
        }
    }
    fn keywords(&self) -> &'static [&'static str] {
        match self {
            Self::Key => &["keyboard", "keycode", "shortcut"],
            Self::Benchmark => &["latency", "p95", "p99", "mean"],
            Self::Log | Self::Branch => &["git", "commit", "changelog"],
            Self::Packages => &["dependencies", "cargo", "npm", "lockfile"],
            Self::Human => &["size", "bytes", "duration", "si", "iec"],
        }
    }
    fn is_two_pane(&self) -> bool {
        matches!(self, Self::Packages)
    }
    fn supports_key_capture(&self) -> bool {
        matches!(self, Self::Key)
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        use OptionSpec as O;
        match self {
            Self::Key | Self::Packages => vec![],
            Self::Benchmark => vec![
                O::text_opt("baseline", "Baseline", "Reference sample group", ""),
                O::select_opt(
                    "unit",
                    "Unit",
                    "Default input and report unit",
                    vec!["ns", "us", "µs", "ms", "s"],
                    "ms",
                ),
            ],
            Self::Log => vec![
                O::text_opt("version", "Version", "Release heading", ""),
                O::select_opt(
                    "group_by",
                    "Group By",
                    "Group commits by type or scope",
                    vec!["type", "scope", "none"],
                    "type",
                ),
            ],
            Self::Branch => vec![
                O::text_opt("prefix", "Prefix", "Branch and commit type", "feat"),
                O::text_opt("issue", "Issue", "Optional issue number or identifier", ""),
                O::text_opt("scope", "Scope", "Conventional Commit scope", ""),
                O::select_opt(
                    "output",
                    "Output",
                    "Branch name or commit title",
                    vec!["branch", "commit"],
                    "branch",
                ),
            ],
            Self::Human => vec![
                O::select_opt(
                    "kind",
                    "Quantity",
                    "Quantity type",
                    vec!["bytes", "duration", "number", "length", "mass"],
                    "bytes",
                ),
                O::select_opt(
                    "system",
                    "Unit System",
                    "Decimal or binary byte units",
                    vec!["si", "iec"],
                    "iec",
                ),
                O::select_opt(
                    "mode",
                    "Mode",
                    "Format values or parse into base units",
                    vec!["format", "parse"],
                    "format",
                ),
                O::int_opt(
                    "precision",
                    "Precision",
                    "Fractional digits",
                    2,
                    Some(0),
                    Some(12),
                ),
            ],
        }
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(match self {
            Self::Key => ToolSample::single(r#"{"kind":"down","key":"k","modifiers":["ctrl"]}"#),
            Self::Benchmark => {
                ToolSample::single(r#"{"before":["1000µs","2ms",3],"after":[0.8,1,1.2]}"#)
            }
            Self::Log => ToolSample::single(
                "abcd123 feat(ui): add tabs\n1122abc fix: restore focus\nfeat(api)!: rename method",
            ),
            Self::Branch => ToolSample::single("Add offline preview"),
            Self::Packages => ToolSample::pair(
                "[dependencies]\nserde = \"1.0.0\"",
                "[dependencies]\nserde = \"1.0.1\"",
            ),
            Self::Human => ToolSample::single("1572864"),
        })
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        match self {
            Self::Key | Self::Benchmark => (Some("json"), Some("json")),
            Self::Packages => (None, Some("json")),
            Self::Log => (None, Some("markdown")),
            _ => (None, None),
        }
    }
    fn execute(
        &self,
        input: &ToolInput,
        o: &ToolOptions,
        c: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        c.check()?;
        if self.is_two_pane() {
            return packages::diff(input, c);
        }
        let raw = input.try_borrow_text()?;
        match self {
            Self::Key => keyboard(&raw),
            Self::Benchmark => measurements::benchmark(&raw, o, c),
            Self::Log => git::log(&raw, o, c),
            Self::Branch => git::branch(&raw, o, c),
            Self::Human => measurements::human(&raw, o),
            Self::Packages => unreachable!(),
        }
    }
}

pub(super) fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}

pub(super) fn report(data: Value) -> ToolResult<ToolOutput> {
    Ok(ToolOutput::with_structured(
        serde_json::to_string_pretty(&data).map_err(invalid)?,
        data,
    ))
}

fn keyboard(raw: &str) -> ToolResult<ToolOutput> {
    #[derive(serde::Deserialize)]
    struct Event {
        kind: String,
        key: String,
        #[serde(default)]
        modifiers: Vec<String>,
        #[serde(default)]
        repeat: bool,
    }
    let event: Event = serde_json::from_str(raw).map_err(invalid)?;
    if !matches!(event.kind.as_str(), "down" | "up") || event.key.is_empty() {
        return Err(invalid("Expected kind down or up and a key"));
    }
    let mut mods = std::collections::BTreeSet::new();
    for m in event.modifiers {
        mods.insert(match m.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => (0, "Ctrl"),
            "alt" | "option" => (1, "Alt"),
            "shift" => (2, "Shift"),
            "cmd" | "meta" | "win" | "super" => (3, "Meta"),
            "fn" => (4, "Fn"),
            _ => return Err(invalid(format!("Unknown modifier {m}"))),
        });
    }
    let modifiers: Vec<_> = mods.iter().map(|(_, s)| *s).collect();
    let key = match event.key.to_ascii_lowercase().as_str() {
        " " | "space" => "Space".into(),
        "esc" | "escape" => "Escape".into(),
        "return" | "enter" => "Enter".into(),
        _ => event.key.to_uppercase(),
    };
    let shortcut = modifiers
        .iter()
        .copied()
        .chain([key.as_str()])
        .collect::<Vec<_>>()
        .join("+");
    report(json!({
        "key": key,
        "kind": event.kind,
        "modifiers": modifiers,
        "repeat": event.repeat,
        "shortcut": shortcut,
    }))
}
