//! OpenSSH public key & `known_hosts` inspector, fingerprint & Drunken Bishop Randomart (`ssh-key`).

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use md5::Md5;
use serde_json::json;
use sha2::Digest as _;
use ssh_key::known_hosts::KnownHosts;
use ssh_key::{Algorithm, AuthorizedKeys, EcdsaCurve, Fingerprint, HashAlg, PrivateKey, PublicKey};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Inspects OpenSSH public keys (`ssh-ed25519`, `ssh-rsa`, `ecdsa-sha2-*`, `sk-*`) and
/// `known_hosts` entries, computes SHA-256 / MD5 fingerprints, renders OpenSSH Randomart,
/// and converts to RFC 4716 SSH2 PEM format.
pub struct SshKeyTool;

impl Tool for SshKeyTool {
    fn id(&self) -> &'static str {
        "ssh-key"
    }

    fn name(&self) -> &'static str {
        "OpenSSH Key & Randomart Inspector"
    }

    fn summary(&self) -> &'static str {
        "Inspect OpenSSH public keys & known_hosts, compute SHA-256/MD5 fingerprints, Randomart, or RFC 4716 PEM"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["ssh-fingerprint", "ssh-inspect", "randomart"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "ssh",
            "openssh",
            "ed25519",
            "rsa",
            "ecdsa",
            "fingerprint",
            "randomart",
            "known_hosts",
            "rfc4716",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        for prefix in [
            "ssh-ed25519 ",
            "ssh-rsa ",
            "ecdsa-sha2-nistp256 ",
            "ecdsa-sha2-nistp384 ",
            "ecdsa-sha2-nistp521 ",
            "sk-ssh-ed25519@openssh.com ",
            "sk-ecdsa-sha2-nistp256@openssh.com ",
            "---- BEGIN SSH2 PUBLIC KEY ----",
        ] {
            if s.starts_with(prefix) {
                return Confidence::new(0.95);
            }
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Output Mode",
            "Display full fingerprint + Randomart report, JSON metadata, or convert to RFC 4716 SSH2 format",
            vec!["inspect", "rfc4716", "json"],
            "inspect",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAn8oJU4TtIMJgaqx4sSyBydrRCvMMOBf9t9RNVYxrnT dev@ferkit.local"))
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

        let parsed = parse_openssh_key(trimmed)?;
        let fingerprint = parsed.fingerprint;
        let sha256_fp = fingerprint.to_string();

        let md5_bytes = Md5::digest(&parsed.blob);
        let md5_fp = format!(
            "MD5:{}",
            md5_bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        );

        let randomart =
            fingerprint.to_randomart(&format!("[{} {}]", parsed.short_label, parsed.bits));
        let rfc4716 = format_rfc4716(&parsed.blob, parsed.comment.as_deref());

        let structured = json!({
            "key_type": parsed.key_type,
            "bits": parsed.bits,
            "host_pattern": parsed.host_pattern,
            "comment": parsed.comment,
            "blob_bytes": parsed.blob.len(),
            "fingerprint_sha256": sha256_fp,
            "fingerprint_md5": md5_fp,
            "details": parsed.details,
            "randomart": randomart,
            "rfc4716": rfc4716,
        });

        let mode = options.get_str("mode", "inspect");
        match mode {
            "rfc4716" => Ok(ToolOutput::with_structured(rfc4716, structured)),
            "json" => {
                let text = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, structured))
            }
            "inspect" => {
                let mut lines = Vec::new();
                lines.push(format!(
                    "Key Type:     {} ({} bits)",
                    parsed.key_type, parsed.bits
                ));
                if let Some(ref host) = parsed.host_pattern {
                    lines.push(format!("Known Host:   {host}"));
                }
                if let Some(ref comment) = parsed.comment {
                    lines.push(format!("Comment:      {comment}"));
                }
                lines.push(format!("SHA-256:      {sha256_fp}"));
                lines.push(format!("MD5 (legacy): {md5_fp}"));
                lines.push(format!("Blob Length:  {} bytes", parsed.blob.len()));
                if !parsed.details.is_empty() {
                    lines.push(format!("Details:      {}", parsed.details));
                }
                lines.push(String::new());
                lines.push(randomart);
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

struct ParsedSshKey {
    key_type: String,
    short_label: String,
    bits: usize,
    host_pattern: Option<String>,
    comment: Option<String>,
    blob: Vec<u8>,
    details: String,
    fingerprint: Fingerprint,
}

fn parse_openssh_key(raw: &str) -> ToolResult<ParsedSshKey> {
    let trimmed = raw.trim();

    if trimmed.contains("---- BEGIN SSH2 PUBLIC KEY ----") {
        return parse_rfc4716_key(trimmed);
    }

    if trimmed.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        let private_key = PrivateKey::from_openssh(trimmed)
            .map_err(|e| ToolError::InvalidInput(format!("invalid OpenSSH private key: {e}")))?;
        let comment = private_comment(&private_key);
        return parse_public_key(private_key.public_key(), comment);
    }

    let first_line = trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or(ToolError::InvalidInput("input is empty".to_owned()))?;

    parse_key_line(first_line)
}

fn private_comment(private_key: &PrivateKey) -> Option<String> {
    let comment = private_key.comment();
    (!comment.is_empty()).then(|| comment.as_str_lossy().to_owned())
}

fn parse_rfc4716_key(raw: &str) -> ToolResult<ParsedSshKey> {
    let mut comment = None;
    let mut b64 = String::new();
    let mut in_block = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("---- BEGIN SSH2 PUBLIC KEY ----") {
            in_block = true;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("---- END SSH2 PUBLIC KEY ----") {
            break;
        }
        if !in_block || trimmed.is_empty() {
            continue;
        }
        if let Some((header, value)) = trimmed.split_once(':') {
            if header.trim().eq_ignore_ascii_case("Comment") {
                let value = value.trim().trim_matches('"');
                if !value.is_empty() {
                    comment = Some(value.to_owned());
                }
            }
            continue;
        }
        b64.push_str(trimmed);
    }

    let blob = STANDARD
        .decode(&b64)
        .or_else(|_| STANDARD_NO_PAD.decode(&b64))
        .map_err(|e| ToolError::InvalidInput(format!("invalid RFC 4716 Base64: {e}")))?;
    let public_key = PublicKey::from_bytes(&blob).map_err(|e| {
        ToolError::InvalidInput(format!("invalid RFC 4716 SSH public key blob: {e}"))
    })?;
    parse_public_key(&public_key, comment)
}

fn parse_key_line(line: &str) -> ToolResult<ParsedSshKey> {
    if let Ok(public_key) = PublicKey::from_openssh(line) {
        return parse_public_key(&public_key, None);
    }

    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(ToolError::InvalidInput("input is empty".to_owned()));
    }

    // `known_hosts` line: `[marker] host-pattern key-type base64 [comment]`.
    if tokens[0].starts_with('@') {
        return parse_known_hosts_line(line);
    }

    if let Some(key_index) = tokens.iter().position(|t| is_key_type_token(t)) {
        if key_index == 1 && !looks_like_authorized_keys_option(tokens[0]) {
            return parse_known_hosts_line(line);
        }
        // `authorized_keys` line with leading configuration options, e.g.
        // `restrict,from="10.0.0.0/8" ssh-ed25519 AAAA... comment` or
        // `command="echo hi" ssh-ed25519 AAAA... comment`.
        if key_index >= 1 {
            return parse_authorized_keys_line(line, &tokens[key_index..]);
        }
    }

    if let Some(Ok(entry)) = AuthorizedKeys::new(line).next() {
        return parse_public_key(entry.public_key(), None);
    }

    Err(ToolError::InvalidInput(format!(
        "unrecognized or invalid OpenSSH key prefix `{}`",
        tokens[0]
    )))
}

