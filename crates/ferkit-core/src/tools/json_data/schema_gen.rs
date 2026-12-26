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

        let mut steps = 0usize;
        let inferred = infer_type(&val, cancel, &mut steps)?;
        let is_root_obj = matches!(inferred, InferredType::Object(_));
        let mut names = NameRegistry::default();

        match target {
            "json-schema" => {
                let mut schema = emit_json_schema(&inferred, cancel)?;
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
                let root_ty =
                    emit_rust_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from("use serde::{Deserialize, Serialize};\n\n");
                if !is_root_obj {
                    code.push_str(&format!("pub type {root_name} = {root_ty};\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("rust-serde", &root_name, &code)
            }
            "typescript" => {
                let mut defs = Vec::new();
                let root_ty = emit_ts_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::new();
                if !is_root_obj {
                    code.push_str(&format!("export type {root_name} = {root_ty};\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("typescript", &root_name, &code)
            }
            "go-struct" => {
                let mut defs = Vec::new();
                let root_ty = emit_go_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from("package models\n\n");
                if !is_root_obj {
                    code.push_str(&format!("type {root_name} {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("go-struct", &root_name, &code)
            }
            "python-pydantic" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_pydantic_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from(
                    "from typing import Any, List, Optional\nfrom pydantic import BaseModel, Field\n\n",
                );
                // Pydantic needs child classes defined BEFORE parents referencing them.
                for def in &defs {
                    code.push_str(def);
                    code.push('\n');
                }
                if !is_root_obj {
                    code.push_str(&format!("{root_name} = {root_ty}\n"));
                }
                finish_codegen("python-pydantic", &root_name, &code)
            }
            "zod" => {
                let mut defs = Vec::new();
                let root_expr =
                    emit_zod_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from("import { z } from \"zod\";\n\n");
                for def in &defs {
                    code.push_str(def);
                    code.push('\n');
                }
                if !is_root_obj {
                    code.push_str(&format!(
                        "export const {root_name}Schema = {root_expr};\n\n"
                    ));
                }
                code.push_str(&format!(
                    "export type {root_name} = z.infer<typeof {root_name}Schema>;\n"
                ));
                finish_codegen("zod", &root_name, &code)
            }
            "sql-ddl" => {
                let code = emit_sql_ddl(&inferred, &root_name, cancel)?;
                finish_codegen("sql-ddl", &root_name, &code)
            }
            "kotlin" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_kotlin_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from(
                    "import kotlinx.serialization.SerialName\nimport kotlinx.serialization.Serializable\nimport kotlinx.serialization.json.JsonElement\n\n",
                );
                if !is_root_obj {
                    code.push_str(&format!("typealias {root_name} = {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("kotlin", &root_name, &code)
            }
            "java" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_java_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from(
                    "import com.fasterxml.jackson.annotation.JsonProperty;\nimport java.util.List;\n\n",
                );
                if !is_root_obj {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("java", &root_name, &code)
            }
            "csharp" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_csharp_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from(
                    "using System.Collections.Generic;\nusing System.Text.Json.Serialization;\n\nnamespace Models;\n\n",
                );
                if !is_root_obj {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("csharp", &root_name, &code)
            }
            "graphql" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_graphql_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::new();
                if !is_root_obj {
                    code.push_str(&format!("# Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("graphql", &root_name, &code)
            }
            "protobuf" => {
                let mut defs = Vec::new();
                let root_ty =
                    emit_proto_types(&inferred, &root_name, &mut names, &mut defs, cancel)?;
                let mut code = String::from("syntax = \"proto3\";\n\npackage models;\n\n");
                if !is_root_obj {
                    code.push_str(&format!("// Root type: {root_ty}\n\n"));
                }
                for def in defs.iter().rev() {
                    code.push_str(def);
                    code.push('\n');
                }
                finish_codegen("protobuf", &root_name, &code)
            }
            other => Err(ToolError::InvalidOption {
                key: "target".to_owned(),
                reason: format!("unsupported codegen target `{other}`"),
            }),
        }
    }
}

fn finish_codegen(target: &str, root_name: &str, code: &str) -> ToolResult<ToolOutput> {
    let trimmed = code.trim_end().to_owned();
    let structured = json!({ "target": target, "root": root_name, "code": trimmed });
    Ok(ToolOutput::with_structured(trimmed, structured))
}

#[derive(Debug, Clone)]
enum StringSample {
    Single(String),
    Mixed { max_len: usize },
}

#[derive(Debug, Clone)]
enum InferredType {
    Any,
    Null,
    Bool,
    Int,
    Uint,
    Float,
    String {
        sample: StringSample,
    },
    Array {
        item: Box<InferredType>,
        nullable_item: bool,
    },
    Object(Vec<InferredField>),
}

#[derive(Debug, Clone)]
struct InferredField {
    name: String,
    ty: InferredType,
    optional: bool,
}

#[derive(Default)]
struct NameRegistry {
    used: HashSet<String>,
}

impl NameRegistry {
    fn alloc(&mut self, hint: &str) -> String {
        let base = to_pascal_case(hint);
        if self.used.insert(base.clone()) {
            return base;
        }
        let mut n = 2usize;
        loop {
            let candidate = format!("{base}{n}");
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
            n += 1;
        }
    }
}

fn infer_type(
    val: &Value,
    cancel: &CancellationToken,
    steps: &mut usize,
) -> ToolResult<InferredType> {
    *steps += 1;
    if (*steps).is_multiple_of(1024) {
        cancel.check()?;
    }
    Ok(match val {
        Value::Null => InferredType::Null,
        Value::Bool(_) => InferredType::Bool,
        Value::Number(n) => {
            if n.is_i64() {
                InferredType::Int
            } else if n.is_u64() {
                InferredType::Uint
            } else {
                InferredType::Float
            }
        }
        Value::String(s) => InferredType::String {
            sample: StringSample::Single(s.clone()),
        },
        Value::Array(items) => {
            if items.is_empty() {
                InferredType::Array {
                    item: Box::new(InferredType::Any),
                    nullable_item: false,
                }
            } else {
                let mut nullable_item = false;
                let mut acc: Option<InferredType> = None;
                for item in items {
                    if item.is_null() {
                        nullable_item = true;
                        continue;
                    }
                    let inferred = infer_type(item, cancel, steps)?;
                    acc = Some(match acc {
                        None => inferred,
                        Some(prev) => merge_types(prev, inferred, cancel, steps)?,
                    });
                }
                match acc {
                    Some(merged) => InferredType::Array {
                        item: Box::new(merged),
                        nullable_item,
                    },
                    None => InferredType::Array {
                        item: Box::new(InferredType::Null),
                        nullable_item: false,
                    },
                }
            }
        }
        Value::Object(map) => {
            let mut fields = Vec::with_capacity(map.len());
            for (k, v) in map {
                let ty = infer_type(v, cancel, steps)?;
                fields.push(InferredField {
                    name: k.clone(),
                    optional: matches!(ty, InferredType::Null),
                    ty,
                });
            }
            InferredType::Object(fields)
        }
    })
}

fn merge_string_samples(a: StringSample, b: StringSample) -> StringSample {
    match (a, b) {
        (StringSample::Single(sa), StringSample::Single(sb)) => {
            let a_dt = chrono::DateTime::parse_from_rfc3339(&sa).is_ok();
            let b_dt = chrono::DateTime::parse_from_rfc3339(&sb).is_ok();
            let a_uuid = uuid::Uuid::parse_str(&sa).is_ok();
            let b_uuid = uuid::Uuid::parse_str(&sb).is_ok();
            if (a_dt && b_dt) || (a_uuid && b_uuid) {
                StringSample::Single(sa)
            } else if a_dt || b_dt || a_uuid || b_uuid {
                StringSample::Mixed {
                    max_len: sa.len().max(sb.len()),
                }
            } else if sa.len() >= sb.len() {
                StringSample::Single(sa)
            } else {
                StringSample::Single(sb)
            }
        }
        (StringSample::Mixed { max_len }, StringSample::Single(s))
        | (StringSample::Single(s), StringSample::Mixed { max_len }) => StringSample::Mixed {
            max_len: max_len.max(s.len()),
        },
        (StringSample::Mixed { max_len: a_len }, StringSample::Mixed { max_len: b_len }) => {
            StringSample::Mixed {
                max_len: a_len.max(b_len),
            }
        }
    }
}

fn merge_types(
    a: InferredType,
    b: InferredType,
    cancel: &CancellationToken,
    steps: &mut usize,
) -> ToolResult<InferredType> {
    *steps += 1;
    if (*steps).is_multiple_of(1024) {
        cancel.check()?;
    }
    Ok(match (a, b) {
        (InferredType::Any, _) | (_, InferredType::Any) => InferredType::Any,
        (InferredType::Null, other) | (other, InferredType::Null) => other,
        (InferredType::Bool, InferredType::Bool) => InferredType::Bool,
        (InferredType::Int, InferredType::Int) => InferredType::Int,
        (InferredType::Uint, InferredType::Uint) => InferredType::Uint,
        (InferredType::Int, InferredType::Uint)
        | (InferredType::Uint, InferredType::Int)
        | (InferredType::Int, InferredType::Float)
        | (InferredType::Float, InferredType::Int)
        | (InferredType::Uint, InferredType::Float)
        | (InferredType::Float, InferredType::Uint)
        | (InferredType::Float, InferredType::Float) => InferredType::Float,
        (InferredType::String { sample: sa }, InferredType::String { sample: sb }) => {
            InferredType::String {
                sample: merge_string_samples(sa, sb),
            }
        }
        (
            InferredType::Array {
                item: ia,
                nullable_item: na,
            },
            InferredType::Array {
                item: ib,
                nullable_item: nb,
            },
        ) => InferredType::Array {
            item: Box::new(merge_types(*ia, *ib, cancel, steps)?),
            nullable_item: na || nb,
        },
        (InferredType::Object(fa), InferredType::Object(fb)) => {
            let mut order: Vec<String> = Vec::with_capacity(fa.len() + fb.len());
            let mut map_a: BTreeMap<String, InferredField> = BTreeMap::new();
            for f in fa {
                order.push(f.name.clone());
                map_a.insert(f.name.clone(), f);
            }
            let mut map_b: BTreeMap<String, InferredField> = BTreeMap::new();
            for f in fb {
                if !map_a.contains_key(&f.name) {
                    order.push(f.name.clone());
                }
                map_b.insert(f.name.clone(), f);
            }
            let mut merged = Vec::with_capacity(order.len());
            for name in order {
                match (map_a.remove(&name), map_b.remove(&name)) {
                    (Some(a_field), Some(b_field)) => {
                        let optional = a_field.optional || b_field.optional;
                        let ty = merge_types(a_field.ty, b_field.ty, cancel, steps)?;
                        merged.push(InferredField { name, ty, optional });
                    }
                    (Some(mut only), None) | (None, Some(mut only)) => {
                        only.optional = true;
                        merged.push(only);
                    }
                    (None, None) => {}
                }
            }
            InferredType::Object(merged)
        }
        _ => InferredType::Any,
    })
}

fn emit_json_schema(ty: &InferredType, cancel: &CancellationToken) -> ToolResult<Value> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => json!({}),
        InferredType::Null => json!({ "type": "null" }),
        InferredType::Bool => json!({ "type": "boolean" }),
        InferredType::Int | InferredType::Uint => json!({ "type": "integer" }),
        InferredType::Float => json!({ "type": "number" }),
        InferredType::String { .. } => json!({ "type": "string" }),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let mut item_schema = emit_json_schema(item, cancel)?;
            if *nullable_item {
                if let Some(t) = item_schema
                    .get("type")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                {
                    if t != "null" {
                        item_schema["type"] = json!([t, "null"]);
                    }
                }
            }
            json!({
                "type": "array",
                "items": item_schema,
            })
        }
        InferredType::Object(fields) => {
            let mut props = Map::new();
            let mut required = Vec::new();
            for (idx, field) in fields.iter().enumerate() {
                if idx.is_multiple_of(256) {
                    cancel.check()?;
                }
                props.insert(field.name.clone(), emit_json_schema(&field.ty, cancel)?);
                if !field.optional {
                    required.push(Value::String(field.name.clone()));
                }
            }
            json!({
                "type": "object",
                "properties": props,
                "required": required,
            })
        }
    })
}

fn emit_rust_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "serde_json::Value".to_owned(),
        InferredType::Null => "Option<serde_json::Value>".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int => "i64".to_owned(),
        InferredType::Uint => "u64".to_owned(),
        InferredType::Float => "f64".to_owned(),
        InferredType::String { .. } => "String".to_owned(),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_rust_types(item, &item_hint, names, defs, cancel)?;
            if *nullable_item && !inner.starts_with("Option<") {
                format!("Vec<Option<{inner}>>")
            } else {
                format!("Vec<{inner}>")
            }
        }
        InferredType::Object(fields) => {
            let struct_name = names.alloc(hint_name);
            emit_rust_struct(&struct_name, fields, names, defs, cancel)?;
            struct_name
        }
    })
}

fn emit_rust_struct(
    struct_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!(
        "#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct {struct_name} {{\n"
    );
    let mut used_idents: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{struct_name}{}", to_pascal_case(&field.name));
        let mut field_ty = emit_rust_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional && !field_ty.starts_with("Option<") {
            field_ty = format!("Option<{field_ty}>");
        }
        let (mut ident, mut needs_rename) = sanitize_rust_field(&field.name);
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
            let escaped_key = escape_rust_string(&field.name);
            body.push_str(&format!("    #[serde(rename = \"{escaped_key}\")]\n"));
        }
        if field.optional {
            body.push_str("    #[serde(default)]\n");
        }
        body.push_str(&format!("    pub {ident}: {field_ty},\n"));
    }
    body.push_str("}\n");
    defs.push(body);
    Ok(())
}

