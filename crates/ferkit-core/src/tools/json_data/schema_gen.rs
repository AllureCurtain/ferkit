//! JSON -> Rust Serde / TypeScript / Go / Python Pydantic / Zod / SQL DDL / Kotlin / JSON Schema inference (`json-schema-gen`).

use std::collections::{BTreeMap, HashSet};

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Infers Rust `serde`, TypeScript, Go, Python Pydantic, Zod, SQL DDL, Kotlin, or JSON Schema from JSON.
pub struct JsonSchemaGenTool;

impl Tool for JsonSchemaGenTool {
    fn id(&self) -> &'static str {
        "json-schema-gen"
    }

    fn name(&self) -> &'static str {
        "JSON to Code / Schema"
    }

    fn summary(&self) -> &'static str {
        "Infer Rust Serde, TypeScript, Go, Python Pydantic, Zod, SQL DDL, Kotlin, Java, C#, GraphQL, Protobuf, or JSON Schema from JSON"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "json-to-rust",
            "json-to-ts",
            "json-to-go",
            "json-to-zod",
            "typegen",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "json",
            "schema",
            "rust",
            "serde",
            "typescript",
            "go",
            "golang",
            "python",
            "pydantic",
            "zod",
            "sql",
            "ddl",
            "kotlin",
            "java",
            "csharp",
            "graphql",
            "protobuf",
            "proto",
            "interface",
            "struct",
            "codegen",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "target",
                "Target Output",
                "Code or schema target language",
                vec![
                    "rust-serde",
                    "typescript",
                    "go-struct",
                    "python-pydantic",
                    "zod",
                    "sql-ddl",
                    "kotlin",
                    "java",
                    "csharp",
                    "graphql",
                    "protobuf",
                    "json-schema",
                ],
                "rust-serde",
            ),
            OptionSpec::text_opt(
                "root_name",
                "Root Type Name",
                "Top-level struct, class, table, or interface identifier",
                "RootPayload",
            )
            .as_compact(),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let out_lang = match options.get_str("target", "rust-serde") {
            "rust-serde" => Some("rust"),
            "typescript" | "zod" => Some("typescript"),
            "go-struct" => Some("go"),
            "python-pydantic" => Some("python"),
            "sql-ddl" => Some("sql"),
            "json-schema" => Some("json"),
            _ => None,
        };
        (Some("json"), out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("target", "rust-serde") {
            "rust-serde" => "rs",
            "typescript" | "zod" => "ts",
            "go-struct" => "go",
            "python-pydantic" => "py",
            "sql-ddl" => "sql",
            "kotlin" => "kt",
            "java" => "java",
            "csharp" => "cs",
            "graphql" => "graphql",
            "protobuf" => "proto",
            "json-schema" => "json",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"orderId":"ord_2026_01","amountCents":4900,"paid":true,"items":[{"sku":"ferkit-pro","qty":1}]}"#,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let val: Value = serde_json::from_str(raw.trim())
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON sample: {e}")))?;

        let target = options.get_str("target", "rust-serde");
        let root_raw = options.get_str("root_name", "RootPayload").trim();
        let root_name = to_pascal_case(if root_raw.is_empty() {
            "RootPayload"
        } else {
            root_raw
        });

        match target {
            "json-schema" => {
                let mut schema = infer_json_schema(&val);
                if let Some(obj) = schema.as_object_mut() {
                    obj.insert(
                        "$schema".to_owned(),
                        json!("https://json-schema.org/draft/2020-12/schema"),
                    );
                    obj.insert("title".to_owned(), json!(root_name));
                }
                let pretty = serde_json::to_string_pretty(&schema)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(pretty, schema))
            }
            "rust-serde" => {
                let mut defs = Vec::new();
                let root_ty = emit_rust_types(&val, &root_name, &mut defs);
                let mut code = String::from("use serde::{Deserialize, Serialize};\n\n");
                if !val.is_object() {
                    code.push_str(&format!("pub type {root_name} = {root_ty};\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("rust-serde", &root_name, code)
            }
            "typescript" => {
                let mut defs = Vec::new();
                let root_ty = emit_ts_types(&val, &root_name, &mut defs);
                let mut code = String::new();
                if !val.is_object() {
                    code.push_str(&format!("export type {root_name} = {root_ty};\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("typescript", &root_name, code)
            }
            "go-struct" => {
                let mut defs = Vec::new();
                let root_ty = emit_go_types(&val, &root_name, &mut defs);
                let mut code = String::from("package models\n\n");
                if !val.is_object() {
                    code.push_str(&format!("type {root_name} {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("go-struct", &root_name, code)
            }
            "python-pydantic" => {
                let mut defs = Vec::new();
                let root_ty = emit_pydantic_types(&val, &root_name, &mut defs);
                let mut code = String::from(
                    "from typing import Any, List, Optional\nfrom pydantic import BaseModel, Field\n\n",
                );
                // Pydantic needs child classes defined BEFORE parents referencing them.
                for def in &defs {
                    code.push_str(def);
                    code.push('\n');
                }
                if !val.is_object() {
                    code.push_str(&format!("{root_name} = {root_ty}\n"));
                }
                finish_codegen("python-pydantic", &root_name, code)
            }
            "zod" => {
                let mut defs = Vec::new();
                let root_expr = emit_zod_types(&val, &root_name, &mut defs);
                let mut code = String::from("import { z } from \"zod\";\n\n");
                for def in &defs {
                    code.push_str(def);
                    code.push('\n');
                }
                if !val.is_object() {
                    code.push_str(&format!(
                        "export const {root_name}Schema = {root_expr};\n\n"
                    ));
                }
                code.push_str(&format!(
                    "export type {root_name} = z.infer<typeof {root_name}Schema>;\n"
                ));
                finish_codegen("zod", &root_name, code)
            }
            "sql-ddl" => {
                let code = emit_sql_ddl(&val, &root_name);
                finish_codegen("sql-ddl", &root_name, code)
            }
            "kotlin" => {
                let mut defs = Vec::new();
                let root_ty = emit_kotlin_types(&val, &root_name, &mut defs);
                let mut code = String::from(
                    "import kotlinx.serialization.SerialName\nimport kotlinx.serialization.Serializable\nimport kotlinx.serialization.json.JsonElement\n\n",
                );
                if !val.is_object() {
                    code.push_str(&format!("typealias {root_name} = {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("kotlin", &root_name, code)
            }
            "java" => {
                let mut defs = Vec::new();
                let root_ty = emit_java_types(&val, &root_name, &mut defs);
                let mut code = String::from(
                    "import com.fasterxml.jackson.annotation.JsonProperty;\nimport java.util.List;\n\n",
                );
                if !val.is_object() {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("java", &root_name, code)
            }
            "csharp" => {
                let mut defs = Vec::new();
                let root_ty = emit_csharp_types(&val, &root_name, &mut defs);
                let mut code = String::from(
                    "using System.Collections.Generic;\nusing System.Text.Json.Serialization;\n\nnamespace Models;\n\n",
                );
                if !val.is_object() {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("csharp", &root_name, code)
            }
            "graphql" => {
                let mut defs = Vec::new();
                let root_ty = emit_graphql_types(&val, &root_name, &mut defs);
                let mut code = String::new();
                if !val.is_object() {
                    code.push_str(&format!("# Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("graphql", &root_name, code)
            }
            "protobuf" => {
                let mut defs = Vec::new();
                let root_ty = emit_proto_types(&val, &root_name, &mut defs);
                let mut code = String::from("syntax = \"proto3\";\n\npackage models;\n\n");
                if !val.is_object() {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("protobuf", &root_name, code)
            }
            other => Err(ToolError::InvalidOption {
                key: "target".to_owned(),
                reason: format!("unsupported codegen target `{other}`"),
            }),
        }
    }
}

fn finish_codegen(target: &str, root_name: &str, code: String) -> ToolResult<ToolOutput> {
    let trimmed = code.trim_end().to_owned();
    Ok(ToolOutput::with_structured(
        trimmed.clone(),
        json!({ "target": target, "root": root_name, "code": trimmed }),
    ))
}

struct MergedObjectField<'a> {
    sample: &'a Value,
    optional: bool,
}

fn merge_object_array<'a>(items: &'a [Value]) -> Option<Vec<(String, MergedObjectField<'a>)>> {
    if items.is_empty() || !items.iter().all(Value::is_object) {
        return None;
    }
    let mut order: Vec<String> = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut non_null_sample: BTreeMap<String, &'a Value> = BTreeMap::new();
    let mut any_null: HashSet<String> = HashSet::new();

    for item in items {
        let obj = item.as_object()?;
        for (k, v) in obj {
            if !counts.contains_key(k) {
                order.push(k.clone());
            }
            *counts.entry(k.clone()).or_insert(0) += 1;
            if v.is_null() {
                any_null.insert(k.clone());
            } else {
                non_null_sample.entry(k.clone()).or_insert(v);
            }
        }
    }

    let total = items.len();
    let mut merged = Vec::with_capacity(order.len());
    for k in order {
        let seen = counts.get(&k).copied().unwrap_or(0);
        let is_opt = seen < total || any_null.contains(&k);
        let sample = non_null_sample.get(&k).copied().unwrap_or(&Value::Null);
        merged.push((
            k,
            MergedObjectField {
                sample,
                optional: is_opt,
            },
        ));
    }
    Some(merged)
}

fn object_fields(map: &Map<String, Value>) -> Vec<(String, MergedObjectField<'_>)> {
    map.iter()
        .map(|(k, v)| {
            (
                k.clone(),
                MergedObjectField {
                    sample: v,
                    optional: v.is_null(),
                },
            )
        })
        .collect()
}

fn infer_json_schema(val: &Value) -> Value {
    match val {
        Value::Null => json!({ "type": "null" }),
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                json!({ "type": "integer" })
            } else {
                json!({ "type": "number" })
            }
        }
        Value::String(_) => json!({ "type": "string" }),
        Value::Array(items) => {
            let item_schema = if let Some(merged) = merge_object_array(items) {
                let mut props = Map::new();
                let mut required = Vec::new();
                for (k, field) in merged {
                    props.insert(k.clone(), infer_json_schema(field.sample));
                    if !field.optional {
                        required.push(Value::String(k));
                    }
                }
                json!({
                    "type": "object",
                    "properties": props,
                    "required": required,
                })
            } else {
                items
                    .iter()
                    .find(|v| !v.is_null())
                    .or_else(|| items.first())
                    .map(infer_json_schema)
                    .unwrap_or_else(|| json!({}))
            };
            json!({
                "type": "array",
                "items": item_schema,
            })
        }
        Value::Object(map) => {
            let mut props = Map::new();
            let mut required = Vec::new();
            for (k, v) in map {
                props.insert(k.clone(), infer_json_schema(v));
                if !v.is_null() {
                    required.push(Value::String(k.clone()));
                }
            }
            json!({
                "type": "object",
                "properties": props,
                "required": required,
            })
        }
    }
}

fn emit_rust_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "Option<serde_json::Value>".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(n) => {
            if n.is_i64() {
                "i64".to_owned()
            } else if n.is_u64() {
                "u64".to_owned()
            } else {
                "f64".to_owned()
            }
        }
        Value::String(_) => "String".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "Vec<serde_json::Value>".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_rust_struct(&item_name, &merged, defs);
                format!("Vec<{item_name}>")
            } else {
                let any_null = arr.iter().any(Value::is_null);
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_rust_types(sample, &item_name, defs);
                if any_null && !inner.starts_with("Option<") {
                    format!("Vec<Option<{inner}>>")
                } else {
                    format!("Vec<{inner}>")
                }
            }
        }
        Value::Object(map) => {
            let struct_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_rust_struct(&struct_name, &fields, defs);
            struct_name
        }
    }
}

fn emit_rust_struct(
    struct_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!(
        "#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct {struct_name} {{\n"
    );
    let mut used_idents: HashSet<String> = HashSet::new();
    for (k, field) in fields {
        let child_hint = format!("{struct_name}{}", to_pascal_case(k));
        let mut field_ty = emit_rust_types(field.sample, &child_hint, defs);
        if field.optional && !field_ty.starts_with("Option<") {
            field_ty = format!("Option<{field_ty}>");
        }
        let (mut ident, mut needs_rename) = sanitize_rust_field(k);
        if !used_idents.insert(ident.clone()) {
            let base = ident.strip_prefix("r#").unwrap_or(&ident).to_owned();
            let mut suffix = 2usize;
            loop {
                let candidate = format!("{base}_{suffix}");
                if used_idents.insert(candidate.clone()) {
                    ident = candidate;
                    needs_rename = true;
                    break;
                }
                suffix += 1;
            }
        }
        if needs_rename {
            let escaped_key = escape_rust_string(k);
            body.push_str(&format!("    #[serde(rename = \"{escaped_key}\")]\n"));
        }
        if field.optional {
            body.push_str("    #[serde(default)]\n");
        }
        body.push_str(&format!("    pub {ident}: {field_ty},\n"));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn emit_ts_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "unknown | null".to_owned(),
        Value::Bool(_) => "boolean".to_owned(),
        Value::Number(_) => "number".to_owned(),
        Value::String(_) => "string".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "unknown[]".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_ts_interface(&item_name, &merged, defs);
                format!("{item_name}[]")
            } else {
                let any_null = arr.iter().any(Value::is_null);
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_ts_types(sample, &item_name, defs);
                if any_null && !inner.contains("null") {
                    format!("({inner} | null)[]")
                } else {
                    format!("{inner}[]")
                }
            }
        }
        Value::Object(map) => {
            let iface_name = to_pascal_case(hint_name);
            let fields: Vec<(String, MergedObjectField<'_>)> = map
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        MergedObjectField {
                            sample: v,
                            optional: false,
                        },
                    )
                })
                .collect();
            emit_ts_interface(&iface_name, &fields, defs);
            iface_name
        }
    }
}

fn emit_ts_interface(
    iface_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("export interface {iface_name} {{\n");
    for (k, field) in fields {
        let child_hint = format!("{iface_name}{}", to_pascal_case(k));
        let field_ty = emit_ts_types(field.sample, &child_hint, defs);
        let prop = format_ts_prop_name(k);
        let opt_mark = if field.optional { "?" } else { "" };
        body.push_str(&format!("  {prop}{opt_mark}: {field_ty};\n"));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn format_ts_prop_name(k: &str) -> String {
    let valid_ident = !k.is_empty()
        && k.chars().enumerate().all(|(i, c)| {
            c == '_'
                || c == '$'
                || (i == 0 && c.is_ascii_alphabetic())
                || (i > 0 && c.is_ascii_alphanumeric())
        });
    if valid_ident {
        k.to_owned()
    } else {
        format!("\"{}\"", escape_rust_string(k))
    }
}

fn emit_go_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "any".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int64".to_owned()
            } else {
                "float64".to_owned()
            }
        }
        Value::String(_) => "string".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "[]any".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_go_struct(&item_name, &merged, defs);
                format!("[]{item_name}")
            } else {
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_go_types(sample, &item_name, defs);
                format!("[]{inner}")
            }
        }
        Value::Object(map) => {
            let struct_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_go_struct(&struct_name, &fields, defs);
            struct_name
        }
    }
}

