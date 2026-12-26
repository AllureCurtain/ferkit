//! cURL command tokenizer, parser, and built-in code generators.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Map, Value};

use super::generators;
use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses shell `curl` commands into structured JSON or JavaScript/TypeScript `fetch()` snippets.
pub struct CurlParseTool;

impl Tool for CurlParseTool {
    fn id(&self) -> &'static str {
        "curl-parse"
    }

    fn name(&self) -> &'static str {
        "cURL Parser & Codegen"
    }

    fn summary(&self) -> &'static str {
        "Parse cURL commands into JSON, TypeScript `fetch()`, Rust `reqwest`, Python `requests`, or Go `net/http`"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["curl", "curl2fetch", "curl2rust", "curl2py", "curl2go"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "curl", "http", "fetch", "reqwest", "requests", "python", "golang", "request",
            "headers", "api",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim_start();
        if s.starts_with("curl ")
            || s.starts_with("curl\t")
            || s.starts_with("curl \\\n")
            || s.starts_with("curl \\\r\n")
        {
            Confidence::new(0.96)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "target",
            "Output Format",
            "Emit JSON, TypeScript `fetch()`, Rust `reqwest`, Python `requests`, or Go `net/http`",
            vec![
                "json",
                "fetch",
                "reqwest",
                "python-requests",
                "go-http",
                "java-okhttp",
                "kotlin",
                "swift",
                "axios",
                "php",
                "csharp",
            ],
            "json",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let out_lang = match options.get_str("target", "json") {
            "fetch" | "axios" => Some("javascript"),
            "java-okhttp" => Some("java"),
            "kotlin" => Some("kotlin"),
            "csharp" => Some("csharp"),
            "php" => Some("php"),
            "swift" => Some("swift"),
            "reqwest" => Some("rust"),
            "python-requests" => Some("python"),
            "go-http" => Some("go"),
            _ => Some("json"),
        };
        (Some("bash"), out_lang)
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("curl -X POST https://api.ferkit.dev/v1/charge -H 'Authorization: Bearer sk_test_123' -H 'Content-Type: application/json' -d '{\"amount\":1999,\"currency\":\"USD\"}'"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let tokens = shell_split(&raw)?;
        if tokens.is_empty() {
            return Err(ToolError::InvalidInput("empty cURL command".to_owned()));
        }

        let mut idx = if tokens[0] == "curl" { 1 } else { 0 };
        let mut method: Option<String> = None;
        let mut url: Option<String> = None;
        let mut headers = Map::new();
        let mut body_parts: Vec<String> = Vec::new();
        let mut form_parts: Vec<String> = Vec::new();
        let mut insecure = false;
        let mut follow_redirects = false;
        let mut use_get_query = false;
        let mut end_of_flags = false;

        while idx < tokens.len() {
            let tok = tokens[idx].as_str();
            if end_of_flags {
                if url.is_none() {
                    url = Some(tok.to_owned());
                }
                idx += 1;
                continue;
            }
            if tok == "--" {
                end_of_flags = true;
                idx += 1;
                continue;
            }

            // Long options (`--flag` or `--flag=value`)
            if let Some(long_body) = tok.strip_prefix("--") {
                let (flag, inline_val) = match long_body.split_once('=') {
                    Some((k, v)) => (k, Some(v)),
                    None => (long_body, None),
                };
                let take_val = |idx: &mut usize| -> Option<String> {
                    if let Some(v) = inline_val {
                        *idx += 1;
                        Some(v.to_owned())
                    } else if *idx + 1 < tokens.len() {
                        let v = tokens[*idx + 1].clone();
                        *idx += 2;
                        Some(v)
                    } else {
                        *idx += 1;
                        None
                    }
                };

                match flag {
                    "request" => {
                        if let Some(v) = take_val(&mut idx) {
                            method = Some(v.to_ascii_uppercase());
                        }
                    }
                    "header" => {
                        if let Some(v) = take_val(&mut idx) {
                            insert_header(&mut headers, &v);
                        }
                    }
                    "data" | "data-raw" | "data-binary" | "data-ascii" => {
                        if let Some(v) = take_val(&mut idx) {
                            body_parts.push(v);
                        }
                    }
                    "data-urlencode" => {
                        if let Some(v) = take_val(&mut idx) {
                            body_parts.push(encode_curl_urlencode(&v));
                        }
                    }
                    "form" | "form-string" => {
                        if let Some(v) = take_val(&mut idx) {
                            form_parts.push(v);
                        }
                    }
                    "user" => {
                        if let Some(v) = take_val(&mut idx) {
                            let b64 = STANDARD.encode(v.as_bytes());
                            insert_header_kv(&mut headers, "Authorization", format!("Basic {b64}"));
                        }
                    }
                    "url" => {
                        if let Some(v) = take_val(&mut idx) {
                            url = Some(v);
                        }
                    }
                    "user-agent" => {
                        if let Some(v) = take_val(&mut idx) {
                            insert_header_kv(&mut headers, "User-Agent", v);
                        }
                    }
                    "referer" => {
                        if let Some(v) = take_val(&mut idx) {
                            insert_header_kv(&mut headers, "Referer", v);
                        }
                    }
                    "cookie" => {
                        if let Some(v) = take_val(&mut idx) {
                            insert_header_kv(&mut headers, "Cookie", v);
                        }
                    }
                    "insecure" => {
                        insecure = true;
                        idx += 1;
                    }
                    "location" | "location-trusted" => {
                        follow_redirects = true;
                        idx += 1;
                    }
                    "get" => {
                        use_get_query = true;
                        idx += 1;
                    }
                    "head" => {
                        method = Some("HEAD".to_owned());
                        idx += 1;
                    }
                    // Known long options that consume a following argument (must NOT be misread as URL)
                    "output" | "proxy" | "proxy-user" | "max-time" | "connect-timeout"
                    | "cookie-jar" | "dump-header" | "write-out" | "upload-file" | "cacert"
                    | "capath" | "cert" | "cert-type" | "key" | "key-type" | "pass" | "resolve"
                    | "connect-to" | "retry" | "retry-delay" | "retry-max-time" | "max-redirs"
                    | "interface" | "ciphers" | "tls-max" | "range" | "limit-rate"
                    | "unix-socket" | "oauth2-bearer" | "aws-sigv4" | "config" | "etag-save"
                    | "etag-compare" | "json" => {
                        if flag == "oauth2-bearer" {
                            if let Some(v) = take_val(&mut idx) {
                                insert_header_kv(
                                    &mut headers,
                                    "Authorization",
                                    format!("Bearer {v}"),
                                );
                            }
                        } else if flag == "json" {
                            if let Some(v) = take_val(&mut idx) {
                                insert_header_kv(
                                    &mut headers,
                                    "Content-Type",
                                    "application/json".to_owned(),
                                );
                                insert_header_kv(
                                    &mut headers,
                                    "Accept",
                                    "application/json".to_owned(),
                                );
                                body_parts.push(v);
                            }
                        } else {
                            let _ = take_val(&mut idx);
                        }
                    }
                    _ => {
                        idx += 1;
                    }
                }
                continue;
            }

            // Short options (`-X`, `-XPOST`, combined `-sSL`, `-o out.json`, etc.)
            if let Some(flags) = tok.strip_prefix('-') {
                if !flags.is_empty() {
                    let mut consumed_next = false;
                    for (byte_idx, ch) in flags.char_indices() {
                        let rest = &flags[byte_idx + ch.len_utf8()..];
                        let take_short_val = |consumed_next: &mut bool| -> Option<String> {
                            if !rest.is_empty() {
                                Some(rest.to_owned())
                            } else if idx + 1 < tokens.len() {
                                *consumed_next = true;
                                Some(tokens[idx + 1].clone())
                            } else {
                                None
                            }
                        };

                        match ch {
                            'X' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    method = Some(v.to_ascii_uppercase());
                                }
                                break;
                            }
                            'H' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    insert_header(&mut headers, &v);
                                }
                                break;
                            }
                            'd' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    body_parts.push(v);
                                }
                                break;
                            }
                            'F' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    form_parts.push(v);
                                }
                                break;
                            }
                            'u' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    let b64 = STANDARD.encode(v.as_bytes());
                                    insert_header_kv(
                                        &mut headers,
                                        "Authorization",
                                        format!("Basic {b64}"),
                                    );
                                }
                                break;
                            }
                            'A' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    insert_header_kv(&mut headers, "User-Agent", v);
                                }
                                break;
                            }
                            'e' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    insert_header_kv(&mut headers, "Referer", v);
                                }
                                break;
                            }
                            'b' => {
                                if let Some(v) = take_short_val(&mut consumed_next) {
                                    insert_header_kv(&mut headers, "Cookie", v);
                                }
                                break;
                            }
                            // Short flags taking a value that we intentionally skip without
                            // mistaking as URL.
                            'o' | 'x' | 'U' | 'm' | 'c' | 'D' | 'w' | 'T' | 'E' | 'r' | 'K'
                            | 'Y' | 'y' | 'z' => {
                                let _ = take_short_val(&mut consumed_next);
                                break;
                            }
                            'k' => insecure = true,
                            'L' => follow_redirects = true,
                            'G' => use_get_query = true,
                            'I' => method = Some("HEAD".to_owned()),
                            // Common boolean flags (`-s`, `-S`, `-i`, `-v`, `-f`, `-O`, `-N`, etc.)
                            _ => {}
                        }
                    }
                    idx += if consumed_next { 2 } else { 1 };
                    continue;
                }
            }

            // Positional argument -> URL
            if url.is_none() {
                url = Some(tok.to_owned());
            }
            idx += 1;
        }

        let mut target_url = url.ok_or_else(|| {
            ToolError::InvalidInput("no target URL found in cURL command".to_owned())
        })?;

        let body = if use_get_query {
            if !body_parts.is_empty() {
                let qs = body_parts.join("&");
                let sep = if target_url.contains('?') { '&' } else { '?' };
                target_url.push(sep);
                target_url.push_str(&qs);
            }
            None
        } else if !body_parts.is_empty() {
            Some(body_parts.join("&"))
        } else {
            None
        };

        let resolved_method = method.unwrap_or_else(|| {
            if use_get_query {
                "GET"
            } else if body.is_some() || !form_parts.is_empty() {
                "POST"
            } else {
                "GET"
            }
            .to_owned()
        });

        let parsed_body_json = body
            .as_deref()
            .and_then(|b| serde_json::from_str::<Value>(b).ok());

        let structured = json!({
            "method": resolved_method,
            "url": target_url,
            "headers": headers,
            "body": body,
            "body_json": parsed_body_json,
            "form": (!form_parts.is_empty()).then_some(&form_parts),
            "follow_redirects": follow_redirects,
            "insecure_tls": insecure,
        });

        let target = options.get_str("target", "json");
        let text = match target {
            "java-okhttp" | "kotlin" | "swift" | "axios" | "php" | "csharp" => generators::render(
                target,
                &resolved_method,
                &target_url,
                &headers,
                body.as_deref(),
                &form_parts,
            )?,
            "fetch" => {
                render_fetch_snippet(&resolved_method, &target_url, &headers, body.as_deref())?
            }
            "reqwest" => render_reqwest_snippet(
                &resolved_method,
                &target_url,
                &headers,
                body.as_deref(),
                parsed_body_json.as_ref(),
                insecure,
            ),
            "python-requests" => render_python_requests_snippet(
                &resolved_method,
                &target_url,
                &headers,
                body.as_deref(),
                parsed_body_json.as_ref(),
                insecure,
            ),
            "go-http" => {
                render_go_http_snippet(&resolved_method, &target_url, &headers, body.as_deref())
            }
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "target".to_owned(),
                    reason: format!("unsupported cURL target `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}

pub(super) fn flatten_headers(headers: &Map<String, Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (k, v) in headers {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        out.push((k.clone(), s.to_owned()));
                    }
                }
            }
            Value::String(s) => out.push((k.clone(), s.clone())),
            other => out.push((k.clone(), other.to_string())),
        }
    }
    out
}

