//! Raw RFC 5322 `.eml` email header & MIME parser + email address normalizer (`email-inspect`).

use mail_parser::{
    Addr, Address, ContentType, Header, MessageParser, MessagePart, MimeHeaders, PartType,
};
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses raw RFC 5322 `.eml` messages (headers, `Received` hops, auth headers, MIME parts &
/// attachments) or normalizes email address lists (lowercase + Gmail dot/plus canonicalization).
pub struct EmailInspectTool;

impl Tool for EmailInspectTool {
    fn id(&self) -> &'static str {
        "email-inspect"
    }

    fn name(&self) -> &'static str {
        "Raw Email (.eml) & MIME Parser"
    }

    fn summary(&self) -> &'static str {
        "Parse RFC 5322 .eml headers, Received hops & MIME parts/attachments, or normalize email addresses"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["eml-parse", "email-parse", "email-normalize"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "email",
            "eml",
            "mime",
            "rfc5322",
            "headers",
            "dkim",
            "spf",
            "received",
            "normalize",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let lower = sample.to_ascii_lowercase();
        let has_from = lower.contains("\nfrom:") || lower.starts_with("from:");
        let has_subject = lower.contains("\nsubject:") || lower.starts_with("subject:");
        let has_mime = lower.contains("mime-version:") || lower.contains("message-id:");
        if has_from && (has_subject || has_mime) {
            return Confidence::new(0.89);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Parse raw RFC 5322 email source or normalize email addresses (one per line)",
            vec!["parse-eml", "normalize-email"],
            "parse-eml",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("From: FerKit Alerts <alerts@ferkit.dev>\nTo: dev@example.com\nSubject: =?UTF-8?B?RmVyS2l0IOaegeiAgeiviuW8oA==?=\nDate: Fri, 18 Dec 2026 09:00:00 +0000\nMessage-ID: <20261218.01@ferkit.dev>\nMIME-Version: 1.0\nContent-Type: text/plain; charset=utf-8\n\nAll 162 offline developer tools passed CI cleanly."))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "parse-eml");
        match mode {
            "normalize-email" => normalize_emails(&raw),
            "parse-eml" => parse_eml(&raw, cancel),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn normalize_emails(raw: &str) -> ToolResult<ToolOutput> {
    let mut results = Vec::new();
    let mut lines = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Extract address inside `Name <user@domain>` if present
        let addr = if let (Some(lt), Some(gt)) = (trimmed.find('<'), trimmed.rfind('>')) {
            if lt < gt {
                trimmed[lt + 1..gt].trim()
            } else {
                trimmed
            }
        } else {
            trimmed
        };
        let Some((local_raw, domain_raw)) = addr.split_once('@') else {
            lines.push(format!("INVALID: {trimmed}"));
            results.push(json!({"input": trimmed, "valid": false}));
            continue;
        };
        let domain = domain_raw.trim().to_ascii_lowercase();
        let canonical_domain = if domain == "googlemail.com" {
            "gmail.com".to_owned()
        } else {
            domain.clone()
        };
        let mut local = local_raw.trim().to_ascii_lowercase();
        // Strip +tag subaddressing
        if let Some((base, _)) = local.split_once('+') {
            local = base.to_owned();
        }
        // Gmail ignores dots in the local part
        if canonical_domain == "gmail.com" {
            local = local.replace('.', "");
        }
        let normalized = format!("{local}@{canonical_domain}");
        lines.push(normalized.clone());
        results.push(json!({
            "input": trimmed,
            "normalized": normalized,
            "valid": true,
        }));
    }
    Ok(ToolOutput::with_structured(
        lines.join("\n"),
        json!({"count": results.len(), "emails": results}),
    ))
}