fn emit_ts_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "unknown".to_owned(),
        InferredType::Null => "unknown | null".to_owned(),
        InferredType::Bool => "boolean".to_owned(),
        InferredType::Int | InferredType::Uint | InferredType::Float => "number".to_owned(),
        InferredType::String { .. } => "string".to_owned(),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_ts_types(item, &item_hint, names, defs, cancel)?;
            if *nullable_item && !inner.contains("null") {
                format!("({inner} | null)[]")
            } else {
                format!("{inner}[]")
            }
        }
        InferredType::Object(fields) => {
            let iface_name = names.alloc(hint_name);
            emit_ts_interface(&iface_name, fields, names, defs, cancel)?;
            iface_name
        }
    })
}

fn emit_ts_interface(
    iface_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("export interface {iface_name} {{\n");
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{iface_name}{}", to_pascal_case(&field.name));
        let field_ty = emit_ts_types(&field.ty, &child_hint, names, defs, cancel)?;
        let prop = format_ts_prop_name(&field.name);
        let opt_mark = if field.optional && !matches!(field.ty, InferredType::Null) {
            "?"
        } else {
            ""
        };
        body.push_str(&format!("  {prop}{opt_mark}: {field_ty};\n"));
    }
    body.push_str("}\n");
    defs.push(body);
    Ok(())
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

