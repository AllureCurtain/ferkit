//! Database & Broker Connection URI parser, builder & CLI command synthesizer (`db-conn-str`).

use serde_json::{json, Map, Value};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses PostgreSQL, MySQL, Redis, MongoDB, ClickHouse, AMQP, SQLite, or JDBC connection
/// strings into structured fields + ready-to-run CLI commands, or builds a URL-encoded URI from JSON.
pub struct DbConnStrTool;

impl Tool for DbConnStrTool {
    fn id(&self) -> &'static str {
        "db-conn-str"
    }

    fn name(&self) -> &'static str {
        "Database URI Parser & Builder"
    }

    fn summary(&self) -> &'static str {
        "Parse Postgres/MySQL/Redis/Mongo/AMQP/JDBC connection strings or build safe URIs from JSON"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["dsn", "db-uri", "jdbc"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "database",
            "dsn",
            "postgres",
            "mysql",
            "redis",
            "mongodb",
            "amqp",
            "jdbc",
            "connection",
            "uri",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim().to_ascii_lowercase();
        for p in [
            "postgres://",
            "postgresql://",
            "mysql://",
            "mariadb://",
            "redis://",
            "rediss://",
            "mongodb://",
            "mongodb+srv://",
            "amqp://",
            "amqps://",
            "clickhouse://",
            "jdbc:",
        ] {
            if s.starts_with(p) {
                return Confidence::new(0.95);
            }
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Auto-detect URI vs JSON, parse URI into components, or build URI from JSON",
                vec!["auto", "parse", "build"],
                "auto",
            ),
            OptionSpec::bool_opt(
                "mask_password",
                "Mask Password",
                "Mask embedded database password in parsed output",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("postgresql://ferkit_admin:s3cr3tPass@db-primary.internal:5432/ferkit_prod?sslmode=require&connect_timeout=10"))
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

        let mode = options.get_str("mode", "auto");
        let mask_password = options.get_bool("mask_password", true);

        let effective = if mode == "auto" {
            if trimmed.starts_with('{') {
                "build"
            } else {
                "parse"
            }
        } else {
            mode
        };

        match effective {
            "parse" => parse_db_uri(trimmed, mask_password),
            "build" => build_db_uri(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "postgres" | "postgresql" => Some(5432),
        "mysql" | "mariadb" => Some(3306),
        "redis" | "rediss" => Some(6379),
        "mongodb" | "mongodb+srv" => Some(27017),
        "amqp" => Some(5672),
        "amqps" => Some(5671),
        "clickhouse" => Some(8123),
        "sqlserver" | "mssql" => Some(1433),
        _ => None,
    }
}

fn parse_db_uri(raw: &str, mask_password: bool) -> ToolResult<ToolOutput> {
    let is_jdbc = raw.starts_with("jdbc:");
    let normalized = raw.strip_prefix("jdbc:").unwrap_or(raw);
    let url = Url::parse(normalized)
        .map_err(|e| ToolError::InvalidInput(format!("invalid database URI: {e}")))?;

    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str().map(str::to_owned);
    let port = url.port().or_else(|| default_port(&scheme));
    let username = if url.username().is_empty() {
        None
    } else {
        Some(
            urlencoding::decode(url.username())
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| url.username().to_owned()),
        )
    };
    let password_raw = url.password().map(|p| {
        urlencoding::decode(p)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| p.to_owned())
    });
    let password_display = password_raw.as_ref().map(|p| {
        if mask_password {
            "*".repeat(p.len().clamp(4, 12))
        } else {
            p.clone()
        }
    });
    let database = url
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let mut params = Map::new();
    for (k, v) in url.query_pairs() {
        params.insert(k.into_owned(), Value::String(v.into_owned()));
    }

    let tls = matches!(scheme.as_str(), "rediss" | "amqps" | "mongodb+srv")
        || params
            .get("sslmode")
            .and_then(Value::as_str)
            .is_some_and(|v| v != "disable")
        || params
            .get("tls")
            .and_then(Value::as_str)
            .is_some_and(|v| v == "true" || v == "1")
        || params
            .get("ssl")
            .and_then(Value::as_str)
            .is_some_and(|v| v == "true" || v == "1");

    let h = host.as_deref().unwrap_or("localhost");
    let p = port.unwrap_or(0);
    let u = username.as_deref().unwrap_or("user");
    let db = database.as_deref().unwrap_or("");

    let cli_example = match scheme.as_str() {
        "postgres" | "postgresql" => format!("psql -h {h} -p {p} -U {u} -d {db}"),
        "mysql" | "mariadb" => format!("mysql -h {h} -P {p} -u {u} -p {db}"),
        "redis" | "rediss" => {
            let tls_flag = if tls { " --tls" } else { "" };
            format!("redis-cli -h {h} -p {p}{tls_flag}")
        }
        "mongodb" | "mongodb+srv" => format!("mongosh \"{scheme}://{h}/{db}\""),
        "clickhouse" => {
            format!("clickhouse-client --host {h} --port {p} --user {u} --database {db}")
        }
        _ => String::new(),
    };

    let jdbc_url = match scheme.as_str() {
        "postgres" | "postgresql" => Some(format!("jdbc:postgresql://{h}:{p}/{db}")),
        "mysql" | "mariadb" => Some(format!("jdbc:{scheme}://{h}:{p}/{db}")),
        _ => None,
    };

    let payload = json!({
        "engine": scheme,
        "jdbc_input": is_jdbc,
        "host": host,
        "port": port,
        "username": username,
        "password": password_display,
        "database": database,
        "tls_enabled": tls,
        "parameters": params,
        "cli_command": cli_example,
        "jdbc_url": jdbc_url,
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn build_db_uri(raw: &str) -> ToolResult<ToolOutput> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| ToolError::InvalidInput(format!("invalid JSON for URI builder: {e}")))?;
    let obj = val.as_object().ok_or_else(|| {
        ToolError::InvalidInput(
            "expected JSON object with keys like engine/scheme, host, port, username, password, database, parameters".into(),
        )
    })?;

    let scheme = obj
        .get("engine")
        .or_else(|| obj.get("scheme"))
        .and_then(Value::as_str)
        .unwrap_or("postgresql");
    let host = obj
        .get("host")
        .and_then(Value::as_str)
        .unwrap_or("localhost");
    let port = obj
        .get("port")
        .and_then(Value::as_u64)
        .map(|p| p as u16)
        .or_else(|| default_port(scheme));
    let user = obj
        .get("username")
        .or_else(|| obj.get("user"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let pass = obj.get("password").and_then(Value::as_str).unwrap_or("");
    let db = obj
        .get("database")
        .or_else(|| obj.get("db"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let mut uri = format!("{scheme}://");
    if !user.is_empty() {
        uri.push_str(&urlencoding::encode(user));
        if !pass.is_empty() {
            uri.push(':');
            uri.push_str(&urlencoding::encode(pass));
        }
        uri.push('@');
    }
    uri.push_str(host);
    if let Some(p) = port {
        uri.push_str(&format!(":{p}"));
    }
    if !db.is_empty() {
        uri.push('/');
        uri.push_str(&urlencoding::encode(db));
    }

    if let Some(params) = obj.get("parameters").and_then(Value::as_object) {
        if !params.is_empty() {
            let qs: Vec<String> = params
                .iter()
                .map(|(k, v)| {
                    let sv = match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    format!("{}={}", urlencoding::encode(k), urlencoding::encode(&sv))
                })
                .collect();
            uri.push('?');
            uri.push_str(&qs.join("&"));
        }
    }

    Ok(ToolOutput::with_structured(
        uri.clone(),
        json!({"uri": uri}),
    ))
}