fn parse_eml(raw: &str, cancel: &CancellationToken) -> ToolResult<ToolOutput> {
    cancel.check()?;
    let message = MessageParser::default()
        .parse(raw.as_bytes())
        .ok_or_else(|| {
            ToolError::InvalidInput(
                "failed to parse email headers (expected RFC 5322 input)".into(),
            )
        })?;
    if message.parts.is_empty() {
        return Err(ToolError::InvalidInput(
            "parsed message contains no body parts".to_owned(),
        ));
    }
    cancel.check()?;

    let raw_bytes = message.raw_message();
    let mut unfolded: Vec<(String, String)> = Vec::new();
    for header in message.headers() {
        let name =
            raw_header_name(raw_bytes, header).unwrap_or_else(|| header.name.as_str().to_owned());
        let value = raw_header_value(raw_bytes, header).unwrap_or_default();
        unfolded.push((name, value));
    }

    let get_first = |name: &str| -> Option<String> {
        unfolded
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    let received_hops: Vec<String> = unfolded
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("Received"))
        .map(|(_, v)| v.clone())
        .collect();
    let auth_results: Vec<String> = unfolded
        .iter()
        .filter(|(k, _)| {
            k.eq_ignore_ascii_case("Authentication-Results")
                || k.eq_ignore_ascii_case("Received-SPF")
                || k.eq_ignore_ascii_case("DKIM-Signature")
        })
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();

    let content_type = get_first("Content-Type").unwrap_or_else(|| "text/plain".into());

    let mut parts = Vec::new();
    for part in message
        .parts
        .iter()
        .skip(1)
        .filter(|part| !matches!(part.body, PartType::Multipart(_)))
    {
        parts.push(summarize_mime_part(raw_bytes, part));
    }

    let mut all_headers = Map::new();
    for (k, v) in &unfolded {
        all_headers
            .entry(k.clone())
            .and_modify(|existing| {
                if let Some(arr) = existing.as_array_mut() {
                    arr.push(Value::String(v.clone()));
                } else {
                    let prev = existing.clone();
                    *existing = json!([prev, v]);
                }
            })
            .or_insert_with(|| Value::String(v.clone()));
    }

    let body = message
        .body_text(0)
        .or_else(|| message.body_html(0))
        .map(|text| text.into_owned())
        .unwrap_or_else(|| raw_root_body(raw_bytes, message.root_part()));
    let body_preview: String = body.trim().chars().take(280).collect();

    let payload = json!({
        "from": message
            .from()
            .map(format_address)
            .or_else(|| get_first("From")),
        "to": message
            .to()
            .map(format_address)
            .or_else(|| get_first("To")),
        "cc": message
            .cc()
            .map(format_address)
            .or_else(|| get_first("Cc")),
        "subject": message
            .subject()
            .map(str::to_owned)
            .or_else(|| get_first("Subject")),
        "date": get_first("Date"),
        "message_id": get_first("Message-ID"),
        "content_type": content_type,
        "received_hops": received_hops,
        "authentication": auth_results,
        "mime_parts": parts,
        "body_bytes": body.len(),
        "body_preview": body_preview,
        "headers": all_headers,
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn raw_header_name(raw: &[u8], header: &Header<'_>) -> Option<String> {
    let field = raw.get(header.offset_field as usize..header.offset_start as usize)?;
    let text = String::from_utf8_lossy(field);
    let name = text.split_once(':')?.0.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn raw_header_value(raw: &[u8], header: &Header<'_>) -> Option<String> {
    let bytes = raw.get(header.offset_start as usize..header.offset_end as usize)?;
    Some(unfold_header_value(&String::from_utf8_lossy(bytes)))
}

fn unfold_header_value(raw: &str) -> String {
    let mut out = String::new();
    for (idx, line) in raw.lines().enumerate() {
        let part = line.trim();
        if idx == 0 {
            out.push_str(part);
        } else if !part.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(part);
        }
    }
    out.trim().to_owned()
}

fn raw_part_header(raw: &[u8], part: &MessagePart<'_>, name: &str) -> Option<String> {
    part.headers
        .iter()
        .find(|h| h.name.as_str().eq_ignore_ascii_case(name))
        .and_then(|h| raw_header_value(raw, h))
}

fn summarize_mime_part(raw: &[u8], part: &MessagePart<'_>) -> Value {
    let content_type = raw_part_header(raw, part, "content-type")
        .or_else(|| part.content_type().map(format_content_type))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "text/plain".to_owned());
    let transfer_encoding = raw_part_header(raw, part, "content-transfer-encoding")
        .or_else(|| part.content_transfer_encoding().map(str::to_owned));
    let disposition = raw_part_header(raw, part, "content-disposition")
        .or_else(|| part.content_disposition().map(format_content_type));
    let filename = part.attachment_name().map(str::to_owned);
    let preview: String = part
        .text_contents()
        .map(|text| text.trim().chars().take(160).collect())
        .unwrap_or_else(|| {
            String::from_utf8_lossy(part.contents())
                .trim()
                .chars()
                .take(160)
                .collect()
        });
    json!({
        "content_type": content_type,
        "transfer_encoding": transfer_encoding,
        "disposition": disposition,
        "filename": filename,
        "body_bytes": part.len(),
        "preview": preview,
    })
}

fn raw_root_body(raw: &[u8], root: &MessagePart<'_>) -> String {
    raw.get(root.offset_body as usize..root.offset_end as usize)
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default()
}

fn format_content_type(ct: &ContentType<'_>) -> String {
    let mut out = ct.ctype().to_owned();
    if let Some(subtype) = ct.subtype() {
        out.push('/');
        out.push_str(subtype);
    }
    if let Some(attrs) = ct.attributes() {
        for attr in attrs {
            out.push_str("; ");
            out.push_str(&attr.name);
            out.push('=');
            out.push_str(&attr.value);
        }
    }
    out
}

fn format_address(address: &Address<'_>) -> String {
    address
        .iter()
        .map(format_addr)
        .filter(|formatted| !formatted.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_addr(addr: &Addr<'_>) -> String {
    let name = addr.name().map(str::trim).filter(|name| !name.is_empty());
    match (name, addr.address()) {
        (Some(name), Some(address)) => format!("{name} <{address}>"),
        (None, Some(address)) => address.to_owned(),
        (Some(name), None) => name.to_owned(),
        (None, None) => String::new(),
    }
}