fn emit_go_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any | InferredType::Null => "any".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int | InferredType::Uint => "int64".to_owned(),
        InferredType::Float => "float64".to_owned(),
        InferredType::String { .. } => "string".to_owned(),
        InferredType::Array { item, .. } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_go_types(item, &item_hint, names, defs, cancel)?;
            format!("[]{inner}")
        }
        InferredType::Object(fields) => {
            let struct_name = names.alloc(hint_name);
            emit_go_struct(&struct_name, fields, names, defs, cancel)?;
            struct_name
        }
    })
}

fn emit_go_struct(
    struct_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("type {struct_name} struct {{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{struct_name}{}", to_pascal_case(&field.name));
        let mut field_ty = emit_go_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional
            && field_ty != "any"
            && !field_ty.starts_with('*')
            && !field_ty.starts_with("[]")
        {
            field_ty = format!("*{field_ty}");
        }
        let mut go_name = to_pascal_case(&field.name);
        if !used.insert(go_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{go_name}{n}")) {
                n += 1;
            }
            go_name = format!("{go_name}{n}");
        }
        let omitempty = if field.optional { ",omitempty" } else { "" };
        let escaped = escape_rust_string(&field.name);
        body.push_str(&format!(
            "\t{go_name} {field_ty} `json:\"{escaped}{omitempty}\"`\n"
        ));
    }
    body.push_str("}\n");
    defs.push(body);
    Ok(())
}

