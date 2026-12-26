//! Offline SQL dialect transpiler between MySQL, PostgreSQL, and SQLite.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use sqlglot_rust::dialects::transform;
use sqlglot_rust::{generate_checked, parse_statements_with_comments, Dialect};

/// Tool for transpiling and re-parsing SQL statements across MySQL, PostgreSQL, and SQLite.
pub struct SqlTranspileTool;

impl Tool for SqlTranspileTool {
    fn id(&self) -> &'static str {
        "sql-transpile"
    }
    fn name(&self) -> &'static str {
        "SQL Dialect Converter"
    }
    fn summary(&self) -> &'static str {
        "Convert and reparse MySQL, PostgreSQL and SQLite statements"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["sql", "dialect", "postgres", "mysql", "sqlite", "transpile"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "from",
                "Source Dialect",
                "Input SQL dialect",
                vec!["mysql", "postgres", "sqlite"],
                "mysql",
            ),
            OptionSpec::select_opt(
                "to",
                "Target Dialect",
                "Output SQL dialect",
                vec!["mysql", "postgres", "sqlite"],
                "postgres",
            ),
            OptionSpec::bool_opt(
                "pretty",
                "Pretty Print",
                "Indent converted statements",
                false,
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("SELECT IFNULL(a, 0) FROM t LIMIT 5, 10"))
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (Some("sql"), Some("sql"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let source = input.try_borrow_text()?;
        let from = dialect(options.get_str("from", "mysql"))?;
        let to = dialect(options.get_str("to", "postgres"))?;
        let statements = parse_statements_with_comments(&source, from).map_err(invalid)?;
        if statements.is_empty() {
            return Err(invalid("Expected at least one SQL statement"));
        }
        let mut output = Vec::new();
        for (i, stmt) in statements.iter().enumerate() {
            cancel.check()?;
            let converted = transform(stmt, from, to);
            let sql = generate_checked(&converted, to, options.get_bool("pretty", false))
                .map_err(|e| invalid(format!("Statement {}: {e}", i + 1)))?;
            sqlglot_rust::parse_with_comments(&sql, to)
                .map_err(|e| invalid(format!("Target syntax error at statement {}: {e}", i + 1)))?;
            output.push(sql);
        }
        let mut text = output.join(";\n");
        if source.trim_end().ends_with(';') {
            text.push(';');
        }
        Ok(ToolOutput::with_structured(
            text,
            serde_json::json!({"count":output.len(),"statements":output,"from":options.get_str("from","mysql"),"to":options.get_str("to","postgres")}),
        ))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
fn dialect(s: &str) -> ToolResult<Dialect> {
    match s {
        "mysql" => Ok(Dialect::Mysql),
        "postgres" => Ok(Dialect::Postgres),
        "sqlite" => Ok(Dialect::Sqlite),
        _ => Err(invalid(format!("Unknown dialect {s}"))),
    }
}