fn emit_go_struct(
    struct_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("type {struct_name} struct {{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (k, field) in fields {
        let child_hint = format!("{struct_name}{}", to_pascal_case(k));
        let mut field_ty = emit_go_types(field.sample, &child_hint, defs);
        if field.optional
            && field_ty != "any"
            && !field_ty.starts_with('*')
            && !field_ty.starts_with("[]")
        {
            field_ty = format!("*{field_ty}");
        }
        let mut go_name = to_pascal_case(k);
        if !used.insert(go_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{go_name}{n}")) {
                n += 1;
            }
            go_name = format!("{go_name}{n}");
        }
        let omitempty = if field.optional { ",omitempty" } else { "" };
        let escaped = escape_rust_string(k);
        body.push_str(&format!(
            "\t{go_name} {field_ty} `json:\"{escaped}{omitempty}\"`\n"
        ));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn emit_pydantic_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "Optional[Any]".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int".to_owned()
            } else {
                "float".to_owned()
            }
        }
        Value::String(_) => "str".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "List[Any]".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_pydantic_class(&item_name, &merged, defs);
                format!("List[{item_name}]")
            } else {
                let any_null = arr.iter().any(Value::is_null);
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_pydantic_types(sample, &item_name, defs);
                if any_null && !inner.starts_with("Optional[") {
                    format!("List[Optional[{inner}]]")
                } else {
                    format!("List[{inner}]")
                }
            }
        }
        Value::Object(map) => {
            let cls_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_pydantic_class(&cls_name, &fields, defs);
            cls_name
        }
    }
}

