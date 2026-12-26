//! Text Hygiene, PII Redaction, ANSI Stripping & Reversal (`text-clean`).

use std::sync::OnceLock;

use regex::Regex;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Cleans and sanitizes text: strips ANSI escape sequences, masks PII (emails, phones, IPs,
/// cards, API keys), strips diacritics, removes zero-width/invisible characters, normalizes
/// whitespace, or reverses text.
pub struct TextCleanTool;

impl Tool for TextCleanTool {
    fn id(&self) -> &'static str {
        "text-clean"
    }

    fn name(&self) -> &'static str {
        "Text Cleaner / ANSI Strip / PII Mask"
    }

    fn summary(&self) -> &'static str {
        "Strip ANSI colors, redact PII/secrets, remove diacritics or zero-width chars, normalize whitespace, or reverse"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["strip-ansi", "mask-pii", "redact", "clean-text", "reverse"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "ansi",
            "strip",
            "pii",
            "mask",
            "redact",
            "diacritics",
            "invisible",
            "zero-width",
            "whitespace",
            "reverse",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Operation",
            "Cleaning or transformation mode",
            vec![
                "strip-ansi",
                "mask-pii",
                "remove-diacritics",
                "strip-invisible",
                "normalize-whitespace",
                "reverse-chars",
                "reverse-words",
                "reverse-lines",
            ],
            "strip-ansi",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        if input.contains("\x1b[") {
            return Confidence::new(0.85);
        }
        Confidence::NONE
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(concat!(
            "\x1b[32mINFO\x1b[0m  user=dev@ferkit.dev token=",
            "sk_",
            "live_",
            "demo1234567890abcd  caf\u{00e9}\u{200b}"
        )))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_to_text()?;
        let mode = options.get_str("mode", "strip-ansi");

        let (result, changed_count) = match mode {
            "strip-ansi" => strip_ansi(&text),
            "mask-pii" => mask_pii(&text),
            "remove-diacritics" => remove_diacritics(&text),
            "strip-invisible" => strip_invisible(&text),
            "normalize-whitespace" => normalize_whitespace(&text),
            "reverse-chars" => (text.chars().rev().collect(), 1),
            "reverse-words" => (
                text.lines()
                    .map(|l| l.split_whitespace().rev().collect::<Vec<_>>().join(" "))
                    .collect::<Vec<_>>()
                    .join("\n"),
                1,
            ),
            "reverse-lines" => (text.lines().rev().collect::<Vec<_>>().join("\n"), 1),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            result.clone(),
            json!({
                "mode": mode,
                "replacements": changed_count,
                "input_chars": text.chars().count(),
                "output_chars": result.chars().count(),
            }),
        ))
    }
}

fn strip_ansi(input: &str) -> (String, usize) {
    static ANSI_RE: OnceLock<Regex> = OnceLock::new();
    let re = ANSI_RE.get_or_init(|| {
        Regex::new(r"\x1B(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1B]*(?:\x07|\x1B\\)|[@-Z\\-_])")
            .expect("valid ansi regex")
    });
    let count = re.find_iter(input).count();
    (re.replace_all(input, "").into_owned(), count)
}

