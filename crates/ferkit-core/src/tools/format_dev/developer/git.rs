use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::developer_tool::invalid;
use crate::tools::util::slug;
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};

pub(super) fn branch(raw: &str, o: &ToolOptions, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let subject = slug(&title, "-", c)?;
    let kind = slug(o.get_str("prefix", "feat"), "-", c)?;
    let issue = slug(o.get_str("issue", ""), "-", c)?;
    let scope = slug(o.get_str("scope", ""), "-", c)?;
    if kind.is_empty() || subject.is_empty() {
        return Err(invalid("Provide a type and a nonempty branch subject"));
    }
    let mut name = if issue.is_empty() {
        format!("{kind}/{subject}")
    } else {
        format!("{kind}/{issue}-{subject}")
    };
    if let Some((_, tail)) = name.split_once('/') {
        if tail.len() > 240 {
            let mut end = name.len() - tail.len() + 240;
            while !name.is_char_boundary(end) {
                end -= 1;
            }
            name.truncate(end);
        }
    }
    if kind.len() > 240 {
        return Err(invalid("Branch prefix exceeds 240 bytes"));
    }
    let scope = if scope.is_empty() {
        String::new()
    } else {
        format!("({scope})")
    };
    let mut commit = format!("{kind}{scope}: {title}");
    if !issue.is_empty() {
        commit.push_str(&format!(" (#{issue})"));
    }
    let text = if o.get_str("output", "branch") == "commit" {
        &commit
    } else {
        &name
    };
    Ok(ToolOutput::with_structured(
        text,
        json!({"branch":name,"commit":commit}),
    ))
}

pub(super) fn log(raw: &str, o: &ToolOptions, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let pattern = regex::Regex::new(
        r"^(?:([0-9a-fA-F]{7,64})\s+)?(?:([\w-]+)(?:\(([^)]+)\))?(!)?:\s+)?(.+)$",
    )
    .map_err(invalid)?;
    let mut commits: Vec<Value> = Vec::new();
    let mut full = false;
    let mut hash = "";
    for line in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
        c.check()?;
        if let Some(id) = line.strip_prefix("commit ").filter(|id| {
            id.split_whitespace()
                .next()
                .is_some_and(|s| s.len() >= 7 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        }) {
            full = true;
            hash = id.split_whitespace().next().unwrap_or_default();
            continue;
        }
        if line.starts_with("BREAKING CHANGE:") || line.starts_with("BREAKING-CHANGE:") {
            if let Some(last) = commits.last_mut() {
                last["breaking"] = json!(true);
                last["reason"] = json!(line);
            }
            continue;
        }
        if full
            && (hash.is_empty()
                || line.starts_with("Author:")
                || line.starts_with("Date:")
                || line.starts_with("Merge:"))
        {
            continue;
        }
        let caps = pattern
            .captures(line)
            .ok_or_else(|| invalid("Invalid commit"))?;
        let kind = caps.get(2).map_or("other", |m| m.as_str());
        let scope = caps.get(3).map_or("", |m| m.as_str());
        let id = caps.get(1).map_or(hash, |m| m.as_str());
        commits.push(json!({"type":kind,"scope":scope,"breaking":caps.get(4).is_some(),"subject":&caps[5],"hash":id}));
        hash = "";
    }
    let mut groups = BTreeMap::<&str, Vec<String>>::new();
    for item in &commits {
        let scope = item["scope"].as_str().unwrap_or_default();
        let group = match o.get_str("group_by", "type") {
            "scope" => {
                if scope.is_empty() {
                    "other"
                } else {
                    scope
                }
            }
            "none" => "",
            _ => item["type"].as_str().unwrap_or_default(),
        };
        let mut bullet = String::from("- ");
        if item["breaking"] == true {
            bullet.push_str("**BREAKING** ");
        }
        if !scope.is_empty() && group != scope {
            bullet.push_str(&format!("**{scope}** "));
        }
        bullet.push_str(item["subject"].as_str().unwrap_or_default());
        if let Some(reason) = item["reason"].as_str() {
            bullet.push_str(&format!("\n  {reason}"));
        }
        groups.entry(group).or_default().push(bullet);
    }
    let version = o.get_str("version", "");
    let mut md = String::new();
    if !version.is_empty() {
        md.push_str(&format!("# {version}\n\n"));
    }
    for (key, items) in groups {
        if !key.is_empty() {
            md.push_str(&format!("## {key}\n\n"));
        }
        md.push_str(&items.join("\n"));
        md.push_str("\n\n");
    }
    Ok(ToolOutput::with_structured(
        md.trim_end(),
        json!({"version":version,"count":commits.len(),"commits":commits}),
    ))
}