fn emit_pydantic_class(
    cls_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("class {cls_name}(BaseModel):\n");
    if fields.is_empty() {
        body.push_str("    pass\n");
        defs.push(body);
        return;
    }
    let mut used: HashSet<String> = HashSet::new();
    for (k, field) in fields {
        let child_hint = format!("{cls_name}{}", to_pascal_case(k));
        let mut field_ty = emit_pydantic_types(field.sample, &child_hint, defs);
        if field.optional && !field_ty.starts_with("Optional[") {
            field_ty = format!("Optional[{field_ty}]");
        }
        let mut py_name = to_snake_ident(k);
        if is_python_keyword(&py_name) {
            py_name.push('_');
        }
        if !used.insert(py_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{py_name}_{n}")) {
                n += 1;
            }
            py_name = format!("{py_name}_{n}");
        }
        let needs_alias = py_name != *k;
        let escaped = escape_rust_string(k);
        match (field.optional, needs_alias) {
            (true, true) => {
                body.push_str(&format!(
                    "    {py_name}: {field_ty} = Field(default=None, alias=\"{escaped}\")\n"
                ));
            }
            (true, false) => {
                body.push_str(&format!("    {py_name}: {field_ty} = None\n"));
            }
            (false, true) => {
                body.push_str(&format!(
                    "    {py_name}: {field_ty} = Field(alias=\"{escaped}\")\n"
                ));
            }
            (false, false) => {
                body.push_str(&format!("    {py_name}: {field_ty}\n"));
            }
        }
    }
    defs.push(body);
}

