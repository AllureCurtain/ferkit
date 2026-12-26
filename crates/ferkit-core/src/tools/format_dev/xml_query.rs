//! Offline namespace-aware XPath query engine for XML documents.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde_json::json;
use xmloom::xdm::item::{Item, Seq};
use xmloom::xml::parser::parse_str;
use xmloom::xml::serialize::{serialize, SerParams};
use xmloom::xml::tree::{NodeKind, NodeRef};
use xmloom::xpath::eval::{string_value, Ctx, DynEnv, ResourceResolver};
use xmloom::xpath::parser::StaticContext;
use xmloom::xpath::XPath;

// A resolver must explicitly reject collections as well as disabling file access.
struct Offline;
impl ResourceResolver for Offline {
    fn resolve_collection(&self, _: Option<&str>) -> Option<xmloom::XResult<Seq>> {
        Some(Err(xmloom::XError::new(
            "FODC0002",
            "External collections are disabled",
        )))
    }
}

fn node_path(node: &NodeRef) -> String {
    let mut steps = Vec::new();
    let mut current = Some(node.clone());
    while let Some(n) = current {
        let name = n.name().map(|q| q.lexical()).unwrap_or_else(|| {
            match n.kind() {
                NodeKind::Comment => "comment()",
                _ => "text()",
            }
            .into()
        });
        match n.kind() {
            NodeKind::Document => break,
            NodeKind::Attribute => steps.push(format!("/@{name}")),
            _ => {
                let siblings = std::iter::successors(n.prev_sibling(), |s| s.prev_sibling());
                let pos = 1 + siblings
                    .filter(|s| s.kind() == n.kind() && s.name() == n.name())
                    .count();
                steps.push(format!("/{name}[{pos}]"));
            }
        }
        current = n.parent();
    }
    steps.reverse();
    steps.concat()
}

/// Tool for evaluating namespace-aware XPath queries against XML documents.
pub struct XmlQueryTool;

impl Tool for XmlQueryTool {
    fn id(&self) -> &'static str {
        "xml-query"
    }
    fn name(&self) -> &'static str {
        "XPath Query"
    }
    fn summary(&self) -> &'static str {
        "Query XML elements, attributes and values with namespace-aware XPath"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["xml", "xpath", "namespace", "predicate", "attribute"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "xpath",
                "XPath Expression",
                "XPath expression against the document node",
                "/*/*",
            )
            .as_wide(),
            OptionSpec::text_opt(
                "namespaces",
                "Namespaces",
                "JSON map of namespace prefixes to URIs",
                "{}",
            )
            .as_wide(),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Node string values, XML fragments or JSON",
                vec!["text", "xml", "json"],
                "text",
            ),
            OptionSpec::int_opt(
                "limit",
                "Row Limit",
                "Maximum number of items to return",
                1000,
                Some(1),
                Some(10000),
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("<r><item>7</item><item>9</item></r>"))
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (
            Some("xml"),
            match o.get_str("output", "") {
                "xml" => Some("xml"),
                "json" => Some("json"),
                _ => None,
            },
        )
    }
    fn is_deterministic(&self) -> bool {
        false
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_borrow_text()?;
        if text.contains("<!DOCTYPE") || text.contains("<!ENTITY") {
            return Err(invalid("External entities and DTDs are disabled"));
        }
        let xpath = options.get_str("xpath", "/*/*");
        if xpath.len() > 8192 {
            return Err(invalid("XPath exceeds 8192 bytes"));
        }
        let namespaces: std::collections::BTreeMap<String, String> =
            serde_json::from_str(options.get_str("namespaces", "{}")).map_err(invalid)?;
        let mut context = StaticContext::default();
        context.namespaces.extend(namespaces);
        let doc = parse_str(&text).map_err(invalid)?;
        let query = XPath::compile(xpath, &context).map_err(invalid)?;
        let env = DynEnv {
            allow_file_access: false,
            resolver: Box::new(Offline),
            ..Default::default()
        };
        env.namespaces.replace(context.namespaces);
        cancel.check()?;
        let mut ctx = Ctx::new(std::rc::Rc::new(env));
        let result = query
            .evaluate(&mut ctx, Some(Item::Node(doc.root())))
            .map_err(invalid)?;
        let xml_params = SerParams {
            omit_xml_declaration: true,
            method_explicit: true,
            ..Default::default()
        };
        let output = options.get_str("output", "text");
        let limit = options.get_i64("limit", 1000).clamp(1, 10000) as usize;
        let mut values = Vec::new();
        let mut paths = Vec::new();
        let mut truncated = false;
        let mut bytes = 0;
        for item in result.iter() {
            cancel.check()?;
            if values.len() == limit {
                truncated = true;
                break;
            }
            let path = match item {
                Item::Node(n) => node_path(n),
                _ => String::new(),
            };
            let value = if output == "xml"
                && matches!(item,Item::Node(n) if matches!(n.kind(),NodeKind::Element | NodeKind::Document))
            {
                serialize(std::slice::from_ref(item), &xml_params).map_err(invalid)?
            } else {
                string_value(item).map_err(invalid)?.to_string()
            };
            bytes += value.len() + path.len();
            if bytes > 16 * 1024 * 1024 {
                return Err(invalid("XPath result exceeds 16 MiB"));
            }
            paths.push(path);
            values.push(value);
        }
        let report = if output == "json" {
            serde_json::to_string_pretty(&values).map_err(invalid)?
        } else {
            values.join("\n")
        };
        Ok(ToolOutput::with_structured(
            report,
            json!({"count":values.len(),"values":values,"paths":paths,"truncated":truncated}),
        ))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
