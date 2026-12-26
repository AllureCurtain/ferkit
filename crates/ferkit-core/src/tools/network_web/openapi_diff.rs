//! Wire contract compatibility for an old client talking to a new service.
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// Compares two OpenAPI 3.0/3.1 specifications and reports breaking changes.
pub struct OpenApiDiffTool;
const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

impl Tool for OpenApiDiffTool {
    fn id(&self) -> &'static str {
        "openapi-diff"
    }
    fn name(&self) -> &'static str {
        "OpenAPI Compatibility"
    }
    fn summary(&self) -> &'static str {
        "Compare OpenAPI 3.0 and 3.1 operations and flag breaking contract changes"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["openapi", "swagger", "breaking", "api", "diff", "yaml"]
    }
    fn is_two_pane(&self) -> bool {
        true
    }
    fn supports_change_jump(&self) -> bool {
        true
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "output",
            "Output Format",
            "List changes or emit a JSON report",
            vec!["report", "json"],
            "report",
        )]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("openapi: 3.0.3\npaths:\n  /pets:\n    get:\n      responses:\n        '200': {description: OK}","openapi: 3.1.0\npaths: {}"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left, right) = crate::tools::util::extract_pair(input)?;
        let old = parse(&left)?;
        cancel.check()?;
        let new = parse(&right)?;
        let mut diff = Comparison {
            old: &old,
            new: &new,
            cancel,
            path: "",
            method: "",
            changes: vec![],
            visited: 0,
            bytes: 0,
        };

        let old_paths = indexed_paths(&old["paths"]);
        let new_paths = indexed_paths(&new["paths"]);
        let templates: BTreeSet<&str> = old_paths
            .keys()
            .chain(new_paths.keys())
            .map(String::as_str)
            .collect();

        for template in templates {
            cancel.check()?;
            match (old_paths.get(template), new_paths.get(template)) {
                (Some((old_path, old_params)), Some((new_path, new_params))) => {
                    diff.path = new_path;
                    let mut param_renames: BTreeMap<String, String> = BTreeMap::new();
                    for (old_p, new_p) in old_params.iter().zip(new_params.iter()) {
                        if old_p != new_p {
                            param_renames.insert(old_p.clone(), new_p.clone());
                            diff.method = "";
                            let path_ptr = format!("/paths/{}", escape(new_path));
                            diff.record(
                                "path-parameter-renamed",
                                false,
                                &path_ptr,
                                &json!(old_p),
                                &json!(new_p),
                            )?;
                        }
                    }
                    let a = resolve(&old, &old["paths"][*old_path])?;
                    let b = resolve(&new, &new["paths"][*new_path])?;
                    for method in METHODS {
                        diff.method = method;
                        let pointer = format!("/paths/{}/{method}", escape(new_path));
                        match (a.get(method), b.get(method)) {
                            (Some(before), Some(after)) => {
                                diff.operation(a, b, before, after, &pointer, &param_renames)?;
                            }
                            (Some(before), None) => diff.record(
                                "operation-removed",
                                true,
                                &pointer,
                                before,
                                &Value::Null,
                            )?,
                            (None, Some(after)) => diff.record(
                                "operation-added",
                                false,
                                &pointer,
                                &Value::Null,
                                after,
                            )?,
                            _ => {}
                        }
                    }
                }
                (Some((old_path, _)), None) => {
                    diff.path = old_path;
                    let a = resolve(&old, &old["paths"][*old_path])?;
                    for method in METHODS {
                        if let Some(before) = a.get(method) {
                            diff.method = method;
                            let pointer = format!("/paths/{}/{method}", escape(old_path));
                            diff.record("operation-removed", true, &pointer, before, &Value::Null)?;
                        }
                    }
                }
                (None, Some((new_path, _))) => {
                    diff.path = new_path;
                    let b = resolve(&new, &new["paths"][*new_path])?;
                    for method in METHODS {
                        if let Some(after) = b.get(method) {
                            diff.method = method;
                            let pointer = format!("/paths/{}/{method}", escape(new_path));
                            diff.record("operation-added", false, &pointer, &Value::Null, after)?;
                        }
                    }
                }
                (None, None) => {}
            }
        }
        let breaking = diff
            .changes
            .iter()
            .filter(|v| v["severity"] == "breaking")
            .count();
        let mut report = format!("{} changes, {breaking} breaking", diff.changes.len());
        for change in &diff.changes {
            let field = |key: &str| change[key].as_str().unwrap_or_default();
            let _ = write!(
                report,
                "\n@{} {}  {}  {}  {}",
                field("method"),
                field("path"),
                field("severity"),
                field("rule_id"),
                field("pointer")
            );
        }
        let data = json!({"breaking_count":breaking,"total_changes":diff.changes.len(),"changes":diff.changes});
        if options.get_str("output", "report") == "json" {
            report = serde_json::to_string_pretty(&data).map_err(invalid)?;
        }
        Ok(ToolOutput::with_structured(report, data))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