fn render_fetch_snippet(
    method: &str,
    target_url: &str,
    headers: &Map<String, Value>,
    body: Option<&str>,
) -> ToolResult<String> {
    let mut init = Map::new();
    init.insert("method".to_owned(), Value::String(method.to_owned()));
    if !headers.is_empty() {
        let mut fetch_headers = Map::new();
        for (k, v) in headers {
            match v {
                Value::Array(arr) => {
                    let joined: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                    fetch_headers.insert(k.clone(), Value::String(joined.join(", ")));
                }
                other => {
                    fetch_headers.insert(k.clone(), other.clone());
                }
            }
        }
        init.insert("headers".to_owned(), Value::Object(fetch_headers));
    }
    if let Some(b) = body {
        init.insert("body".to_owned(), Value::String(b.to_owned()));
    }
    let init_pretty = serde_json::to_string_pretty(&Value::Object(init))
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    let url_lit = serde_json::to_string(target_url).unwrap_or_default();
    Ok(format!(
        "const response = await fetch({url_lit}, {init_pretty});\nconst data = await response.json();"
    ))
}

fn render_reqwest_snippet(
    method: &str,
    target_url: &str,
    headers: &Map<String, Value>,
    body: Option<&str>,
    body_json: Option<&Value>,
    insecure: bool,
) -> String {
    let url_lit = serde_json::to_string(target_url).unwrap_or_default();
    let mut code = String::from("let client = reqwest::Client::builder()");
    if insecure {
        code.push_str("\n    .danger_accept_invalid_certs(true)");
    }
    code.push_str("\n    .build()?;\n\n");

    let method_call = match method {
        "GET" => format!("client.get({url_lit})"),
        "POST" => format!("client.post({url_lit})"),
        "PUT" => format!("client.put({url_lit})"),
        "PATCH" => format!("client.patch({url_lit})"),
        "DELETE" => format!("client.delete({url_lit})"),
        "HEAD" => format!("client.head({url_lit})"),
        other => format!("client.request(reqwest::Method::from_bytes(b\"{other}\")?, {url_lit})"),
    };
    code.push_str(&format!("let response = {method_call}"));
    for (k, v) in flatten_headers(headers) {
        let kl = serde_json::to_string(&k).unwrap_or_default();
        let vl = serde_json::to_string(&v).unwrap_or_default();
        code.push_str(&format!("\n    .header({kl}, {vl})"));
    }
    if let Some(jv) = body_json {
        let pretty_json = serde_json::to_string_pretty(jv).unwrap_or_default();
        code.push_str(&format!("\n    .json(&serde_json::json!({pretty_json}))"));
    } else if let Some(b) = body {
        let bl = serde_json::to_string(b).unwrap_or_default();
        code.push_str(&format!("\n    .body({bl})"));
    }
    code.push_str("\n    .send()\n    .await?;\nlet text = response.text().await?;");
    code
}

