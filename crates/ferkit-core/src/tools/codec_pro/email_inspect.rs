//! Raw RFC 5322 `.eml` email header & MIME parser + email address normalizer (`email-inspect`).

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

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
            "parse-eml" => parse_eml(&raw),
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

fn parse_eml(raw: &str) -> ToolResult<ToolOutput> {
    let normalized = raw.replace("\r\n", "\n");
    let (header_block, body) = normalized
        .split_once("\n\n")
        .unwrap_or((normalized.as_str(), ""));

    // Unfold RFC 5322 folded headers (continuation lines starting with space/tab)
    let mut unfolded: Vec<(String, String)> = Vec::new();
    for line in header_block.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !unfolded.is_empty() {
            if let Some(last) = unfolded.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            unfolded.push((k.trim().to_owned(), v.trim().to_owned()));
        }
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
    let boundary = extract_param(&content_type, "boundary");

    let mut parts = Vec::new();
    if let Some(ref bnd) = boundary {
        let delim = format!("--{bnd}");
        for chunk in body.split(&delim).skip(1) {
            let chunk_trim = chunk.trim();
            if chunk_trim.is_empty() || chunk_trim.starts_with("--") {
                continue;
            }
            let (p_hdr, p_body) = chunk_trim.split_once("\n\n").unwrap_or(("", chunk_trim));
            let mut p_ct = "text/plain".to_owned();
            let mut p_cd = None::<String>;
            let mut p_cte = None::<String>;
            for pl in p_hdr.lines() {
                if let Some((k, v)) = pl.split_once(':') {
                    if k.eq_ignore_ascii_case("Content-Type") {
                        p_ct = v.trim().to_owned();
                    } else if k.eq_ignore_ascii_case("Content-Disposition") {
                        p_cd = Some(v.trim().to_owned());
                    } else if k.eq_ignore_ascii_case("Content-Transfer-Encoding") {
                        p_cte = Some(v.trim().to_owned());
                    }
                }
            }
            let filename = p_cd
                .as_deref()
                .and_then(|cd| extract_param(cd, "filename"))
                .or_else(|| extract_param(&p_ct, "name"));
            parts.push(json!({
                "content_type": p_ct,
                "transfer_encoding": p_cte,
                "disposition": p_cd,
                "filename": filename,
                "body_bytes": p_body.len(),
                "preview": p_body.trim().chars().take(160).collect::<String>(),
            }));
        }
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

    let payload = json!({
        "from": get_first("From").map(|s| decode_rfc2047_words(&s)),
        "to": get_first("To").map(|s| decode_rfc2047_words(&s)),
        "cc": get_first("Cc").map(|s| decode_rfc2047_words(&s)),
        "subject": get_first("Subject").map(|s| decode_rfc2047_words(&s)),
        "date": get_first("Date"),
        "message_id": get_first("Message-ID"),
        "content_type": content_type,
        "received_hops": received_hops,
        "authentication": auth_results,
        "mime_parts": parts,
        "body_bytes": body.len(),
        "body_preview": body.trim().chars().take(280).collect::<String>(),
        "headers": all_headers,
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn extract_param(header_val: &str, param_name: &str) -> Option<String> {
    let lower = header_val.to_ascii_lowercase();
    let needle = format!("{}=", param_name.to_ascii_lowercase());
    let idx = lower.find(&needle)?;
    let rest = header_val[idx + needle.len()..].trim();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_owned())
    } else {
        Some(rest.split([';', ' ', '\t']).next()?.to_owned())
    }
}

/// Decodes RFC 2047 MIME encoded-words (`=?UTF-8?B?...?=` and `=?UTF-8?Q?...?=`).
fn decode_rfc2047_words(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("=?") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        let Some(end) = after_start.find("?=") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after_start[..end];
        let mut parts = token.splitn(3, '?');
        let decoded = match (parts.next(), parts.next(), parts.next()) {
            (Some(_charset), Some(enc), Some(data)) if enc.eq_ignore_ascii_case("B") => STANDARD
                .decode(data)
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned()),
            (Some(_charset), Some(enc), Some(data)) if enc.eq_ignore_ascii_case("Q") => {
                let bytes = data.as_bytes();
                let mut buf = Vec::with_capacity(bytes.len());
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i] == b'_' {
                        buf.push(b' ');
                        i += 1;
                    } else if bytes[i] == b'=' && i + 2 < bytes.len() {
                        if let Ok(pair) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                            if let Ok(v) = u8::from_str_radix(pair, 16) {
                                buf.push(v);
                                i += 3;
                                continue;
                            }
                        }
                        buf.push(bytes[i]);
                        i += 1;
                    } else {
                        buf.push(bytes[i]);
                        i += 1;
                    }
                }
                Some(String::from_utf8_lossy(&buf).into_owned())
            }
            _ => None,
        };
        if let Some(d) = decoded {
            out.push_str(&d);
        } else {
            out.push_str("=?");
            out.push_str(token);
            out.push_str("?=");
        }
        rest = &after_start[end + 2..];
    }
    out.push_str(rest);
    out
}
