//! OpenSSH public key & `known_hosts` inspector, fingerprint & Drunken Bishop Randomart (`ssh-key`).

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use md5::Md5;
use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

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
        let sha256_bytes = Sha256::digest(&parsed.blob);
        let sha256_fp = format!("SHA256:{}", STANDARD_NO_PAD.encode(sha256_bytes));

        let md5_bytes = Md5::digest(&parsed.blob);
        let md5_fp = format!(
            "MD5:{}",
            md5_bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        );

        let randomart = render_randomart(&sha256_bytes, &parsed.short_label, parsed.bits);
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
}

fn parse_openssh_key(raw: &str) -> ToolResult<ParsedSshKey> {
    let trimmed = raw.trim();
    // Support RFC 4716 SSH2 public key block as input too
    if trimmed.contains("---- BEGIN SSH2 PUBLIC KEY ----") {
        let mut comment = None;
        let mut b64 = String::new();
        for line in trimmed.lines() {
            let t = line.trim();
            if t.starts_with("----") {
                continue;
            }
            if let Some(rest) = t.strip_prefix("Comment:") {
                comment = Some(rest.trim().trim_matches('"').to_owned());
            } else if !t.contains(':') {
                b64.push_str(t);
            }
        }
        let blob = STANDARD
            .decode(&b64)
            .map_err(|e| ToolError::InvalidInput(format!("invalid RFC 4716 Base64: {e}")))?;
        return parse_blob_metadata(blob, None, comment);
    }

    let first_line = trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or(ToolError::InvalidInput("input is empty".to_owned()))?;

    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err(ToolError::InvalidInput(
            "expected OpenSSH public key (`ssh-ed25519 AAAA... [comment]`) or known_hosts line"
                .into(),
        ));
    }

    let is_key_type = |s: &str| {
        s.starts_with("ssh-")
            || s.starts_with("ecdsa-sha2-")
            || s.starts_with("sk-ssh-")
            || s.starts_with("sk-ecdsa-")
    };

    let (host_pattern, _declared_type, b64_part, comment) = if is_key_type(parts[0]) {
        let c = (parts.len() > 2).then(|| parts[2..].join(" "));
        (None, parts[0], parts[1], c)
    } else if parts.len() >= 3 && is_key_type(parts[1]) {
        let c = (parts.len() > 3).then(|| parts[3..].join(" "));
        (Some(parts[0].to_owned()), parts[1], parts[2], c)
    } else {
        return Err(ToolError::InvalidInput(format!(
            "unrecognized OpenSSH key prefix `{}`",
            parts[0]
        )));
    };

    let blob = STANDARD
        .decode(b64_part)
        .or_else(|_| STANDARD_NO_PAD.decode(b64_part))
        .map_err(|e| ToolError::InvalidInput(format!("invalid OpenSSH key Base64: {e}")))?;

    parse_blob_metadata(blob, host_pattern, comment)
}

fn read_ssh_string(blob: &[u8], pos: &mut usize) -> ToolResult<Vec<u8>> {
    if *pos + 4 > blob.len() {
        return Err(ToolError::InvalidInput(
            "truncated OpenSSH wire string".into(),
        ));
    }
    let len =
        u32::from_be_bytes([blob[*pos], blob[*pos + 1], blob[*pos + 2], blob[*pos + 3]]) as usize;
    *pos += 4;
    if *pos + len > blob.len() {
        return Err(ToolError::InvalidInput(
            "OpenSSH wire string exceeds blob length".into(),
        ));
    }
    let out = blob[*pos..*pos + len].to_vec();
    *pos += len;
    Ok(out)
}