fn emit_zod_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "z.null()".to_owned(),
        Value::Bool(_) => "z.boolean()".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "z.number().int()".to_owned()
            } else {
                "z.number()".to_owned()
            }
        }
        Value::String(_) => "z.string()".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "z.array(z.unknown())".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_zod_object(&item_name, &merged, defs);
                format!("z.array({item_name}Schema)")
            } else {
                let any_null = arr.iter().any(Value::is_null);
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_zod_types(sample, &item_name, defs);
                if any_null && inner != "z.null()" {
                    format!("z.array({inner}.nullable())")
                } else {
                    format!("z.array({inner})")
                }
            }
        }
        Value::Object(map) => {
            let schema_base = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_zod_object(&schema_base, &fields, defs);
            format!("{schema_base}Schema")
        }
    }
}

fn emit_zod_object(
    base_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("export const {base_name}Schema = z.object({{\n");
    for (k, field) in fields {
        let child_hint = format!("{base_name}{}", to_pascal_case(k));
        let mut field_expr = emit_zod_types(field.sample, &child_hint, defs);
        if field.optional && field_expr != "z.null()" {
            field_expr.push_str(".nullable().optional()");
        }
        let prop = format_ts_prop_name(k);
        body.push_str(&format!("  {prop}: {field_expr},\n"));
    }
    body.push_str("});\n");
    defs.push(body);
}

