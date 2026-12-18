//! SemVer 2.0.0 Parser, Bumper, Sorter & npm/Cargo Range Matcher (`semver-tool`).

use std::cmp::Ordering;

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Parses SemVer 2.0.0 versions, computes major/minor/patch/prerelease bumps, sorts version
/// lists by SemVer precedence, and tests versions against npm/Cargo ranges (`^`, `~`, `>=`, `||`).
pub struct SemverTool;

impl Tool for SemverTool {
    fn id(&self) -> &'static str {
        "semver-tool"
    }

    fn name(&self) -> &'static str {
        "SemVer Comparator & Range Checker"
    }

    fn summary(&self) -> &'static str {
        "Parse SemVer 2.0.0 versions, compute bumps, sort version lists, and test npm/Cargo ranges (^, ~, >=)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["semver", "version-sort"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "semver", "version", "cargo", "npm", "range", "caret", "tilde", "bump", "sort",
            "compare",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Inspect/bump a version, sort a multi-line version list, or match versions against a range",
                vec!["inspect-and-bump", "sort-asc", "sort-desc", "match-range"],
                "inspect-and-bump",
            ),
            OptionSpec::text_opt(
                "range",
                "Version Range",
                "SemVer range expression for `match-range` (e.g. `^1.2.3`, `~1.4.0`, `>=1.0.0 <2.0.0 || ^3.0.0`)",
                "^1.2.0",
            ),
        ]
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "inspect-and-bump");
        let lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();

        match mode {
            "inspect-and-bump" => {
                let v = SemVer::parse(lines[0])?;
                let payload = json!({
                    "valid": true,
                    "normalized": v.to_string(),
                    "major": v.major,
                    "minor": v.minor,
                    "patch": v.patch,
                    "prerelease": v.pre,
                    "build": v.build,
                    "is_prerelease": !v.pre.is_empty(),
                    "bumps": {
                        "next_patch": format!("{}.{}.{}", v.major, v.minor, v.patch + 1),
                        "next_minor": format!("{}.{}.0", v.major, v.minor + 1),
                        "next_major": format!("{}.0.0", v.major + 1),
                        "next_prerelease": format!("{}.{}.{}-rc.1", v.major, v.minor, v.patch + 1),
                    }
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "sort-asc" | "sort-desc" => {
                let mut versions: Vec<SemVer> = Vec::with_capacity(lines.len());
                for l in &lines {
                    cancel.check()?;
                    versions.push(SemVer::parse(l)?);
                }
                versions.sort();
                if mode == "sort-desc" {
                    versions.reverse();
                }
                let out_list: Vec<String> = versions.iter().map(SemVer::to_string).collect();
                let structured = json!({
                    "order": mode,
                    "count": out_list.len(),
                    "versions": out_list,
                });
                Ok(ToolOutput::with_structured(out_list.join("\n"), structured))
            }
            "match-range" => {
                let range_str = options.get_str("range", "^1.2.0").trim();
                let range = parse_range(range_str)?;
                let mut results = Vec::new();
                let mut out_lines = vec![format!("Testing against SemVer range `{range_str}`:")];
                let mut matched_versions = Vec::new();

                for l in &lines {
                    cancel.check()?;
                    let v = SemVer::parse(l)?;
                    let ok = range.matches(&v);
                    if ok {
                        matched_versions.push(v.clone());
                    }
                    out_lines.push(format!("  [{}] {}", if ok { "PASS" } else { "FAIL" }, v));
                    results.push(json!({"version": v.to_string(), "matches": ok}));
                }
                matched_versions.sort();
                let highest = matched_versions.last().map(SemVer::to_string);
                if let Some(ref h) = highest {
                    out_lines.push(format!("\nHighest matching version: {h}"));
                }
                let structured = json!({
                    "range": range_str,
                    "highest_match": highest,
                    "results": results,
                });
                Ok(ToolOutput::with_structured(
                    out_lines.join("\n"),
                    structured,
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

#[derive(Debug, Clone, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<String>,
    build: Option<String>,
}

impl SemVer {
    fn parse(raw: &str) -> ToolResult<Self> {
        let s = raw
            .trim()
            .strip_prefix('v')
            .or_else(|| raw.trim().strip_prefix('V'))
            .unwrap_or(raw.trim());
        let (main_and_pre, build) = match s.split_once('+') {
            Some((a, b)) => (a, Some(b.to_owned())),
            None => (s, None),
        };
        let (core, pre_str) = match main_and_pre.split_once('-') {
            Some((a, b)) => (a, Some(b)),
            None => (main_and_pre, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError::InvalidInput(format!(
                "invalid SemVer `{raw}` (expected MAJOR.MINOR.PATCH)"
            )));
        }
        let major = parts[0]
            .parse::<u64>()
            .map_err(|_| ToolError::InvalidInput(format!("invalid major version in `{raw}`")))?;
        let minor = parts[1]
            .parse::<u64>()
            .map_err(|_| ToolError::InvalidInput(format!("invalid minor version in `{raw}`")))?;
        let patch = parts[2]
            .parse::<u64>()
            .map_err(|_| ToolError::InvalidInput(format!("invalid patch version in `{raw}`")))?;
        let pre = pre_str
            .map(|p| p.split('.').map(str::to_owned).collect())
            .unwrap_or_default();
        Ok(Self {
            major,
            minor,
            patch,
            pre,
            build,
        })
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        if let Some(ref b) = self.build {
            write!(f, "+{b}")?;
        }
        Ok(())
    }
}

impl PartialEq for SemVer {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // release > prerelease
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(na), Ok(nb)) => na.cmp(&nb),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

#[derive(Clone)]
enum Comparator {
    Ge(SemVer),
    Gt(SemVer),
    Le(SemVer),
    Lt(SemVer),
    Eq(SemVer),
}

impl Comparator {
    fn matches(&self, v: &SemVer) -> bool {
        match self {
            Self::Ge(t) => v >= t,
            Self::Gt(t) => v > t,
            Self::Le(t) => v <= t,
            Self::Lt(t) => v < t,
            Self::Eq(t) => v == t,
        }
    }
}

struct SemVerRange {
    or_groups: Vec<Vec<Comparator>>,
}

impl SemVerRange {
    fn matches(&self, v: &SemVer) -> bool {
        self.or_groups
            .iter()
            .any(|group| group.iter().all(|c| c.matches(v)))
    }
}

fn parse_partial_tuple(raw: &str) -> ToolResult<(u64, Option<u64>, Option<u64>)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let parts: Vec<&str> = s.split('.').collect();
    let maj = parts[0]
        .parse::<u64>()
        .map_err(|_| ToolError::InvalidOption {
            key: "range".to_owned(),
            reason: format!("invalid version `{raw}` in range"),
        })?;
    let min = parts
        .get(1)
        .filter(|p| !matches!(**p, "*" | "x" | "X"))
        .map(|p| {
            p.parse::<u64>().map_err(|_| ToolError::InvalidOption {
                key: "range".to_owned(),
                reason: format!("invalid minor in `{raw}`"),
            })
        })
        .transpose()?;
    let pat = parts
        .get(2)
        .filter(|p| !matches!(**p, "*" | "x" | "X"))
        .map(|p| {
            p.split(['-', '+'])
                .next()
                .unwrap_or("")
                .parse::<u64>()
                .map_err(|_| ToolError::InvalidOption {
                    key: "range".to_owned(),
                    reason: format!("invalid patch in `{raw}`"),
                })
        })
        .transpose()?;
    Ok((maj, min, pat))
}

fn ver(major: u64, minor: u64, patch: u64) -> SemVer {
    SemVer {
        major,
        minor,
        patch,
        pre: Vec::new(),
        build: None,
    }
}

fn parse_range(expr: &str) -> ToolResult<SemVerRange> {
    let mut or_groups = Vec::new();
    for branch in expr.split("||") {
        let mut group = Vec::new();
        for tok in branch.split([',', ' ']).filter(|t| !t.trim().is_empty()) {
            let t = tok.trim();
            if t == "*" || t.eq_ignore_ascii_case("x") {
                continue;
            }
            if let Some(rest) = t.strip_prefix(">=") {
                let (a, b, c) = parse_partial_tuple(rest)?;
                group.push(Comparator::Ge(ver(a, b.unwrap_or(0), c.unwrap_or(0))));
            } else if let Some(rest) = t.strip_prefix("<=") {
                let (a, b, c) = parse_partial_tuple(rest)?;
                group.push(Comparator::Le(ver(a, b.unwrap_or(0), c.unwrap_or(0))));
            } else if let Some(rest) = t.strip_prefix('>') {
                let (a, b, c) = parse_partial_tuple(rest)?;
                group.push(Comparator::Gt(ver(a, b.unwrap_or(0), c.unwrap_or(0))));
            } else if let Some(rest) = t.strip_prefix('<') {
                let (a, b, c) = parse_partial_tuple(rest)?;
                group.push(Comparator::Lt(ver(a, b.unwrap_or(0), c.unwrap_or(0))));
            } else if let Some(rest) = t.strip_prefix('^') {
                let low = SemVer::parse(rest).or_else(|_| {
                    let (a, b, c) = parse_partial_tuple(rest)?;
                    Ok(ver(a, b.unwrap_or(0), c.unwrap_or(0)))
                })?;
                let high = if low.major > 0 {
                    ver(low.major + 1, 0, 0)
                } else if low.minor > 0 {
                    ver(0, low.minor + 1, 0)
                } else {
                    ver(0, 0, low.patch + 1)
                };
                group.push(Comparator::Ge(low));
                group.push(Comparator::Lt(high));
            } else if let Some(rest) = t.strip_prefix('~') {
                let (a, b, c) = parse_partial_tuple(rest)?;
                let low = ver(a, b.unwrap_or(0), c.unwrap_or(0));
                let high = match b {
                    Some(m) => ver(a, m + 1, 0),
                    None => ver(a + 1, 0, 0),
                };
                group.push(Comparator::Ge(low));
                group.push(Comparator::Lt(high));
            } else if let Some(rest) = t.strip_prefix('=') {
                group.push(Comparator::Eq(SemVer::parse(rest)?));
            } else if t.contains('*') || t.contains('x') || t.contains('X') {
                let (a, b, _) = parse_partial_tuple(t)?;
                match b {
                    Some(m) => {
                        group.push(Comparator::Ge(ver(a, m, 0)));
                        group.push(Comparator::Lt(ver(a, m + 1, 0)));
                    }
                    None => {
                        group.push(Comparator::Ge(ver(a, 0, 0)));
                        group.push(Comparator::Lt(ver(a + 1, 0, 0)));
                    }
                }
            } else {
                group.push(Comparator::Eq(SemVer::parse(t)?));
            }
        }
        or_groups.push(group);
    }
    if or_groups.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "range".to_owned(),
            reason: "empty SemVer range".to_owned(),
        });
    }
    Ok(SemVerRange { or_groups })
}