fn render_python_requests_snippet(
    method: &str,
    target_url: &str,
    headers: &Map<String, Value>,
    body: Option<&str>,
    body_json: Option<&Value>,
    insecure: bool,
) -> String {
    let url_lit = serde_json::to_string(target_url).unwrap_or_default();
    let method_lower = method.to_ascii_lowercase();
    let mut code = String::from("import requests\n\n");
    let flat = flatten_headers(headers);
    if !flat.is_empty() {
        code.push_str("headers = {\n");
        for (k, v) in &flat {
            let kl = serde_json::to_string(k).unwrap_or_default();
            let vl = serde_json::to_string(v).unwrap_or_default();
            code.push_str(&format!("    {kl}: {vl},\n"));
        }
        code.push_str("}\n");
    }
    let fn_call = if matches!(
        method_lower.as_str(),
        "get" | "post" | "put" | "patch" | "delete" | "head" | "options"
    ) {
        format!("requests.{method_lower}(")
    } else {
        format!("requests.request(\"{method}\", ")
    };
    code.push_str(&format!("response = {fn_call}\n    {url_lit},\n"));
    if !flat.is_empty() {
        code.push_str("    headers=headers,\n");
    }
    if let Some(jv) = body_json {
        let pretty = serde_json::to_string_pretty(jv)
            .unwrap_or_default()
            .replace("true", "True")
            .replace("false", "False")
            .replace("null", "None");
        code.push_str(&format!("    json={pretty},\n"));
    } else if let Some(b) = body {
        let bl = serde_json::to_string(b).unwrap_or_default();
        code.push_str(&format!("    data={bl},\n"));
    }
    if insecure {
        code.push_str("    verify=False,\n");
    }
    code.push_str(")\nprint(response.status_code, response.text)");
    code
}

