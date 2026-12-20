//! User-Agent Analyzer (`user-agent`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::ToolOptions;
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Extracts browser, rendering engine, OS, architecture, and bot flags from User-Agent strings.
pub struct UserAgentTool;

impl Tool for UserAgentTool {
    fn id(&self) -> &'static str {
        "user-agent"
    }

    fn name(&self) -> &'static str {
        "User-Agent Parser"
    }

    fn summary(&self) -> &'static str {
        "Extract browser, rendering engine, OS, CPU architecture, and bot/crawler flags from User-Agent strings"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["ua", "ua-parse"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "user-agent",
            "ua",
            "browser",
            "chrome",
            "safari",
            "firefox",
            "bot",
            "crawler",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if !s.contains('\n')
            && s.len() < 512
            && (s.starts_with("Mozilla/5.0 (")
                || s.starts_with("Mozilla/4.0 (")
                || s.starts_with("curl/")
                || s.starts_with("PostmanRuntime/"))
        {
            Confidence::new(0.93)
        } else {
            Confidence::NONE
        }
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6_1) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let ua = raw.trim();
        if ua.is_empty() {
            return Err(ToolError::InvalidInput(
                "User-Agent string is empty".to_owned(),
            ));
        }

        let lower = ua.to_ascii_lowercase();
        let is_bot = [
            "bot",
            "crawler",
            "spider",
            "slurp",
            "headlesschrome",
            "google-agent",
            "gptbot",
            "claudebot",
            "bingpreview",
        ]
        .iter()
        .any(|b| lower.contains(b));

        let (browser, browser_version) = if let Some(v) = extract_token_version(ua, "Edg/") {
            ("Microsoft Edge", Some(v))
        } else if let Some(v) = extract_token_version(ua, "OPR/") {
            ("Opera", Some(v))
        } else if let Some(v) = extract_token_version(ua, "Firefox/") {
            ("Firefox", Some(v))
        } else if let Some(v) = extract_token_version(ua, "CriOS/") {
            ("Chrome (iOS)", Some(v))
        } else if let Some(v) = extract_token_version(ua, "Chrome/") {
            ("Chrome", Some(v))
        } else if ua.contains("Safari/") && ua.contains("Version/") {
            ("Safari", extract_token_version(ua, "Version/"))
        } else if let Some(v) = extract_token_version(ua, "curl/") {
            ("curl", Some(v))
        } else if let Some(v) = extract_token_version(ua, "PostmanRuntime/") {
            ("Postman", Some(v))
        } else {
            ("Unknown", None)
        };

        let engine = if ua.contains("Gecko/") && ua.contains("Firefox/") {
            "Gecko"
        } else if ua.contains("AppleWebKit/") && (ua.contains("Chrome/") || ua.contains("Edg/")) {
            "Blink"
        } else if ua.contains("AppleWebKit/") {
            "WebKit"
        } else {
            "Other"
        };

        let os = if ua.contains("iPhone") || ua.contains("iPad") {
            "iOS / iPadOS"
        } else if ua.contains("Android") {
            "Android"
        } else if ua.contains("Mac OS X") || ua.contains("Macintosh") {
            "macOS"
        } else if ua.contains("Windows NT 10.0") {
            "Windows 10/11"
        } else if ua.contains("Windows") {
            "Windows"
        } else if ua.contains("Linux") {
            "Linux"
        } else {
            "Unknown"
        };

        let arch = if lower.contains("arm64") || lower.contains("aarch64") {
            Some("arm64")
        } else if lower.contains("x86_64")
            || lower.contains("win64")
            || lower.contains("x64")
            || lower.contains("intel mac os x")
        {
            Some("x86_64")
        } else {
            None
        };

        let device_type = if is_bot {
            "bot"
        } else if browser == "curl" || browser == "Postman" {
            "cli / api-client"
        } else if ua.contains("iPad") || (ua.contains("Android") && !ua.contains("Mobile")) {
            "tablet"
        } else if ua.contains("Mobile") || ua.contains("iPhone") || ua.contains("Android") {
            "mobile"
        } else {
            "desktop"
        };

        let structured = json!({
            "browser": browser,
            "browser_version": browser_version,
            "engine": engine,
            "os": os,
            "architecture": arch,
            "device_type": device_type,
            "is_bot": is_bot,
            "raw": ua,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn extract_token_version(ua: &str, prefix: &str) -> Option<String> {
    let idx = ua.find(prefix)?;
    let rest = &ua[idx + prefix.len()..];
    let ver: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
        .collect();
    (!ver.is_empty()).then_some(ver)
}