fn emit_pydantic_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "Any".to_owned(),
        InferredType::Null => "Optional[Any]".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int | InferredType::Uint => "int".to_owned(),
        InferredType::Float => "float".to_owned(),
        InferredType::String { .. } => "str".to_owned(),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_pydantic_types(item, &item_hint, names, defs, cancel)?;
            if *nullable_item && !inner.starts_with("Optional[") {
                format!("List[Optional[{inner}]]")
            } else {
                format!("List[{inner}]")
            }
        }
        InferredType::Object(fields) => {
            let cls_name = names.alloc(hint_name);
            emit_pydantic_class(&cls_name, fields, names, defs, cancel)?;
            cls_name
        }
    })
}

fn emit_pydantic_class(
    cls_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("class {cls_name}(BaseModel):\n");
    if fields.is_empty() {
        body.push_str("    pass\n");
        defs.push(body);
        return Ok(());
    }
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{cls_name}{}", to_pascal_case(&field.name));
        let mut field_ty = emit_pydantic_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional && !field_ty.starts_with("Optional[") {
            field_ty = format!("Optional[{field_ty}]");
        }
        let mut py_name = to_snake_ident(&field.name);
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
        let needs_alias = py_name != field.name;
        let escaped = escape_rust_string(&field.name);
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
    Ok(())
}