fn emit_sql_ddl(val: &Value, root_name: &str) -> String {
    let table = to_snake_ident(root_name);
    let fields_opt: Option<Vec<(String, MergedObjectField<'_>)>> = match val {
        Value::Object(map) => Some(object_fields(map)),
        Value::Array(arr) => merge_object_array(arr),
        _ => None,
    };
    let Some(fields) = fields_opt else {
        let col_ty = sql_column_type(val);
        return format!(
            "CREATE TABLE {table} (\n    id BIGINT PRIMARY KEY,\n    value {col_ty}\n);\n"
        );
    };

    let mut out = format!("CREATE TABLE {table} (\n");
    let has_id = fields.iter().any(|(k, _)| k.eq_ignore_ascii_case("id"));
    let mut cols: Vec<String> = Vec::new();
    if !has_id {
        cols.push("    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY".to_owned());
    }
    for (k, field) in &fields {
        let col_name = to_snake_ident(k);
        let col_ty = sql_column_type(field.sample);
        let null_clause = if field.optional { "" } else { " NOT NULL" };
        let pk_clause = if k.eq_ignore_ascii_case("id") {
            " PRIMARY KEY"
        } else {
            ""
        };
        cols.push(format!("    {col_name} {col_ty}{null_clause}{pk_clause}"));
    }
    out.push_str(&cols.join(",\n"));
    out.push_str("\n);\n");
    out
}