fn render_go_http_snippet(
    method: &str,
    target_url: &str,
    headers: &Map<String, Value>,
    body: Option<&str>,
) -> String {
    let url_lit = serde_json::to_string(target_url).unwrap_or_default();
    let mut code = String::from("package main\n\nimport (\n\t\"fmt\"\n\t\"io\"\n\t\"net/http\"\n");
    if body.is_some() {
        code.push_str("\t\"strings\"\n");
    }
    code.push_str(")\n\nfunc main() {\n");
    if let Some(b) = body {
        let bl = serde_json::to_string(b).unwrap_or_default();
        code.push_str(&format!("\tbody := strings.NewReader({bl})\n"));
        code.push_str(&format!(
            "\treq, err := http.NewRequest(\"{method}\", {url_lit}, body)\n"
        ));
    } else {
        code.push_str(&format!(
            "\treq, err := http.NewRequest(\"{method}\", {url_lit}, nil)\n"
        ));
    }
    code.push_str("\tif err != nil {\n\t\tpanic(err)\n\t}\n");
    for (k, v) in flatten_headers(headers) {
        let kl = serde_json::to_string(&k).unwrap_or_default();
        let vl = serde_json::to_string(&v).unwrap_or_default();
        code.push_str(&format!("\treq.Header.Add({kl}, {vl})\n"));
    }
    code.push_str(
        "\tresp, err := http.DefaultClient.Do(req)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tdefer resp.Body.Close()\n\tdata, _ := io.ReadAll(resp.Body)\n\tfmt.Println(resp.Status, string(data))\n}",
    );
    code
}

