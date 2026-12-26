use serde_json::{json, Map, Value};

use super::curl_parse::flatten_headers;
use crate::error::{ToolError, ToolResult};

fn literal(target: &str, s: &str) -> String {
    let text = json!(s).to_string();
    match target {
        "php" | "kotlin" => text.replace('$', r"\$"),
        "swift" => {
            let mut quoted = String::from('"');
            for ch in s.chars() {
                match ch {
                    '\\' | '"' => {
                        quoted.push('\\');
                        quoted.push(ch);
                    }
                    c if c.is_control() => quoted.push_str(&format!(r"\u{{{:x}}}", c as u32)),
                    _ => quoted.push(ch),
                }
            }
            quoted.push('"');
            quoted
        }
        _ => text,
    }
}
fn multipart(parts: &[String]) -> ToolResult<(String, String)> {
    let mut boundary = String::from("----FerKitFormBoundary");
    while parts.iter().any(|s| s.contains(&boundary)) {
        boundary.push('X');
    }
    let mut body = String::new();
    for field in parts {
        let (key, value) = field
            .split_once('=')
            .ok_or_else(|| ToolError::InvalidInput("Expected form name=value".into()))?;
        if key.contains(['\r', '\n']) || value.starts_with(['@', '<']) {
            return Err(ToolError::InvalidInput(
                "Expected an inline text form field".into(),
            ));
        }
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name={}\r\n\r\n{value}\r\n",
            json!(key)
        ));
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    Ok((body, format!("multipart/form-data; boundary={boundary}")))
}

pub(super) fn render(
    target: &str,
    method: &str,
    url: &str,
    headers: &Map<String, Value>,
    body: Option<&str>,
    parts: &[String],
) -> ToolResult<String> {
    let mut headers = headers.clone();
    let form;
    let body = if parts.is_empty() {
        body
    } else {
        let (data, mime) = multipart(parts)?;
        headers.retain(|k, _| !k.eq_ignore_ascii_case("content-type"));
        headers.insert("Content-Type".into(), json!(mime));
        form = data;
        Some(form.as_str())
    };
    if body.is_some()
        && !headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("content-type"))
    {
        headers.insert(
            "Content-Type".into(),
            json!("application/x-www-form-urlencoded"),
        );
    }
    let quote = |s: &str| literal(target, s);
    let url = quote(url);
    let verb = quote(method);
    let fields = flatten_headers(&headers);
    let mut code = String::new();
    match target {
        "java-okhttp" | "kotlin" => {
            let java = target == "java-okhttp";
            let payload = if body.is_some() || matches!(method, "POST" | "PUT" | "PATCH") {
                let value = quote(body.unwrap_or_default());
                if java {
                    format!("RequestBody.create({value}, (MediaType) null)")
                } else {
                    format!("{value}.toRequestBody()")
                }
            } else {
                "null".to_owned()
            };
            if java {
                code.push_str("OkHttpClient client = new OkHttpClient();\nRequest request = new Request.Builder()\n");
            } else {
                code.push_str("import okhttp3.*\nimport okhttp3.RequestBody.Companion.toRequestBody\n\nval client = OkHttpClient()\nval request = Request.Builder()\n");
            }
            code.push_str(&format!("    .url({url})\n"));
            for (k, v) in fields {
                code.push_str(&format!("    .addHeader({}, {})\n", quote(&k), quote(&v)));
            }
            code.push_str(&format!("    .method({verb}, {payload})\n    .build()"));
            code.push_str(if java {";\ntry (Response response = client.newCall(request).execute()) {\n    System.out.println(response.code());\n}"}else{"\nclient.newCall(request).execute().use { println(it.code) }"});
        }
        "swift" => {
            code.push_str(&format!("import Foundation\n\nvar request = URLRequest(url: URL(string: {url})!)\nrequest.httpMethod = {verb}\n"));
            for (k, v) in fields {
                code.push_str(&format!(
                    "request.addValue({}, forHTTPHeaderField: {})\n",
                    quote(&v),
                    quote(&k)
                ));
            }
            if let Some(value) = body {
                code.push_str(&format!("request.httpBody = Data({}.utf8)\n", quote(value)));
            }
            code.push_str("let (data, response) = try await URLSession.shared.data(for: request)");
        }
        "axios" => {
            let headers = serde_json::to_string_pretty(&headers)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            code.push_str(&format!("import axios from 'axios';\n\nconst response = await axios({{\n  method: {verb},\n  url: {url},\n  headers: {headers},\n"));
            if let Some(value) = body {
                code.push_str(&format!("  data: {},\n", quote(value)));
            }
            code.push_str("});");
        }
        "php" => {
            code.push_str(&format!("<?php\n$ch = curl_init({url});\ncurl_setopt_array($ch, [\n    CURLOPT_RETURNTRANSFER => true,\n    CURLOPT_CUSTOMREQUEST => {verb},\n    CURLOPT_HTTPHEADER => [\n"));
            for (k, v) in fields {
                code.push_str(&format!("        {},\n", quote(&format!("{k}: {v}"))));
            }
            code.push_str("    ],\n");
            if let Some(value) = body {
                code.push_str(&format!("    CURLOPT_POSTFIELDS => {},\n", quote(value)));
            }
            code.push_str("]);\n$response = curl_exec($ch);");
        }
        "csharp" => {
            code.push_str(&format!("using System.Net.Http;\nusing System.Text;\n\nusing var client = new HttpClient();\nusing var request = new HttpRequestMessage(new HttpMethod({verb}), {url});\n"));
            if body.is_some()
                || fields
                    .iter()
                    .any(|(k, _)| k.to_lowercase().starts_with("content-"))
            {
                code.push_str(&format!(
                    "request.Content = new ByteArrayContent(Encoding.UTF8.GetBytes({}));\n",
                    quote(body.unwrap_or_default())
                ));
            }
            for (k, v) in fields {
                let dest = if k.to_lowercase().starts_with("content-") {
                    "request.Content"
                } else {
                    "request"
                };
                code.push_str(&format!(
                    "{dest}.Headers.TryAddWithoutValidation({}, {});\n",
                    quote(&k),
                    quote(&v)
                ));
            }
            code.push_str("using var response = await client.SendAsync(request);");
        }
        _ => return Err(ToolError::InvalidInput("Unknown language".into())),
    }
    Ok(code)
}