fn sql_column_type(val: &Value) -> &'static str {
    match val {
        Value::Null => "TEXT",
        Value::Bool(_) => "BOOLEAN",
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "BIGINT"
            } else {
                "DOUBLE PRECISION"
            }
        }
        Value::String(s) => {
            if chrono::DateTime::parse_from_rfc3339(s).is_ok() {
                "TIMESTAMPTZ"
            } else if uuid::Uuid::parse_str(s).is_ok() {
                "UUID"
            } else if s.len() <= 255 {
                "VARCHAR(255)"
            } else {
                "TEXT"
            }
        }
        Value::Array(_) | Value::Object(_) => "JSONB",
    }
}

fn emit_kotlin_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "JsonElement?".to_owned(),
        Value::Bool(_) => "Boolean".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "Long".to_owned()
            } else {
                "Double".to_owned()
            }
        }
        Value::String(_) => "String".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "List<JsonElement>".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_kotlin_class(&item_name, &merged, defs);
                format!("List<{item_name}>")
            } else {
                let any_null = arr.iter().any(Value::is_null);
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_kotlin_types(sample, &item_name, defs);
                if any_null && !inner.ends_with('?') {
                    format!("List<{inner}?>")
                } else {
                    format!("List<{inner}>")
                }
            }
        }
        Value::Object(map) => {
            let cls_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_kotlin_class(&cls_name, &fields, defs);
            cls_name
        }
    }
}

fn emit_kotlin_class(
    cls_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("@Serializable\ndata class {cls_name}(\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, (k, field)) in fields.iter().enumerate() {
        let child_hint = format!("{cls_name}{}", to_pascal_case(k));
        let mut field_ty = emit_kotlin_types(field.sample, &child_hint, defs);
        if field.optional && !field_ty.ends_with('?') {
            field_ty.push('?');
        }
        let mut kt_name = to_camel_ident(k);
        if !used.insert(kt_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{kt_name}{n}")) {
                n += 1;
            }
            kt_name = format!("{kt_name}{n}");
        }
        if kt_name != *k {
            let escaped = escape_rust_string(k);
            body.push_str(&format!("    @SerialName(\"{escaped}\")\n"));
        }
        let default_eq = if field.optional { " = null" } else { "" };
        let comma = if idx + 1 < fields.len() { "," } else { "" };
        body.push_str(&format!(
            "    val {kt_name}: {field_ty}{default_eq}{comma}\n"
        ));
    }
    body.push_str(")\n");
    defs.push(body);
}