fn emit_zod_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "z.unknown()".to_owned(),
        InferredType::Null => "z.null()".to_owned(),
        InferredType::Bool => "z.boolean()".to_owned(),
        InferredType::Int | InferredType::Uint => "z.number().int()".to_owned(),
        InferredType::Float => "z.number()".to_owned(),
        InferredType::String { .. } => "z.string()".to_owned(),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_zod_types(item, &item_hint, names, defs, cancel)?;
            if *nullable_item && inner != "z.null()" {
                format!("z.array({inner}.nullable())")
            } else {
                format!("z.array({inner})")
            }
        }
        InferredType::Object(fields) => {
            let schema_base = names.alloc(hint_name);
            emit_zod_object(&schema_base, fields, names, defs, cancel)?;
            format!("{schema_base}Schema")
        }
    })
}

fn emit_zod_object(
    base_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("export const {base_name}Schema = z.object({{\n");
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{base_name}{}", to_pascal_case(&field.name));
        let mut field_expr = emit_zod_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional && field_expr != "z.null()" {
            field_expr.push_str(".nullable().optional()");
        }
        let prop = format_ts_prop_name(&field.name);
        body.push_str(&format!("  {prop}: {field_expr},\n"));
    }
    body.push_str("});\n");
    defs.push(body);
    Ok(())
}

fn emit_sql_ddl(
    ty: &InferredType,
    root_name: &str,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    let table = to_snake_ident(root_name);
    let fields_opt: Option<&[InferredField]> = match ty {
        InferredType::Object(fields) => Some(fields.as_slice()),
        InferredType::Array { item, .. } => match item.as_ref() {
            InferredType::Object(fields) => Some(fields.as_slice()),
            _ => None,
        },
        _ => None,
    };
    let Some(fields) = fields_opt else {
        let col_ty = sql_column_type(ty);
        return Ok(format!(
            "CREATE TABLE {table} (\n    id BIGINT PRIMARY KEY,\n    value {col_ty}\n);\n"
        ));
    };

    let mut out = format!("CREATE TABLE {table} (\n");
    let has_id = fields.iter().any(|f| f.name.eq_ignore_ascii_case("id"));
    let mut cols: Vec<String> = Vec::new();
    if !has_id {
        cols.push("    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY".to_owned());
    }
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let col_name = to_snake_ident(&field.name);
        let col_ty = sql_column_type(&field.ty);
        let null_clause = if field.optional { "" } else { " NOT NULL" };
        let pk_clause = if field.name.eq_ignore_ascii_case("id") {
            " PRIMARY KEY"
        } else {
            ""
        };
        cols.push(format!("    {col_name} {col_ty}{null_clause}{pk_clause}"));
    }
    out.push_str(&cols.join(",\n"));
    out.push_str("\n);\n");
    Ok(out)
}

