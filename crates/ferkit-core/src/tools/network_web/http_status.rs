//! Offline HTTP status code reference lookup (`http-status`).

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::ToolOptions;
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Offline HTTP 1xx–5xx status code reference lookup (RFC 9110).
pub struct HttpStatusTool;

impl Tool for HttpStatusTool {
    fn id(&self) -> &'static str {
        "http-status"
    }

    fn name(&self) -> &'static str {
        "HTTP Status Code Lookup"
    }

    fn summary(&self) -> &'static str {
        "Search HTTP 1xx–5xx status codes by code number or keyword (RFC 9110)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["http", "status", "code", "rest", "404", "429", "502", "rfc"]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("429"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let q = input.try_borrow_text()?.trim().to_ascii_lowercase();

        const CODES: &[(u16, &str, &str)] = &[
            (100, "Continue", "Client should continue with request body"),
            (
                101,
                "Switching Protocols",
                "Upgrading connection (e.g. WebSocket)",
            ),
            (
                103,
                "Early Hints",
                "Preload resources while server prepares final response",
            ),
            (200, "OK", "Standard response for successful HTTP requests"),
            (
                201,
                "Created",
                "Resource fulfilled and a new resource was created",
            ),
            (202, "Accepted", "Accepted for asynchronous processing"),
            (
                204,
                "No Content",
                "Succeeded with intentionally empty response body",
            ),
            (206, "Partial Content", "Range request fulfilled"),
            (
                301,
                "Moved Permanently",
                "Permanent URL redirect (cacheable)",
            ),
            (302, "Found", "Temporary redirect"),
            (
                304,
                "Not Modified",
                "Cached representation is still fresh (ETag / If-Modified-Since)",
            ),
            (
                307,
                "Temporary Redirect",
                "Temporary redirect preserving HTTP method & body",
            ),
            (
                308,
                "Permanent Redirect",
                "Permanent redirect preserving HTTP method & body",
            ),
            (
                400,
                "Bad Request",
                "Malformed syntax, invalid parameters, or schema failure",
            ),
            (
                401,
                "Unauthorized",
                "Missing or invalid authentication credentials",
            ),
            (
                402,
                "Payment Required",
                "Reserved / API billing or quota required",
            ),
            (
                403,
                "Forbidden",
                "Authenticated identity lacks permission for this resource",
            ),
            (404, "Not Found", "Requested resource does not exist"),
            (
                405,
                "Method Not Allowed",
                "HTTP verb not supported by target endpoint",
            ),
            (
                408,
                "Request Timeout",
                "Client took too long to send complete request",
            ),
            (
                409,
                "Conflict",
                "State conflict (duplicate key, optimistic lock mismatch)",
            ),
            (
                410,
                "Gone",
                "Resource is permanently removed and will not return",
            ),
            (
                413,
                "Content Too Large",
                "Request payload exceeds server limit",
            ),
            (
                415,
                "Unsupported Media Type",
                "Unsupported Content-Type header",
            ),
            (
                422,
                "Unprocessable Content",
                "Well-formed syntax but semantic validation failed",
            ),
            (
                429,
                "Too Many Requests",
                "Rate limit exceeded (check Retry-After header)",
            ),
            (
                500,
                "Internal Server Error",
                "Unhandled server-side failure",
            ),
            (
                501,
                "Not Implemented",
                "Server does not implement requested capability",
            ),
            (
                502,
                "Bad Gateway",
                "Upstream server returned an invalid response to gateway/proxy",
            ),
            (
                503,
                "Service Unavailable",
                "Server overloaded or undergoing maintenance",
            ),
            (
                504,
                "Gateway Timeout",
                "Upstream server timed out behind gateway/proxy",
            ),
        ];

        let matched: Vec<Value> = CODES
            .iter()
            .filter(|(code, title, desc)| {
                q.is_empty()
                    || code.to_string().contains(&q)
                    || title.to_ascii_lowercase().contains(&q)
                    || desc.to_ascii_lowercase().contains(&q)
            })
            .map(|(code, title, desc)| {
                json!({
                    "code": code,
                    "phrase": title,
                    "class": format!("{}xx", code / 100),
                    "description": desc,
                })
            })
            .collect();

        let structured = json!({
            "query": q,
            "count": matched.len(),
            "results": matched,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}