fn emit_java_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "Object".to_owned(),
        Value::Bool(_) => "Boolean".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "Long".to_owned()
            } else {
                "Double".to_owned()
            }
        }
        Value::String(_) => "String".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "List<Object>".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_java_record(&item_name, &merged, defs);
                format!("List<{item_name}>")
            } else {
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_java_types(sample, &item_name, defs);
                format!("List<{inner}>")
            }
        }
        Value::Object(map) => {
            let cls_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_java_record(&cls_name, &fields, defs);
            cls_name
        }
    }
}

fn emit_java_record(
    cls_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("public record {cls_name}(\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, (k, field)) in fields.iter().enumerate() {
        let child_hint = format!("{cls_name}{}", to_pascal_case(k));
        let field_ty = emit_java_types(field.sample, &child_hint, defs);
        let mut java_name = to_camel_ident(k);
        if !used.insert(java_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{java_name}{n}")) {
                n += 1;
            }
            java_name = format!("{java_name}{n}");
        }
        if java_name != *k {
            let escaped = escape_rust_string(k);
            body.push_str(&format!("    @JsonProperty(\"{escaped}\")\n"));
        }
        let comma = if idx + 1 < fields.len() { "," } else { "" };
        body.push_str(&format!("    {field_ty} {java_name}{comma}\n"));
    }
    body.push_str(") {}\n");
    defs.push(body);
}

fn emit_csharp_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "object?".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "long".to_owned()
            } else {
                "double".to_owned()
            }
        }
        Value::String(_) => "string".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "List<object>".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_csharp_record(&item_name, &merged, defs);
                format!("List<{item_name}>")
            } else {
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_csharp_types(sample, &item_name, defs);
                format!("List<{inner}>")
            }
        }
        Value::Object(map) => {
            let cls_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_csharp_record(&cls_name, &fields, defs);
            cls_name
        }
    }
}

fn emit_csharp_record(
    cls_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("public sealed record {cls_name}\n{{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (k, field) in fields {
        let child_hint = format!("{cls_name}{}", to_pascal_case(k));
        let mut field_ty = emit_csharp_types(field.sample, &child_hint, defs);
        if field.optional && !field_ty.ends_with('?') {
            field_ty.push('?');
        }
        let mut prop_name = to_pascal_case(k);
        if !used.insert(prop_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{prop_name}{n}")) {
                n += 1;
            }
            prop_name = format!("{prop_name}{n}");
        }
        let escaped = escape_rust_string(k);
        body.push_str(&format!("    [JsonPropertyName(\"{escaped}\")]\n"));
        let req = if field.optional { "" } else { "required " };
        body.push_str(&format!(
            "    public {req}{field_ty} {prop_name} {{ get; init; }}\n"
        ));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn emit_graphql_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "String".to_owned(),
        Value::Bool(_) => "Boolean".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "Int".to_owned()
            } else {
                "Float".to_owned()
            }
        }
        Value::String(_) => "String".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "[String!]".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_graphql_object(&item_name, &merged, defs);
                format!("[{item_name}!]")
            } else {
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_graphql_types(sample, &item_name, defs);
                format!("[{inner}!]")
            }
        }
        Value::Object(map) => {
            let type_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_graphql_object(&type_name, &fields, defs);
            type_name
        }
    }
}