fn insert_header(headers: &mut Map<String, Value>, raw: &str) {
    if let Some((k, v)) = raw.split_once(':') {
        let key = k.trim();
        let val = v.trim();
        if !key.is_empty() {
            insert_header_kv(headers, key, val.to_owned());
        }
    }
}

fn insert_header_kv(headers: &mut Map<String, Value>, key: &str, value: String) {
    let existing_key = headers
        .keys()
        .find(|k| k.eq_ignore_ascii_case(key))
        .cloned();
    let target_key = existing_key.unwrap_or_else(|| key.to_owned());
    match headers.get_mut(&target_key) {
        None => {
            headers.insert(target_key, Value::String(value));
        }
        Some(Value::Array(arr)) => {
            arr.push(Value::String(value));
        }
        Some(prev) => {
            let old = prev.take();
            *prev = Value::Array(vec![old, Value::String(value)]);
        }
    }
}

fn encode_curl_urlencode(item: &str) -> String {
    if let Some((k, v)) = item.split_once('=') {
        format!("{k}={}", urlencoding::encode(v))
    } else {
        urlencoding::encode(item).into_owned()
    }
}

/// POSIX-like shell tokenizer that honors line continuations (`\<newline>`) outside single quotes
/// while preserving literal backslashes inside single-quoted payloads.
fn shell_split(s: &str) -> ToolResult<Vec<String>> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_tok = false;
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match quote {
            Some('\'') => {
                if c == '\'' {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            Some('"') => {
                if c == '"' {
                    quote = None;
                } else if c == '\\' {
                    match chars.peek().copied() {
                        Some('\n') => {
                            chars.next();
                        }
                        Some('\r') => {
                            chars.next();
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            }
                        }
                        Some(n @ ('"' | '\\' | '$' | '`')) => {
                            chars.next();
                            cur.push(n);
                        }
                        Some(_) | None => {
                            cur.push('\\');
                        }
                    }
                } else {
                    cur.push(c);
                }
            }
            Some(_) => unreachable!(),
            None => {
                if c.is_whitespace() {
                    if in_tok {
                        tokens.push(std::mem::take(&mut cur));
                        in_tok = false;
                    }
                } else if c == '\'' || c == '"' {
                    quote = Some(c);
                    in_tok = true;
                } else if c == '\\' {
                    match chars.next() {
                        Some('\n') => {
                            // Line continuation outside quotes
                        }
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            }
                        }
                        Some(n) => {
                            cur.push(n);
                            in_tok = true;
                        }
                        None => {}
                    }
                } else {
                    cur.push(c);
                    in_tok = true;
                }
            }
        }
    }
    if let Some(q) = quote {
        return Err(ToolError::InvalidInput(format!(
            "unclosed quote `{q}` in cURL command"
        )));
    }
    if in_tok {
        tokens.push(cur);
    }
    Ok(tokens)
}