fn mask_pii(input: &str) -> (String, usize) {
    static JWT_RE: OnceLock<Regex> = OnceLock::new();
    static KEY_RE: OnceLock<Regex> = OnceLock::new();
    static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
    static CARD_RE: OnceLock<Regex> = OnceLock::new();
    static IPV4_RE: OnceLock<Regex> = OnceLock::new();
    static PHONE_RE: OnceLock<Regex> = OnceLock::new();

    let jwt = JWT_RE.get_or_init(|| {
        Regex::new(r"\beyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]*\b")
            .expect("valid static JWT regex")
    });
    let key = KEY_RE.get_or_init(|| {
        Regex::new(r"\b(?:sk|pk|ghp|gho|xox[baprs]|AKIA|AIza)[A-Za-z0-9_\-]{12,}\b")
            .expect("valid static API key/secret regex")
    });
    let email = EMAIL_RE.get_or_init(|| {
        Regex::new(r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b")
            .expect("valid static email regex")
    });
    let card = CARD_RE.get_or_init(|| {
        Regex::new(r"\b(?:\d[ -]*?){13,19}\b").expect("valid static payment card regex")
    });
    let ipv4 = IPV4_RE.get_or_init(|| {
        Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").expect("valid static IPv4 regex")
    });
    let phone = PHONE_RE.get_or_init(|| {
        Regex::new(
            r"(?x)(?:\+?\d{1,3}[\s.-]?)?(?:\(\d{2,4}\)|\d{2,4})[\s.-]\d{3,4}[\s.-]\d{4}\b|(?:\+?86[\s.-]?)?\b1[3-9]\d{9}\b",
        )
        .expect("valid static phone number regex")
    });

    let mut total = 0usize;
    let mut s = input.to_owned();
    for (re, label) in [
        (jwt, "[REDACTED_JWT]"),
        (key, "[REDACTED_SECRET]"),
        (email, "[REDACTED_EMAIL]"),
        (card, "[REDACTED_CARD]"),
        (ipv4, "[REDACTED_IP]"),
        (phone, "[REDACTED_PHONE]"),
    ] {
        let hits = re.find_iter(&s).count();
        if hits > 0 {
            total += hits;
            s = re.replace_all(&s, label).into_owned();
        }
    }
    (s, total)
}

fn remove_diacritics(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut changed = 0usize;
    for c in input.chars() {
        let mapped = match c {
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => Some("A"),
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => Some("a"),
            'Æ' => Some("AE"),
            'æ' => Some("ae"),
            'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => Some("C"),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
            'Ď' | 'Đ' => Some("D"),
            'ď' | 'đ' => Some("d"),
            'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => Some("E"),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some("e"),
            'Ğ' | 'Ĝ' | 'Ġ' | 'Ģ' => Some("G"),
            'ğ' | 'ĝ' | 'ġ' | 'ģ' => Some("g"),
            'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => Some("I"),
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => Some("i"),
            'Ł' => Some("L"),
            'ł' => Some("l"),
            'Ñ' | 'Ń' | 'Ņ' | 'Ň' => Some("N"),
            'ñ' | 'ń' | 'ņ' | 'ň' => Some("n"),
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => Some("O"),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => Some("o"),
            'Œ' => Some("OE"),
            'œ' => Some("oe"),
            'Ŕ' | 'Ŗ' | 'Ř' => Some("R"),
            'ŕ' | 'ŗ' | 'ř' => Some("r"),
            'Ś' | 'Ŝ' | 'Ş' | 'Š' => Some("S"),
            'ś' | 'ŝ' | 'ş' | 'š' => Some("s"),
            'ß' => Some("ss"),
            'Ť' | 'Ţ' | 'Ŧ' => Some("T"),
            'ť' | 'ţ' | 'ŧ' => Some("t"),
            'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => Some("U"),
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some("u"),
            'Ý' | 'Ÿ' | 'Ŷ' => Some("Y"),
            'ý' | 'ÿ' | 'ŷ' => Some("y"),
            'Ź' | 'Ż' | 'Ž' => Some("Z"),
            'ź' | 'ż' | 'ž' => Some("z"),
            c if ('\u{0300}'..='\u{036f}').contains(&c) => Some(""),
            _ => None,
        };
        if let Some(repl) = mapped {
            out.push_str(repl);
            changed += 1;
        } else {
            out.push(c);
        }
    }
    (out, changed)
}

fn strip_invisible(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut removed = 0usize;
    for c in input.chars() {
        let invisible = matches!(
            c,
            '\u{00AD}' // soft hyphen
                | '\u{200B}' // zero-width space
                | '\u{200C}' // ZWNJ
                | '\u{200D}' // ZWJ
                | '\u{200E}' // LRM
                | '\u{200F}' // RLM
                | '\u{202A}'..='\u{202E}' // bidi controls
                | '\u{2060}'..='\u{2064}' // word joiner & invisible math
                | '\u{2066}'..='\u{2069}' // bidi isolates
                | '\u{FEFF}' // BOM / ZWNBSP
        );
        if invisible {
            removed += 1;
        } else {
            out.push(c);
        }
    }
    (out, removed)
}

fn normalize_whitespace(input: &str) -> (String, usize) {
    let mut lines = Vec::new();
    let mut changes = 0usize;
    for raw_line in input.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let collapsed = raw_line
            .replace('\u{00A0}', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if collapsed != raw_line {
            changes += 1;
        }
        lines.push(collapsed);
    }
    (lines.join("\n").trim().to_owned(), changes)
}