fn emit_graphql_object(
    type_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("type {type_name} {{\n");
    for (k, field) in fields {
        let child_hint = format!("{type_name}{}", to_pascal_case(k));
        let field_ty = emit_graphql_types(field.sample, &child_hint, defs);
        let bang = if field.optional { "" } else { "!" };
        let gql_name = to_camel_ident(k);
        body.push_str(&format!("  {gql_name}: {field_ty}{bang}\n"));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn emit_proto_types(val: &Value, hint_name: &str, defs: &mut Vec<String>) -> String {
    match val {
        Value::Null => "string".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int64".to_owned()
            } else {
                "double".to_owned()
            }
        }
        Value::String(_) => "string".to_owned(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "repeated string".to_owned();
            }
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_name = format!("{}Item", to_pascal_case(singular));
            if let Some(merged) = merge_object_array(arr) {
                emit_proto_message(&item_name, &merged, defs);
                format!("repeated {item_name}")
            } else {
                let sample = arr.iter().find(|v| !v.is_null()).unwrap_or(&arr[0]);
                let inner = emit_proto_types(sample, &item_name, defs);
                let inner_clean = inner.strip_prefix("repeated ").unwrap_or(&inner);
                format!("repeated {inner_clean}")
            }
        }
        Value::Object(map) => {
            let msg_name = to_pascal_case(hint_name);
            let fields = object_fields(map);
            emit_proto_message(&msg_name, &fields, defs);
            msg_name
        }
    }
}

fn emit_proto_message(
    msg_name: &str,
    fields: &[(String, MergedObjectField<'_>)],
    defs: &mut Vec<String>,
) {
    let mut body = format!("message {msg_name} {{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, (k, field)) in fields.iter().enumerate() {
        let child_hint = format!("{msg_name}{}", to_pascal_case(k));
        let field_ty = emit_proto_types(field.sample, &child_hint, defs);
        let mut snake = to_snake_ident(k);
        if !used.insert(snake.clone()) {
            let mut n = 2;
            while !used.insert(format!("{snake}_{n}")) {
                n += 1;
            }
            snake = format!("{snake}_{n}");
        }
        let opt_prefix = if field.optional && !field_ty.starts_with("repeated ") {
            "optional "
        } else {
            ""
        };
        body.push_str(&format!(
            "  {opt_prefix}{field_ty} {snake} = {};\n",
            idx + 1
        ));
    }
    body.push_str("}\n");
    defs.push(body);
}

fn escape_rust_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn to_pascal_case(raw: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if cap_next {
                out.push(ch.to_ascii_uppercase());
                cap_next = false;
            } else {
                out.push(ch);
            }
        } else {
            cap_next = true;
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        format!("Type{out}")
    } else {
        out
    }
}

fn to_camel_ident(raw: &str) -> String {
    let pascal = to_pascal_case(raw);
    let mut chars = pascal.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
        None => "field".to_owned(),
    }
}

fn to_snake_ident(raw: &str) -> String {
    let mut snake = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if idx > 0 && !snake.ends_with('_') {
                snake.push('_');
            }
            snake.push(ch.to_ascii_lowercase());
        } else if ch.is_ascii_alphanumeric() {
            snake.push(ch);
        } else if !snake.ends_with('_') && !snake.is_empty() {
            snake.push('_');
        }
    }
    let clean = snake.trim_matches('_').to_owned();
    if clean.is_empty() || clean.as_bytes()[0].is_ascii_digit() {
        format!("field_{clean}")
    } else {
        clean
    }
}

fn is_python_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

fn sanitize_rust_field(raw: &str) -> (String, bool) {
    let base = to_snake_ident(raw);

    const NON_RAW_KEYWORDS: &[&str] = &["self", "super", "crate", "Self"];
    if NON_RAW_KEYWORDS.contains(&base.as_str()) {
        return (format!("{base}_field"), true);
    }

    const RAW_KEYWORDS: &[&str] = &[
        "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else",
        "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop",
        "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
        "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
        "virtual", "where", "while", "yield", "abstract",
    ];
    if RAW_KEYWORDS.contains(&base.as_str()) {
        (format!("r#{base}"), base != raw)
    } else {
        let needs_rename = base != raw;
        (base, needs_rename)
    }
}