fn parse_known_hosts_line(line: &str) -> ToolResult<ParsedSshKey> {
    match KnownHosts::new(line).next() {
        Some(Ok(entry)) => {
            let host_pattern = entry.host_patterns().to_string();
            let mut parsed = parse_public_key(entry.public_key(), None)?;
            parsed.host_pattern = Some(host_pattern);
            Ok(parsed)
        }
        Some(Err(err)) => Err(ToolError::InvalidInput(format!(
            "invalid known_hosts entry: {err}"
        ))),
        None => Err(ToolError::InvalidInput(format!(
            "invalid known_hosts entry `{}`",
            line.lines().next().unwrap_or(line)
        ))),
    }
}

fn parse_authorized_keys_line(line: &str, key_tokens: &[&str]) -> ToolResult<ParsedSshKey> {
    if let Some(Ok(entry)) = AuthorizedKeys::new(line).next() {
        return parse_public_key(entry.public_key(), None);
    }
    // Fallback for OpenSSH options containing quoted whitespace, which the
    // `AuthorizedKeys` line splitter does not always accept.
    let key_line = key_tokens.join(" ");
    if let Ok(public_key) = PublicKey::from_openssh(&key_line) {
        return parse_public_key(&public_key, None);
    }
    Err(ToolError::InvalidInput(
        "invalid authorized_keys entry".to_owned(),
    ))
}

fn is_key_type_token(token: &str) -> bool {
    token.starts_with("ssh-")
        || token.starts_with("ecdsa-sha2-")
        || token.starts_with("sk-ssh-")
        || token.starts_with("sk-ecdsa-")
}