fn parse(text: &str) -> ToolResult<Value> {
    if text.len() > 8 * 1024 * 1024 {
        return Err(invalid("OpenAPI input exceeds 8 MiB"));
    }
    let doc: Value = serde_yaml_ng::from_str(text).map_err(invalid)?;
    let version = doc["openapi"].as_str().unwrap_or_default();
    if !(version.starts_with("3.0.") || version.starts_with("3.1.")) || !doc["paths"].is_object() {
        return Err(invalid(
            "Expected OpenAPI 3.0.x or 3.1.x with a paths object",
        ));
    }
    Ok(doc)
}

/// Normalizes OpenAPI path template parameter names (`/pets/{id}` -> `("/pets/{}", ["id"])`)
/// so renaming a path variable does not look like removing and adding an endpoint.
fn normalize_path_template(path: &str) -> (String, Vec<String>) {
    let mut norm = String::with_capacity(path.len());
    let mut params = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        norm.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            params.push(after_open[..close].to_owned());
            norm.push_str("{}");
            rest = &after_open[close + 1..];
        } else {
            norm.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    norm.push_str(rest);
    (norm, params)
}

fn indexed_paths(paths: &Value) -> BTreeMap<String, (&str, Vec<String>)> {
    let mut map = BTreeMap::new();
    if let Some(obj) = paths.as_object() {
        for key in obj.keys() {
            if key.starts_with('/') {
                let (norm, params) = normalize_path_template(key);
                map.insert(norm, (key.as_str(), params));
            }
        }
    }
    map
}

fn keys<'a>(a: &'a Value, b: &'a Value) -> impl Iterator<Item = &'a str> {
    [a, b]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|m| m.keys().map(String::as_str))
        .collect::<BTreeSet<_>>()
        .into_iter()
}
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
fn resolve<'a>(doc: &'a Value, mut item: &'a Value) -> ToolResult<&'a Value> {
    for _ in 0..64 {
        let Some(reference) = item.get("$ref") else {
            return Ok(item);
        };
        let fragment = reference
            .as_str()
            .and_then(|r| r.strip_prefix('#'))
            .ok_or_else(|| invalid("Only local OpenAPI references are supported"))?;
        let pointer = urlencoding::decode(fragment).map_err(invalid)?;
        item = doc
            .pointer(&pointer)
            .ok_or_else(|| invalid(format!("Unresolved OpenAPI reference: {reference}")))?;
    }
    Err(invalid(
        "Cyclic or excessively deep OpenAPI reference chain",
    ))
}

type Parameters<'a> = BTreeMap<(&'a str, String), (&'a Value, String)>;
fn parameters<'a>(
    doc: &'a Value,
    path: &'a Value,
    op: &'a Value,
    ptr: &str,
) -> ToolResult<Parameters<'a>> {
    let mut result = BTreeMap::new();
    let root = ptr.rsplit_once('/').map_or(ptr, |(p, _)| p);
    for (parent, base) in [(path, root), (op, ptr)] {
        let Some(items) = parent.get("parameters") else {
            continue;
        };
        for (i, item) in items
            .as_array()
            .ok_or_else(|| invalid("Expected parameters array"))?
            .iter()
            .enumerate()
        {
            let param = resolve(doc, item)?;
            let location = param["in"]
                .as_str()
                .ok_or_else(|| invalid("Parameter missing in"))?;
            let name = param["name"]
                .as_str()
                .ok_or_else(|| invalid("Parameter missing name"))?;
            let name = if location == "header" {
                name.to_ascii_lowercase()
            } else {
                name.to_owned()
            };
            result.insert((location, name), (param, format!("{base}/parameters/{i}")));
        }
    }
    Ok(result)
}

