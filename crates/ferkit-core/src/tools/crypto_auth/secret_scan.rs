//! Offline secret & credential leak scanner + redactor (`secret-scan`).

use std::sync::OnceLock;

use regex::Regex;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Scans source code, configs, `.env` files, and logs for leaked cloud API keys, private keys,
/// tokens, and database passwords, emitting an audit report or redacted output.
pub struct SecretScanTool;

struct SecretRule {
    id: &'static str,
    label: &'static str,
    severity: &'static str,
    regex: Regex,
}

fn compiled_rules() -> &'static [SecretRule] {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs: &[(&str, &str, &str, &str)] = &[
            (
                "private-key",
                "PEM Private Key",
                "CRITICAL",
                r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----[\s\S]*?-----END (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----|-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----",
            ),
            (
                "aws-access-key",
                "AWS Access Key ID",
                "HIGH",
                r"\b(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b",
            ),
            (
                "github-token",
                "GitHub Personal / Fine-Grained Token",
                "HIGH",
                r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,255}\b|\bgithub_pat_[A-Za-z0-9_]{22,255}\b",
            ),
            (
                "gitlab-token",
                "GitLab Token",
                "HIGH",
                r"\bglpat-[A-Za-z0-9_\-]{20,}\b",
            ),
            (
                "stripe-key",
                "Stripe API / Webhook Key",
                "HIGH",
                r"\b(?:sk|rk|pk)_(?:live|test)_[0-9A-Za-z]{16,}\b|\bwhsec_[0-9A-Za-z]{16,}\b",
            ),
            (
                "anthropic-key",
                "Anthropic API Key",
                "HIGH",
                r"\bsk-ant-(?:api\d{2}-)?[A-Za-z0-9_\-]{20,}\b",
            ),
            (
                "openai-key",
                "OpenAI API Key",
                "HIGH",
                r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{20,}\b",
            ),
            (
                "slack-token",
                "Slack Token / Webhook",
                "HIGH",
                r"\bxox(?:b|p|a|r|s)-[0-9A-Za-z\-]{10,}\b|https://hooks\.slack\.com/services/T[A-Z0-9]+/B[A-Z0-9]+/[A-Za-z0-9]+",
            ),
            (
                "google-api-key",
                "Google Cloud / Firebase API Key",
                "HIGH",
                r"\bAIza[0-9A-Za-z_\-]{35}\b",
            ),
            (
                "jwt-token",
                "JSON Web Token (JWT)",
                "MEDIUM",
                r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\b",
            ),
            (
                "db-uri-password",
                "Database / Broker URI with Embedded Password",
                "HIGH",
                r#"\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|redis|rediss|amqp|amqps)://[^:\s/@"']+:[^@\s"']+@[^\s"'`,;)\]}<>]+"#,
            ),
            (
                "generic-secret-assign",
                "Hardcoded Secret / Password Assignment",
                "MEDIUM",
                r#"(?i)\b(?:api_?key|api_?secret|secret_?key|access_?token|auth_?token|client_?secret|private_?key|db_?pass(?:word)?|password)\b\s*[:=]\s*['"]?[A-Za-z0-9_\-./+=]{12,}['"]?"#,
            ),
        ];
        defs.iter()
            .filter_map(|(id, label, severity, pat)| {
                Regex::new(pat).ok().map(|regex| SecretRule {
                    id,
                    label,
                    severity,
                    regex,
                })
            })
            .collect()
    })
}

/// A detected secret span within an input text buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecretSpan {
    pub start: usize,
    pub end: usize,
    pub rule_id: &'static str,
    pub label: &'static str,
    pub severity: &'static str,
}

/// Scans `raw` using the compiled secret detection rules, deduplicating inner overlaps in rule
/// priority order and returning spans sorted by byte offset.
pub(crate) fn scan_secret_spans(
    raw: &str,
    cancel: &CancellationToken,
) -> ToolResult<Vec<SecretSpan>> {
    let rules = compiled_rules();
    let mut spans: Vec<SecretSpan> = Vec::new();
    for rule in rules {
        cancel.check()?;
        for m in rule.regex.find_iter(raw) {
            let start = m.start();
            let end = m.end();
            // Skip if a higher-priority finding already covers this exact span
            if spans.iter().any(|f| start >= f.start && end <= f.end) {
                continue;
            }
            spans.push(SecretSpan {
                start,
                end,
                rule_id: rule.id,
                label: rule.label,
                severity: rule.severity,
            });
        }
    }
    spans.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.end.cmp(&a.end)));
    Ok(spans)
}