fn parse_blob_metadata(
    blob: Vec<u8>,
    host_pattern: Option<String>,
    comment: Option<String>,
) -> ToolResult<ParsedSshKey> {
    let mut pos = 0;
    let algo_bytes = read_ssh_string(&blob, &mut pos)?;
    let key_type = String::from_utf8_lossy(&algo_bytes).into_owned();

    let (short_label, bits, details) = match key_type.as_str() {
        "ssh-ed25519" => {
            let pk = read_ssh_string(&blob, &mut pos)?;
            (
                "ED25519".to_owned(),
                256,
                format!("Public key hex: {}", hex::encode(&pk)),
            )
        }
        "ssh-rsa" => {
            let e = read_ssh_string(&blob, &mut pos)?;
            let n = read_ssh_string(&blob, &mut pos)?;
            // Strip leading 0x00 sign byte when counting RSA modulus bits
            let trimmed_n = n
                .iter()
                .skip_while(|&&b| b == 0)
                .copied()
                .collect::<Vec<_>>();
            let bit_len = if let Some(&first) = trimmed_n.first() {
                (trimmed_n.len() - 1) * 8 + (8 - first.leading_zeros() as usize)
            } else {
                0
            };
            let exp_val = e.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64);
            (
                "RSA".to_owned(),
                bit_len,
                format!("Exponent e={exp_val}, Modulus {} bytes", trimmed_n.len()),
            )
        }
        t if t.starts_with("ecdsa-sha2-") => {
            let curve = String::from_utf8_lossy(&read_ssh_string(&blob, &mut pos)?).into_owned();
            let q = read_ssh_string(&blob, &mut pos)?;
            let bits = match curve.as_str() {
                "nistp256" => 256,
                "nistp384" => 384,
                "nistp521" => 521,
                _ => q.len() * 4,
            };
            (
                "ECDSA".to_owned(),
                bits,
                format!("Curve={curve}, Point Q={} bytes", q.len()),
            )
        }
        t if t.starts_with("sk-ssh-ed25519") => {
            let _pk = read_ssh_string(&blob, &mut pos)?;
            let app = String::from_utf8_lossy(&read_ssh_string(&blob, &mut pos)?).into_owned();
            (
                "SK-ED25519".to_owned(),
                256,
                format!("FIDO2 Application={app}"),
            )
        }
        _ => ("SSH".to_owned(), blob.len() * 8, String::new()),
    };

    Ok(ParsedSshKey {
        key_type,
        short_label,
        bits,
        host_pattern,
        comment,
        blob,
        details,
    })
}

/// Classic OpenSSH Drunken Bishop ASCII Randomart visualization.
fn render_randomart(digest: &[u8], label: &str, bits: usize) -> String {
    const W: usize = 17;
    const H: usize = 9;
    const SYMBOLS: &[u8] = b" .o+=*BOX@%&#/^SE";

    let mut field = [[0u8; W]; H];
    let mut x: isize = (W / 2) as isize;
    let mut y: isize = (H / 2) as isize;
    let start_x = x as usize;
    let start_y = y as usize;

    for &byte in digest {
        let mut b = byte;
        for _ in 0..4 {
            let dx = if (b & 0x01) != 0 { 1 } else { -1 };
            let dy = if (b & 0x02) != 0 { 1 } else { -1 };
            x = (x + dx).clamp(0, (W - 1) as isize);
            y = (y + dy).clamp(0, (H - 1) as isize);
            if field[y as usize][x as usize] < 14 {
                field[y as usize][x as usize] += 1;
            }
            b >>= 2;
        }
    }
    field[start_y][start_x] = 15; // 'S'
    field[y as usize][x as usize] = 16; // 'E'

    let title = format!("[{label} {bits}]");
    let top_pad = W.saturating_sub(title.len());
    let left_dashes = top_pad / 2;
    let right_dashes = top_pad - left_dashes;

    let mut out = Vec::with_capacity(H + 2);
    out.push(format!(
        "+{}{}{}+",
        "-".repeat(left_dashes),
        title,
        "-".repeat(right_dashes)
    ));
    for row in &field {
        let mut line = String::with_capacity(W + 2);
        line.push('|');
        for &cell in row {
            line.push(SYMBOLS[cell as usize] as char);
        }
        line.push('|');
        out.push(line);
    }
    let foot = "[SHA256]";
    let fpad = W.saturating_sub(foot.len());
    let fl = fpad / 2;
    let fr = fpad - fl;
    out.push(format!("+{}{}{}+", "-".repeat(fl), foot, "-".repeat(fr)));
    out.join("\n")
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