fn effective_security<'a>(doc: &'a Value, op: &'a Value) -> Option<&'a Value> {
    op.get("security").or_else(|| doc.get("security"))
}

fn security_requirements(sec: Option<&Value>) -> BTreeSet<String> {
    sec.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect()
}

struct Comparison<'a> {
    old: &'a Value,
    new: &'a Value,
    cancel: &'a CancellationToken,
    path: &'a str,
    method: &'static str,
    changes: Vec<Value>,
    visited: usize,
    bytes: usize,
}

impl<'a> Comparison<'a> {
    fn record(
        &mut self,
        rule: &str,
        breaking: bool,
        pointer: &str,
        before: &Value,
        after: &Value,
    ) -> ToolResult<()> {
        self.cancel.check()?;
        let change = json!({"rule_id":rule,"severity":if breaking {"breaking"}else{"compatible"},
            "path":self.path,"method":self.method.to_ascii_uppercase(),"pointer":pointer,"before":before,"after":after});
        self.bytes += change.to_string().len();
        if self.changes.len() >= 10000 || self.bytes > 16 * 1024 * 1024 {
            return Err(invalid("OpenAPI report limit exceeded"));
        }
        self.changes.push(change);
        Ok(())
    }
    fn operation(
        &mut self,
        old_path: &'a Value,
        new_path: &'a Value,
        a: &'a Value,
        b: &'a Value,
        ptr: &str,
        param_renames: &BTreeMap<String, String>,
    ) -> ToolResult<()> {
        let old_dep = a["deprecated"] == true;
        let new_dep = b["deprecated"] == true;
        if old_dep != new_dep {
            self.record(
                "deprecated-changed",
                false,
                &format!("{ptr}/deprecated"),
                &json!(old_dep),
                &json!(new_dep),
            )?;
        }

        let old_sec_val = effective_security(self.old, a);
        let new_sec_val = effective_security(self.new, b);
        let old_sec = security_requirements(old_sec_val);
        let new_sec = security_requirements(new_sec_val);
        if old_sec != new_sec {
            let old_open = old_sec.is_empty() || old_sec.contains("{}");
            let new_open = new_sec.is_empty() || new_sec.contains("{}");
            let breaking = !new_open && (old_open || !old_sec.is_subset(&new_sec));
            self.record(
                "security-changed",
                breaking,
                &format!("{ptr}/security"),
                old_sec_val.unwrap_or(&Value::Null),
                new_sec_val.unwrap_or(&Value::Null),
            )?;
        }

        let left = parameters(self.old, old_path, a, ptr)?;
        let right = parameters(self.new, new_path, b, ptr)?;
        let mut matched_right: BTreeSet<(&str, String)> = BTreeSet::new();
        for (key, (before, path)) in &left {
            self.cancel.check()?;
            let mapped_key = if key.0 == "path" {
                (
                    key.0,
                    param_renames
                        .get(&key.1)
                        .cloned()
                        .unwrap_or_else(|| key.1.clone()),
                )
            } else {
                key.clone()
            };
            if let Some((after, target)) = right.get(&mapped_key) {
                matched_right.insert(mapped_key);
                self.required(before, after, target, "parameter-required-changed")?;
                self.schema(
                    &before["schema"],
                    &after["schema"],
                    &format!("{target}/schema"),
                    true,
                    &mut vec![],
                )?;
                self.content(before, after, target, true)?;
            } else {
                self.record("parameter-removed", true, path, before, &Value::Null)?;
            }
        }
        for (key, (after, path)) in &right {
            if !matched_right.contains(key) {
                self.record(
                    "parameter-added",
                    after["required"] == true || key.0 == "path",
                    path,
                    &Value::Null,
                    after,
                )?;
            }
        }
        let old_body = resolve(self.old, &a["requestBody"])?;
        let new_body = resolve(self.new, &b["requestBody"])?;
        let body = format!("{ptr}/requestBody");
        if old_body.is_null() != new_body.is_null() {
            self.record(
                if old_body.is_null() {
                    "request-body-added"
                } else {
                    "request-body-removed"
                },
                new_body.is_null() || new_body["required"] == true,
                &body,
                old_body,
                new_body,
            )?;
        } else {
            self.required(old_body, new_body, &body, "request-body-required-changed")?;
            self.content(old_body, new_body, &body, true)?;
        }
        for status in keys(&a["responses"], &b["responses"]).filter(|s| !s.starts_with("x-")) {
            let path = format!("{ptr}/responses/{}", escape(status));
            let old = resolve(self.old, &a["responses"][status])?;
            let new = resolve(self.new, &b["responses"][status])?;
            if old.is_null() || new.is_null() {
                self.record(
                    if old.is_null() {
                        "response-added"
                    } else {
                        "response-removed"
                    },
                    new.is_null(),
                    &path,
                    old,
                    new,
                )?;
            } else {
                self.content(old, new, &path, false)?;
            }
        }
        Ok(())
    }
    fn required(&mut self, a: &Value, b: &Value, ptr: &str, rule: &str) -> ToolResult<()> {
        let (old, new) = (a["required"] == true, b["required"] == true);
        if old != new {
            self.record(
                rule,
                new,
                &format!("{ptr}/required"),
                &json!(old),
                &json!(new),
            )?;
        }
        Ok(())
    }
    fn content(&mut self, a: &'a Value, b: &'a Value, ptr: &str, request: bool) -> ToolResult<()> {
        for media in keys(&a["content"], &b["content"]) {
            let path = format!("{ptr}/content/{}", escape(media));
            let before = &a["content"][media];
            let after = &b["content"][media];
            if before.is_null() || after.is_null() {
                self.record(
                    if before.is_null() {
                        "media-type-added"
                    } else {
                        "media-type-removed"
                    },
                    after.is_null(),
                    &path,
                    before,
                    after,
                )?;
            } else {
                self.schema(
                    &before["schema"],
                    &after["schema"],
                    &format!("{path}/schema"),
                    request,
                    &mut vec![],
                )?;
            }
        }
        Ok(())
    }
    fn schema(
        &mut self,
        a: &'a Value,
        b: &'a Value,
        ptr: &str,
        request: bool,
        stack: &mut Vec<(&'a Value, &'a Value)>,
    ) -> ToolResult<()> {
        self.cancel.check()?;
        self.visited += 1;
        if self.visited > 100000 || stack.len() >= 64 {
            return Err(invalid("OpenAPI schema comparison limit exceeded"));
        }
        let a = resolve(self.old, a)?;
        let b = resolve(self.new, b)?;
        // Recursive models are valid. Only skip pairs already on this traversal path.
        if stack
            .iter()
            .any(|(x, y)| std::ptr::eq(*x, a) && std::ptr::eq(*y, b))
        {
            return Ok(());
        }
        stack.push((a, b));
        let (old_types, old_null) = types(a);
        let (new_types, new_null) = types(b);
        if old_types != new_types {
            let breaks = if request {
                restricts(&old_types, &new_types)
            } else {
                restricts(&new_types, &old_types)
            };
            self.record(
                "type-changed",
                breaks,
                &format!("{ptr}/type"),
                &a["type"],
                &b["type"],
            )?;
        }
        if old_null != new_null {
            self.record(
                "nullable-changed",
                request != new_null,
                &format!("{ptr}/nullable"),
                &json!(old_null),
                &json!(new_null),
            )?;
        }
        let old_fmt = a["format"].as_str();
        let new_fmt = b["format"].as_str();
        if old_fmt != new_fmt {
            let breaking = if request {
                new_fmt.is_some()
            } else {
                old_fmt.is_some()
            };
            self.record(
                "format-changed",
                breaking,
                &format!("{ptr}/format"),
                &a["format"],
                &b["format"],
            )?;
        }
        let old_dep = a["deprecated"] == true;
        let new_dep = b["deprecated"] == true;
        if old_dep != new_dep {
            self.record(
                "deprecated-changed",
                false,
                &format!("{ptr}/deprecated"),
                &json!(old_dep),
                &json!(new_dep),
            )?;
        }
        let values = |schema: &Value| {
            schema["enum"]
                .as_array()
                .into_iter()
                .flatten()
                .map(Value::to_string)
                .collect::<BTreeSet<_>>()
        };
        let (old, new) = (values(a), values(b));
        if old != new {
            let breaking = if request {
                restricts(&old, &new)
            } else {
                restricts(&new, &old)
            };
            self.record(
                "enum-changed",
                breaking,
                &format!("{ptr}/enum"),
                &a["enum"],
                &b["enum"],
            )?;
        }
        let old_required = required_names(a);
        let new_required = required_names(b);
        for name in old_required.symmetric_difference(&new_required) {
            let added = new_required.contains(name);
            let field_val = json!(name);
            self.record(
                if added {
                    "required-added"
                } else {
                    "required-removed"
                },
                request == added,
                &format!("{ptr}/required/{}", escape(name)),
                if added { &Value::Null } else { &field_val },
                if added { &field_val } else { &Value::Null },
            )?;
        }
        for name in keys(&a["properties"], &b["properties"]) {
            let path = format!("{ptr}/properties/{}", escape(name));
            let old = &a["properties"][name];
            let new = &b["properties"][name];
            if old.is_null() || new.is_null() {
                let breaking = new.is_null() && (!request || b["additionalProperties"] == false);
                self.record(
                    if new.is_null() {
                        "property-removed"
                    } else {
                        "property-added"
                    },
                    breaking,
                    &path,
                    old,
                    new,
                )?;
            } else {
                self.schema(old, new, &path, request, stack)?;
            }
        }
        if a.get("items").is_some() || b.get("items").is_some() {
            self.schema(
                &a["items"],
                &b["items"],
                &format!("{ptr}/items"),
                request,
                stack,
            )?;
        }
        for kw in ["allOf", "oneOf", "anyOf"] {
            let old_arr = a.get(kw).and_then(Value::as_array);
            let new_arr = b.get(kw).and_then(Value::as_array);
            if old_arr.is_some() || new_arr.is_some() {
                let old_slice = old_arr.map(Vec::as_slice).unwrap_or(&[]);
                let new_slice = new_arr.map(Vec::as_slice).unwrap_or(&[]);
                if old_slice.len() != new_slice.len() {
                    let restricts_input = if kw == "allOf" {
                        new_slice.len() > old_slice.len()
                    } else {
                        new_slice.len() < old_slice.len()
                    };
                    let breaking = if request {
                        restricts_input
                    } else {
                        !restricts_input
                    };
                    self.record(
                        &format!("{kw}-changed"),
                        breaking,
                        &format!("{ptr}/{kw}"),
                        &a[kw],
                        &b[kw],
                    )?;
                }
                for (i, (oa, nb)) in old_slice.iter().zip(new_slice.iter()).enumerate() {
                    self.schema(oa, nb, &format!("{ptr}/{kw}/{i}"), request, stack)?;
                }
            }
        }
        stack.pop();
        Ok(())
    }
}
fn required_names(schema: &Value) -> BTreeSet<&str> {
    schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}
fn types(schema: &Value) -> (BTreeSet<&str>, bool) {
    let t = &schema["type"];
    let mut types: BTreeSet<_> = t
        .as_str()
        .into_iter()
        .chain(t.as_array().into_iter().flatten().filter_map(Value::as_str))
        .collect();
    let nullable = types.remove("null") || schema["nullable"] == true;
    (types, nullable)
}
// An omitted constraint accepts every value.
fn restricts<T: Ord>(before: &BTreeSet<T>, after: &BTreeSet<T>) -> bool {
    !after.is_empty() && (before.is_empty() || !before.is_subset(after))
}