fn sql_column_type(ty: &InferredType) -> &'static str {
    match ty {
        InferredType::Any | InferredType::Null => "TEXT",
        InferredType::Bool => "BOOLEAN",
        InferredType::Int | InferredType::Uint => "BIGINT",
        InferredType::Float => "DOUBLE PRECISION",
        InferredType::String { sample } => match sample {
            StringSample::Single(s) if chrono::DateTime::parse_from_rfc3339(s).is_ok() => {
                "TIMESTAMPTZ"
            }
            StringSample::Single(s) if uuid::Uuid::parse_str(s).is_ok() => "UUID",
            StringSample::Single(s) if s.len() <= 255 => "VARCHAR(255)",
            StringSample::Mixed { max_len } if *max_len <= 255 => "VARCHAR(255)",
            _ => "TEXT",
        },
        InferredType::Array { .. } | InferredType::Object(_) => "JSONB",
    }
}

fn emit_kotlin_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "JsonElement".to_owned(),
        InferredType::Null => "JsonElement?".to_owned(),
        InferredType::Bool => "Boolean".to_owned(),
        InferredType::Int | InferredType::Uint => "Long".to_owned(),
        InferredType::Float => "Double".to_owned(),
        InferredType::String { .. } => "String".to_owned(),
        InferredType::Array {
            item,
            nullable_item,
        } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_kotlin_types(item, &item_hint, names, defs, cancel)?;
            if *nullable_item && !inner.ends_with('?') {
                format!("List<{inner}?>")
            } else {
                format!("List<{inner}>")
            }
        }
        InferredType::Object(fields) => {
            let cls_name = names.alloc(hint_name);
            emit_kotlin_class(&cls_name, fields, names, defs, cancel)?;
            cls_name
        }
    })
}

fn emit_kotlin_class(
    cls_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("@Serializable\ndata class {cls_name}(\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{cls_name}{}", to_pascal_case(&field.name));
        let mut field_ty = emit_kotlin_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional && !field_ty.ends_with('?') {
            field_ty.push('?');
        }
        let mut kt_name = to_camel_ident(&field.name);
        if !used.insert(kt_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{kt_name}{n}")) {
                n += 1;
            }
            kt_name = format!("{kt_name}{n}");
        }
        if kt_name != field.name {
            let escaped = escape_rust_string(&field.name);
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
    Ok(())
}

fn emit_java_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any | InferredType::Null => "Object".to_owned(),
        InferredType::Bool => "Boolean".to_owned(),
        InferredType::Int | InferredType::Uint => "Long".to_owned(),
        InferredType::Float => "Double".to_owned(),
        InferredType::String { .. } => "String".to_owned(),
        InferredType::Array { item, .. } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_java_types(item, &item_hint, names, defs, cancel)?;
            format!("List<{inner}>")
        }
        InferredType::Object(fields) => {
            let cls_name = names.alloc(hint_name);
            emit_java_record(&cls_name, fields, names, defs, cancel)?;
            cls_name
        }
    })
}

fn emit_java_record(
    cls_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("public record {cls_name}(\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{cls_name}{}", to_pascal_case(&field.name));
        let field_ty = emit_java_types(&field.ty, &child_hint, names, defs, cancel)?;
        let mut java_name = to_camel_ident(&field.name);
        if !used.insert(java_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{java_name}{n}")) {
                n += 1;
            }
            java_name = format!("{java_name}{n}");
        }
        if java_name != field.name {
            let escaped = escape_rust_string(&field.name);
            body.push_str(&format!("    @JsonProperty(\"{escaped}\")\n"));
        }
        let comma = if idx + 1 < fields.len() { "," } else { "" };
        body.push_str(&format!("    {field_ty} {java_name}{comma}\n"));
    }
    body.push_str(") {}\n");
    defs.push(body);
    Ok(())
}

