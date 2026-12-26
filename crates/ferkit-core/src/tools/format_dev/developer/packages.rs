use std::collections::{BTreeMap, BTreeSet};

use semver::Version;
use serde_json::{json, Value};

use super::developer_tool::{invalid, report};
use crate::{CancellationToken, ToolInput, ToolOutput, ToolResult};

type Packages = BTreeMap<String, Value>;
fn fields(entry: &Value) -> Value {
    if let Some(s) = entry.as_str() {
        return json!({"version":s});
    }
    let mut fields = json!({});
    for key in [
        "version",
        "source",
        "resolved",
        "registry",
        "path",
        "git",
        "tag",
        "branch",
        "rev",
        "workspace",
        "features",
        "default-features",
        "optional",
        "package",
        "integrity",
        "checksum",
    ] {
        if let Some(v) = entry.get(key) {
            fields[key] = v.clone();
        }
    }
    fields
}
fn manifest(v: &Value, scope: &str, out: &mut Packages) {
    for section in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
        "dev-dependencies",
        "build-dependencies",
    ] {
        if let Some(packages) = v[section].as_object() {
            for (name, entry) in packages {
                out.insert(format!("{scope}{section}/{name}"), fields(entry));
            }
        }
    }
}
fn parse_doc(raw: &str) -> ToolResult<Value> {
    let raw = raw.trim_start_matches('\u{feff}').trim();
    if raw.starts_with('{') {
        serde_json::from_str(raw).map_err(invalid)
    } else {
        let value: toml::Table = toml::from_str(raw).map_err(invalid)?;
        serde_json::to_value(value).map_err(invalid)
    }
}
fn parse(doc: &Value, c: &CancellationToken) -> ToolResult<Packages> {
    let mut out = Packages::new();
    if let Some(packages) = doc["packages"].as_object() {
        for (path, entry) in packages {
            c.check()?;
            if !path.is_empty() {
                out.insert(path.clone(), fields(entry));
            }
        }
    } else {
        manifest(doc, "", &mut out);
        manifest(&doc["workspace"], "workspace/", &mut out);
        if let Some(targets) = doc["target"].as_object() {
            for (target, entry) in targets {
                manifest(entry, &format!("target/{target}/"), &mut out);
            }
        }
    }
    Ok(out)
}
fn parse_cargo_lock(
    doc: &Value,
    c: &CancellationToken,
) -> ToolResult<BTreeMap<String, Vec<Value>>> {
    let mut by_name = BTreeMap::<String, Vec<Value>>::new();
    if let Some(packages) = doc["package"].as_array() {
        for entry in packages {
            c.check()?;
            let name = entry["name"]
                .as_str()
                .ok_or_else(|| invalid("Missing package name"))?;
            by_name
                .entry(name.to_owned())
                .or_default()
                .push(fields(entry));
        }
    }
    for versions in by_name.values_mut() {
        versions.sort_by(|a, b| {
            a["version"]
                .as_str()
                .cmp(&b["version"].as_str())
                .then_with(|| a["source"].as_str().cmp(&b["source"].as_str()))
                .then_with(|| a["checksum"].as_str().cmp(&b["checksum"].as_str()))
        });
    }
    Ok(by_name)
}
fn versioned_path(name: &str, entry: &Value, seen: &mut BTreeMap<String, usize>) -> String {
    let base = match entry["version"].as_str() {
        Some(ver) if !ver.is_empty() => format!("{name}@{ver}"),
        _ => name.to_owned(),
    };
    let count = seen.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        base
    } else {
        format!("{base}#{count}")
    }
}
fn diff_cargo_lock(
    left_doc: &Value,
    right_doc: &Value,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let left = parse_cargo_lock(left_doc, c)?;
    let right = parse_cargo_lock(right_doc, c)?;
    let mut changes = Vec::new();
    for name in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        c.check()?;
        let l_list = left.get(name).map(Vec::as_slice).unwrap_or(&[]);
        let r_list = right.get(name).map(Vec::as_slice).unwrap_or(&[]);
        if l_list.len() <= 1 && r_list.len() <= 1 {
            let (old, new) = (l_list.first(), r_list.first());
            let change = match (old, new) {
                (Some(a), Some(b)) if a != b => classify(a, b),
                (Some(_), None) => "removed",
                (None, Some(_)) => "added",
                _ => continue,
            };
            changes.push(json!({"path": name, "change": change, "before": old, "after": new}));
            continue;
        }
        let mut rem_right: Vec<Option<&Value>> = r_list.iter().map(Some).collect();
        let mut rem_left = Vec::new();
        for a in l_list {
            if let Some(slot) = rem_right
                .iter_mut()
                .find(|slot| slot.is_some_and(|b| a == b))
            {
                *slot = None;
            } else {
                rem_left.push(a);
            }
        }
        let rem_right: Vec<&Value> = rem_right.into_iter().flatten().collect();
        if rem_left.len() == 1 && rem_right.len() == 1 {
            let (a, b) = (rem_left[0], rem_right[0]);
            if a != b {
                changes
                    .push(json!({"path": name, "change": classify(a, b), "before": a, "after": b}));
            }
            continue;
        }
        let mut left_seen = BTreeMap::new();
        for a in rem_left {
            let path = versioned_path(name, a, &mut left_seen);
            changes.push(
                json!({"path": path, "change": "removed", "before": a, "after": Value::Null}),
            );
        }
        let mut right_seen = BTreeMap::new();
        for b in rem_right {
            let path = versioned_path(name, b, &mut right_seen);
            changes
                .push(json!({"path": path, "change": "added", "before": Value::Null, "after": b}));
        }
    }
    report(json!({"change_count": changes.len(), "changes": changes}))
}
fn classify(old: &Value, new: &Value) -> &'static str {
    if ["source", "git", "path", "registry", "branch", "tag", "rev"]
        .iter()
        .any(|&k| old[k] != new[k])
    {
        return "source";
    }
    if old["version"] != new["version"] {
        let version = |v: &Value| v["version"].as_str().and_then(|s| Version::parse(s).ok());
        return match (version(old), version(new)) {
            (Some(a), Some(b)) if a < b => "upgrade",
            (Some(a), Some(b)) if a > b => "downgrade",
            _ => "constraint",
        };
    }
    if old["resolved"] != new["resolved"] {
        "source"
    } else {
        "changed"
    }
}
pub(super) fn diff(input: &ToolInput, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let (l, r) = input
        .try_borrow_pair()?
        .ok_or_else(|| invalid("Expected two manifests or lockfiles"))?;
    let left_doc = parse_doc(&l)?;
    let right_doc = parse_doc(&r)?;
    if left_doc["packages"].as_object().is_none()
        && right_doc["packages"].as_object().is_none()
        && (left_doc["package"].as_array().is_some() || right_doc["package"].as_array().is_some())
    {
        return diff_cargo_lock(&left_doc, &right_doc, c);
    }
    let left = parse(&left_doc, c)?;
    let right = parse(&right_doc, c)?;
    let mut changes = Vec::new();
    for path in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        c.check()?;
        let (old, new) = (left.get(path), right.get(path));
        let change = match (old, new) {
            (Some(a), Some(b)) if a != b => classify(a, b),
            (Some(_), None) => "removed",
            (None, Some(_)) => "added",
            _ => continue,
        };
        changes.push(json!({"path":path,"change":change,"before":old,"after":new}));
    }
    report(json!({"change_count":changes.len(),"changes":changes}))
}