impl Tool for SecretScanTool {
    fn id(&self) -> &'static str {
        "secret-scan"
    }

    fn name(&self) -> &'static str {
        "Secret & Credential Scanner"
    }

    fn summary(&self) -> &'static str {
        "Scan code, configs, and logs offline for leaked API keys, tokens, private keys, and DB passwords"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["gitleaks", "scan-secrets", "redact-secrets"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "secret",
            "scan",
            "leak",
            "audit",
            "aws",
            "github",
            "stripe",
            "openai",
            "anthropic",
            "redact",
            "mask",
            "security",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Output Mode",
            "Emit a structured findings audit report, JSON report, or redacted text",
            vec!["report", "redact", "json"],
            "report",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(concat!(
            "# Example log snippet with synthetic test credentials\n",
            "AWS_ACCESS_KEY_ID=",
            "AKIA",
            "IOSFODNN7EXAMPLE\n",
            "GITHUB_TOKEN=",
            "ghp_",
            "1234567890abcdefghijklmnopqrstuvwxyz\n",
            "DATABASE_URL=postgres://admin:S3cr3tPass!@db.internal:5432/prod\n",
            "STRIPE_KEY=",
            "sk_",
            "live_",
            "FAKE0000000000000000000000"
        )))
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

        let mode = options.get_str("mode", "report");

        #[derive(Clone)]
        struct Finding {
            line: usize,
            col: usize,
            rule_id: &'static str,
            label: &'static str,
            severity: &'static str,
            preview: String,
            start: usize,
            end: usize,
        }

        let mut line_offsets: Vec<usize> = Vec::new();
        let mut offset = 0usize;
        for line in raw.split_inclusive('\n') {
            line_offsets.push(offset);
            offset += line.len();
        }
        if line_offsets.is_empty() {
            line_offsets.push(0);
        }

        let spans = scan_secret_spans(&raw, cancel)?;
        let findings: Vec<Finding> = spans
            .into_iter()
            .map(|span| {
                let line_idx = match line_offsets.binary_search(&span.start) {
                    Ok(i) => i,
                    Err(i) => i.saturating_sub(1),
                };
                let col = raw[line_offsets[line_idx]..span.start].chars().count() + 1;
                Finding {
                    line: line_idx + 1,
                    col,
                    rule_id: span.rule_id,
                    label: span.label,
                    severity: span.severity,
                    preview: mask_preview(&raw[span.start..span.end]),
                    start: span.start,
                    end: span.end,
                }
            })
            .collect();

        let findings_json: Vec<_> = findings
            .iter()
            .map(|f| {
                json!({
                    "line": f.line,
                    "column": f.col,
                    "severity": f.severity,
                    "rule": f.rule_id,
                    "label": f.label,
                    "masked_match": f.preview,
                })
            })
            .collect();

        let structured = json!({
            "total_findings": findings.len(),
            "clean": findings.is_empty(),
            "findings": findings_json,
        });

        match mode {
            "json" => {
                let text = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, structured))
            }
            "redact" => {
                // Merge overlapping spans before replacing
                let mut merged: Vec<(usize, usize, &'static str)> = Vec::new();
                for f in &findings {
                    if let Some(last) = merged.last_mut() {
                        if f.start <= last.1 {
                            last.1 = last.1.max(f.end);
                            continue;
                        }
                    }
                    merged.push((f.start, f.end, f.rule_id));
                }
                let mut redacted = String::with_capacity(raw.len());
                let mut cursor = 0usize;
                for (s, e, rule_id) in merged {
                    redacted.push_str(&raw[cursor..s]);
                    redacted.push_str(&format!("[REDACTED:{rule_id}]"));
                    cursor = e;
                }
                redacted.push_str(&raw[cursor..]);
                Ok(ToolOutput::with_structured(redacted, structured))
            }
            "report" => {
                if findings.is_empty() {
                    return Ok(ToolOutput::with_structured(
                        "No known secrets or credentials detected.",
                        structured,
                    ));
                }
                let mut out = vec![format!("Detected {} potential secret(s):", findings.len())];
                out.push("-".repeat(72));
                for (idx, f) in findings.iter().enumerate() {
                    out.push(format!(
                        "{:>2}. [{}] L{}:C{}  {} ({})\n    Match: {}",
                        idx + 1,
                        f.severity,
                        f.line,
                        f.col,
                        f.label,
                        f.rule_id,
                        f.preview
                    ));
                }
                Ok(ToolOutput::with_structured(out.join("\n"), structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

pub(crate) fn mask_preview(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 10 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail} ({} chars)", chars.len())
}