fn emit_csharp_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any => "object".to_owned(),
        InferredType::Null => "object?".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int | InferredType::Uint => "long".to_owned(),
        InferredType::Float => "double".to_owned(),
        InferredType::String { .. } => "string".to_owned(),
        InferredType::Array { item, .. } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_csharp_types(item, &item_hint, names, defs, cancel)?;
            format!("List<{inner}>")
        }
        InferredType::Object(fields) => {
            let cls_name = names.alloc(hint_name);
            emit_csharp_record(&cls_name, fields, names, defs, cancel)?;
            cls_name
        }
    })
}

fn emit_csharp_record(
    cls_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("public sealed record {cls_name}\n{{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{cls_name}{}", to_pascal_case(&field.name));
        let mut field_ty = emit_csharp_types(&field.ty, &child_hint, names, defs, cancel)?;
        if field.optional && !field_ty.ends_with('?') {
            field_ty.push('?');
        }
        let mut prop_name = to_pascal_case(&field.name);
        if !used.insert(prop_name.clone()) {
            let mut n = 2;
            while !used.insert(format!("{prop_name}{n}")) {
                n += 1;
            }
            prop_name = format!("{prop_name}{n}");
        }
        let escaped = escape_rust_string(&field.name);
        body.push_str(&format!("    [JsonPropertyName(\"{escaped}\")]\n"));
        let req = if field.optional { "" } else { "required " };
        body.push_str(&format!(
            "    public {req}{field_ty} {prop_name} {{ get; init; }}\n"
        ));
    }
    body.push_str("}\n");
    defs.push(body);
    Ok(())
}

fn emit_graphql_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any | InferredType::Null | InferredType::String { .. } => "String".to_owned(),
        InferredType::Bool => "Boolean".to_owned(),
        InferredType::Int | InferredType::Uint => "Int".to_owned(),
        InferredType::Float => "Float".to_owned(),
        InferredType::Array { item, .. } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_graphql_types(item, &item_hint, names, defs, cancel)?;
            format!("[{inner}!]")
        }
        InferredType::Object(fields) => {
            let type_name = names.alloc(hint_name);
            emit_graphql_object(&type_name, fields, names, defs, cancel)?;
            type_name
        }
    })
}

fn emit_graphql_object(
    type_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("type {type_name} {{\n");
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{type_name}{}", to_pascal_case(&field.name));
        let field_ty = emit_graphql_types(&field.ty, &child_hint, names, defs, cancel)?;
        let bang = if field.optional { "" } else { "!" };
        let gql_name = to_camel_ident(&field.name);
        body.push_str(&format!("  {gql_name}: {field_ty}{bang}\n"));
    }
    body.push_str("}\n");
    defs.push(body);
    Ok(())
}

fn emit_proto_types(
    ty: &InferredType,
    hint_name: &str,
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    cancel.check()?;
    Ok(match ty {
        InferredType::Any | InferredType::Null | InferredType::String { .. } => "string".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int | InferredType::Uint => "int64".to_owned(),
        InferredType::Float => "double".to_owned(),
        InferredType::Array { item, .. } => {
            let singular = hint_name.strip_suffix('s').unwrap_or(hint_name);
            let item_hint = format!("{}Item", to_pascal_case(singular));
            let inner = emit_proto_types(item, &item_hint, names, defs, cancel)?;
            let inner_clean = inner.strip_prefix("repeated ").unwrap_or(&inner);
            format!("repeated {inner_clean}")
        }
        InferredType::Object(fields) => {
            let msg_name = names.alloc(hint_name);
            emit_proto_message(&msg_name, fields, names, defs, cancel)?;
            msg_name
        }
    })
}

fn emit_proto_message(
    msg_name: &str,
    fields: &[InferredField],
    names: &mut NameRegistry,
    defs: &mut Vec<String>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut body = format!("message {msg_name} {{\n");
    let mut used: HashSet<String> = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx.is_multiple_of(256) {
            cancel.check()?;
        }
        let child_hint = format!("{msg_name}{}", to_pascal_case(&field.name));
        let field_ty = emit_proto_types(&field.ty, &child_hint, names, defs, cancel)?;
        let mut snake = to_snake_ident(&field.name);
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
    Ok(())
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