fn looks_like_authorized_keys_option(token: &str) -> bool {
    token.split(',').any(|part| {
        let name = part.trim_start_matches('!');
        let name = name.split('=').next().unwrap_or(name);
        matches!(
            name.to_ascii_lowercase().as_str(),
            "agent-forwarding"
                | "cert-authority"
                | "command"
                | "environment"
                | "expiry-time"
                | "from"
                | "no-agent-forwarding"
                | "no-port-forwarding"
                | "no-pty"
                | "no-touch-required"
                | "no-user-rc"
                | "no-x11-forwarding"
                | "permitlisten"
                | "permitopen"
                | "port-forwarding"
                | "principals"
                | "pty"
                | "restrict"
                | "touch-required"
                | "tunnel"
                | "user-rc"
                | "verify-required"
                | "x11-forwarding"
        )
    })
}

fn parse_public_key(
    public_key: &PublicKey,
    comment_override: Option<String>,
) -> ToolResult<ParsedSshKey> {
    let blob = public_key
        .to_bytes()
        .map_err(|e| ToolError::InvalidInput(format!("failed to encode SSH public key: {e}")))?;
    let key_type = public_key.algorithm().as_str().to_owned();
    let (short_label, bits, details) = describe_key(public_key, &blob);
    let comment = comment_override.or_else(|| {
        let comment = public_key.comment();
        (!comment.is_empty()).then(|| comment.as_str_lossy().to_owned())
    });
    let fingerprint = public_key.fingerprint(HashAlg::Sha256);

    Ok(ParsedSshKey {
        key_type,
        short_label,
        bits,
        host_pattern: None,
        comment,
        blob,
        details,
        fingerprint,
    })
}

fn describe_key(public_key: &PublicKey, blob: &[u8]) -> (String, usize, String) {
    match public_key.algorithm() {
        Algorithm::Ed25519 => {
            if let Some(key) = public_key.key_data().ed25519() {
                (
                    "ED25519".to_owned(),
                    256,
                    format!("Public key hex: {}", hex::encode(key.as_ref().as_slice())),
                )
            } else {
                ("ED25519".to_owned(), 256, String::new())
            }
        }
        Algorithm::Rsa { .. } => {
            if let Some(rsa) = public_key.key_data().rsa() {
                let modulus = rsa.n().as_bytes();
                let bit_len = modulus.first().map_or(0, |first| {
                    (modulus.len() - 1) * 8 + (8 - first.leading_zeros() as usize)
                });
                let exponent = rsa
                    .e()
                    .as_bytes()
                    .iter()
                    .fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
                (
                    "RSA".to_owned(),
                    bit_len,
                    format!("Exponent e={exponent}, Modulus {} bytes", modulus.len()),
                )
            } else {
                ("RSA".to_owned(), blob.len() * 8, String::new())
            }
        }
        Algorithm::Ecdsa { curve } => {
            let bits = match curve {
                EcdsaCurve::NistP256 => 256,
                EcdsaCurve::NistP384 => 384,
                EcdsaCurve::NistP521 => 521,
            };
            let point_len = public_key
                .key_data()
                .ecdsa()
                .map_or(0, |key| key.as_sec1_bytes().len());
            (
                "ECDSA".to_owned(),
                bits,
                format!("Curve={}, Point Q={point_len} bytes", curve.as_str()),
            )
        }
        Algorithm::SkEd25519 => {
            if let Some(sk) = public_key.key_data().sk_ed25519() {
                (
                    "SK-ED25519".to_owned(),
                    256,
                    format!("FIDO2 Application={}", sk.application()),
                )
            } else {
                ("SK-ED25519".to_owned(), 256, String::new())
            }
        }
        Algorithm::SkEcdsaSha2NistP256 => {
            if let Some(sk) = public_key.key_data().sk_ecdsa_p256() {
                (
                    "SK-ECDSA".to_owned(),
                    256,
                    format!("FIDO2 Application={}", sk.application()),
                )
            } else {
                ("SK-ECDSA".to_owned(), 256, String::new())
            }
        }
        Algorithm::Dsa => {
            if let Some(dsa) = public_key.key_data().dsa() {
                let p = dsa.p().as_bytes();
                let bits = p.first().map_or(0, |first| {
                    (p.len() - 1) * 8 + (8 - first.leading_zeros() as usize)
                });
                ("DSA".to_owned(), bits, String::new())
            } else {
                ("DSA".to_owned(), 0, String::new())
            }
        }
        _ => ("SSH".to_owned(), blob.len() * 8, String::new()),
    }
}

fn format_rfc4716(blob: &[u8], comment: Option<&str>) -> String {
    let b64 = STANDARD.encode(blob);
    let mut lines = vec!["---- BEGIN SSH2 PUBLIC KEY ----".to_owned()];
    if let Some(c) = comment {
        lines.push(format!("Comment: \"{c}\""));
    }
    for chunk in b64.as_bytes().chunks(70) {
        lines.push(String::from_utf8_lossy(chunk).into_owned());
    }
    lines.push("---- END SSH2 PUBLIC KEY ----".to_owned());
    lines.join("\n")
}
