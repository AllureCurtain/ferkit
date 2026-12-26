//! DNS Security Record Parser, Auditor & Reverse ARPA PTR Converter (`dns-records`).

use std::net::IpAddr;

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses and audits SPF, DMARC, DKIM, and CAA DNS records, converts IPv4/IPv6 addresses to
/// reverse DNS (`in-addr.arpa` / `ip6.arpa`) PTR hostnames, and generates starter TXT records.
pub struct DnsRecordsTool;

impl Tool for DnsRecordsTool {
    fn id(&self) -> &'static str {
        "dns-records"
    }

    fn name(&self) -> &'static str {
        "DNS SPF / DMARC / CAA / PTR Tool"
    }

    fn summary(&self) -> &'static str {
        "Parse & audit SPF, DMARC, DKIM, and CAA DNS records, or convert IPs to reverse ARPA PTR names"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["dmarc", "spf", "dkim", "arpa-ptr"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "dns", "spf", "dmarc", "dkim", "caa", "ptr", "arpa", "txt", "email", "security",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let lower = sample.trim().to_ascii_lowercase();
        if lower.starts_with("v=dmarc1")
            || lower.starts_with("v=spf1")
            || lower.starts_with("v=dkim1")
            || lower.ends_with(".in-addr.arpa")
            || lower.ends_with(".ip6.arpa")
        {
            return Confidence::new(0.95);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Auto-detect SPF/DMARC/DKIM/CAA/PTR record, convert IP <-> ARPA PTR, or generate starter DMARC/SPF",
            vec!["auto", "parse-record", "ip-to-ptr", "generate-dmarc"],
            "auto",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("v=spf1 include:_spf.google.com ip4:203.0.113.0/24 -all\nv=DMARC1; p=quarantine; rua=mailto:dmarc@ferkit.dev; pct=100; adkim=s"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "auto");
        let effective = if mode == "auto" {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("v=dmarc1")
                || lower.starts_with("v=spf1")
                || lower.starts_with("v=dkim1")
                || lower.contains("issue \"")
                || lower.contains("issuewild ")
            {
                "parse-record"
            } else if trimmed.parse::<IpAddr>().is_ok()
                || lower.ends_with(".in-addr.arpa")
                || lower.ends_with(".ip6.arpa")
                || lower.ends_with(".in-addr.arpa.")
                || lower.ends_with(".ip6.arpa.")
            {
                "ip-to-ptr"
            } else {
                "generate-dmarc"
            }
        } else {
            mode
        };

        match effective {
            "parse-record" => parse_dns_security_record(trimmed),
            "ip-to-ptr" => convert_ip_ptr(trimmed),
            "generate-dmarc" => generate_dmarc_template(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn parse_dns_security_record(rec: &str) -> ToolResult<ToolOutput> {
    let lower = rec.to_ascii_lowercase();
    let payload = if lower.starts_with("v=dmarc1") {
        parse_dmarc(rec)
    } else if lower.starts_with("v=spf1") {
        parse_spf(rec)
    } else if lower.starts_with("v=dkim1") {
        parse_dkim(rec)
    } else {
        parse_caa(rec)?
    };
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn parse_tag_value_record(rec: &str) -> Map<String, Value> {
    let mut tags = Map::new();
    for part in rec.split(';') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((k, v)) = p.split_once('=') {
            tags.insert(k.trim().to_owned(), Value::String(v.trim().to_owned()));
        }
    }
    tags
}

fn parse_dmarc(rec: &str) -> Value {
    let tags = parse_tag_value_record(rec);
    let mut warnings = Vec::new();
    let policy = tags.get("p").and_then(Value::as_str).unwrap_or("(missing)");
    match policy {
        "none" => warnings.push("Policy `p=none` is monitoring-only; does not block spoofing"),
        "quarantine" | "reject" => {}
        _ => {
            warnings.push("Invalid or missing `p=` DMARC policy (expected none/quarantine/reject)");
        }
    }
    if !tags.contains_key("rua") {
        warnings.push("Missing `rua=` aggregate reporting URI");
    }
    if tags
        .get("pct")
        .and_then(Value::as_str)
        .is_some_and(|p| p != "100")
    {
        warnings.push("`pct` is less than 100%; policy applies only to a subset of messages");
    }
    json!({
        "record_type": "DMARC",
        "policy": policy,
        "subdomain_policy": tags.get("sp").and_then(Value::as_str).unwrap_or(policy),
        "dkim_alignment": tags.get("adkim").and_then(Value::as_str).unwrap_or("r (relaxed)"),
        "spf_alignment": tags.get("aspf").and_then(Value::as_str).unwrap_or("r (relaxed)"),
        "tags": tags,
        "audit_warnings": warnings,
    })
}

fn parse_spf(rec: &str) -> Value {
    let mut mechanisms = Vec::new();
    let mut dns_lookups = 0usize;
    let mut all_qualifier = None::<String>;
    let mut warnings = Vec::new();

    for tok in rec.split_whitespace() {
        if tok.eq_ignore_ascii_case("v=spf1") {
            continue;
        }
        let (qual, body) = match tok.chars().next() {
            Some('+') => ("pass (+)", &tok[1..]),
            Some('-') => ("fail (-)", &tok[1..]),
            Some('~') => ("softfail (~)", &tok[1..]),
            Some('?') => ("neutral (?)", &tok[1..]),
            _ => ("pass (+)", tok),
        };
        let lower_body = body.to_ascii_lowercase();
        if lower_body.starts_with("include:")
            || lower_body == "a"
            || lower_body.starts_with("a:")
            || lower_body == "mx"
            || lower_body.starts_with("mx:")
            || lower_body.starts_with("ptr")
            || lower_body.starts_with("exists:")
            || lower_body.starts_with("redirect=")
        {
            dns_lookups += 1;
        }
        if lower_body == "all" {
            all_qualifier = Some(qual.to_owned());
            if qual == "pass (+)" {
                warnings.push(
                    "DANGEROUS: `+all` allows any server on the internet to spoof this domain!",
                );
            }
        }
        if lower_body.starts_with("ptr") {
            warnings.push("RFC 7208 deprecates the `ptr` mechanism");
        }
        mechanisms.push(json!({"qualifier": qual, "mechanism": body}));
    }

    if dns_lookups > 10 {
        warnings.push("Exceeds RFC 7208 maximum of 10 DNS lookup mechanisms (PermError risk)");
    }
    if all_qualifier.is_none() {
        warnings.push("Missing terminal `all` mechanism (recommend `-all` or `~all`)");
    }

    json!({
        "record_type": "SPF",
        "dns_lookup_count": dns_lookups,
        "rfc7208_limit": 10,
        "all_policy": all_qualifier,
        "mechanisms": mechanisms,
        "audit_warnings": warnings,
    })
}

fn parse_dkim(rec: &str) -> Value {
    let tags = parse_tag_value_record(rec);
    let mut warnings = Vec::new();
    let pubkey_len = tags
        .get("p")
        .and_then(Value::as_str)
        .map(|p| p.chars().filter(|c| !c.is_whitespace()).count())
        .unwrap_or(0);
    if pubkey_len == 0 {
        warnings.push("Empty `p=` tag indicates a revoked DKIM key");
    } else if pubkey_len < 200 {
        warnings.push("Short RSA public key detected; 2048-bit RSA or Ed25519 is recommended");
    }
    json!({
        "record_type": "DKIM",
        "key_type": tags.get("k").and_then(Value::as_str).unwrap_or("rsa"),
        "public_key_b64_chars": pubkey_len,
        "tags": tags,
        "audit_warnings": warnings,
    })
}

fn parse_caa(rec: &str) -> ToolResult<Value> {
    let parts: Vec<&str> = rec.splitn(3, char::is_whitespace).collect();
    if parts.len() < 3 {
        return Err(ToolError::InvalidInput(
            "expected SPF (`v=spf1 ...`), DMARC (`v=DMARC1; ...`), DKIM (`v=DKIM1; ...`), or CAA (`0 issue \"letsencrypt.org\"`) record".into(),
        ));
    }
    let flags: u8 = parts[0]
        .parse()
        .map_err(|_| ToolError::InvalidInput("invalid CAA flags integer".into()))?;
    let tag = parts[1].trim();
    let val = parts[2].trim().trim_matches('"');
    Ok(json!({
        "record_type": "CAA",
        "flags": flags,
        "critical": (flags & 0x80) != 0,
        "tag": tag,
        "value": val,
    }))
}

fn convert_ip_ptr(s: &str) -> ToolResult<ToolOutput> {
    let lower = s.trim_end_matches('.').to_ascii_lowercase();
    if let Some(prefix) = lower.strip_suffix(".in-addr.arpa") {
        let mut octets: Vec<&str> = prefix.split('.').collect();
        octets.reverse();
        let ip = octets.join(".");
        let payload = json!({"arpa": s, "ipv4": ip});
        return Ok(ToolOutput::with_structured(ip, payload));
    }
    if let Some(prefix) = lower.strip_suffix(".ip6.arpa") {
        let nibbles: Vec<&str> = prefix.split('.').rev().collect();
        if nibbles.len() != 32 {
            return Err(ToolError::InvalidInput(
                "ip6.arpa PTR name must have 32 hex nibbles".into(),
            ));
        }
        let hex_str = nibbles.join("");
        let mut groups = Vec::with_capacity(8);
        for i in (0..32).step_by(4) {
            groups.push(&hex_str[i..i + 4]);
        }
        let addr_str = groups.join(":");
        let addr: std::net::Ipv6Addr = addr_str
            .parse()
            .map_err(|e| ToolError::InvalidInput(format!("invalid ip6.arpa nibbles: {e}")))?;
        let payload = json!({"arpa": s, "ipv6": addr.to_string(), "expanded": addr_str});
        return Ok(ToolOutput::with_structured(addr.to_string(), payload));
    }

    let ip: IpAddr = s
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("invalid IP address or ARPA name `{s}`")))?;
    let ptr = match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa.")
        }
        IpAddr::V6(v6) => {
            let hex_full: String = v6.octets().iter().map(|b| format!("{b:02x}")).collect();
            let rev: Vec<String> = hex_full.chars().rev().map(|c| c.to_string()).collect();
            format!("{}.ip6.arpa.", rev.join("."))
        }
    };
    Ok(ToolOutput::with_structured(
        ptr.clone(),
        json!({"ip": ip.to_string(), "ptr_arpa": ptr}),
    ))
}

fn generate_dmarc_template(domain: &str) -> ToolResult<ToolOutput> {
    let dom = domain.trim().trim_start_matches("_dmarc.");
    let dmarc = format!(
        "_dmarc.{dom}.  3600  IN  TXT  \"v=DMARC1; p=quarantine; sp=reject; adkim=s; aspf=s; pct=100; rua=mailto:dmarc-reports@{dom}\""
    );
    let spf = format!("{dom}.  3600  IN  TXT  \"v=spf1 mx -all\"");
    let caa = format!("{dom}.  3600  IN  CAA  0 issue \"letsencrypt.org\"");
    let text = format!("{dmarc}\n{spf}\n{caa}");
    let payload = json!({
        "domain": dom,
        "dmarc_txt": dmarc,
        "spf_txt": spf,
        "caa": caa,
    });
    Ok(ToolOutput::with_structured(text, payload))
}
