//! Recursive ASN.1 BER/DER/PEM TLV tree & OID inspector (`asn1-decode`).

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Decodes arbitrary ASN.1 BER/DER binary structures from PEM, Base64, or Hex into an
/// annotated TLV tree with PKI / X.509 OID names.
pub struct Asn1DecodeTool;

impl Tool for Asn1DecodeTool {
    fn id(&self) -> &'static str {
        "asn1-decode"
    }

    fn name(&self) -> &'static str {
        "ASN.1 DER / PEM Inspector"
    }

    fn summary(&self) -> &'static str {
        "Decode ASN.1 BER/DER structures from PEM, Base64, or Hex into a readable TLV tree with OID names"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["asn1", "der-decode", "tlv"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "asn1",
            "der",
            "ber",
            "tlv",
            "oid",
            "pem",
            "x509",
            "pkcs",
            "certificate",
            "crypto",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "output",
            "Output Format",
            "Render indented human-readable TLV tree or structured JSON AST",
            vec!["tree", "json"],
            "tree",
        )]
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let bytes = decode_asn1_input(input)?;
        if bytes.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mut offset = 0usize;
        let mut nodes = Vec::new();
        while offset < bytes.len() {
            cancel.check()?;
            let (node, next_offset) = parse_tlv(&bytes, offset, 0, cancel)?;
            nodes.push(node);
            offset = next_offset;
        }

        let ast = Value::Array(nodes.iter().map(Asn1Node::to_json).collect());
        let output = options.get_str("output", "tree");
        if output == "json" {
            let text = serde_json::to_string_pretty(&ast)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput::with_structured(text, ast))
        } else {
            let mut lines = Vec::new();
            for node in &nodes {
                node.render_tree(0, &mut lines);
            }
            Ok(ToolOutput::with_structured(lines.join("\n"), ast))
        }
    }
}

fn decode_asn1_input(input: &ToolInput) -> ToolResult<Vec<u8>> {
    if let ToolInput::File(_) = input {
        let raw_bytes = input.try_to_bytes()?;
        if let Ok(text) = std::str::from_utf8(&raw_bytes) {
            if let Ok(parsed) = parse_text_asn1(text) {
                return Ok(parsed);
            }
        }
        return Ok(raw_bytes);
    }
    let raw = input.try_borrow_text()?;
    parse_text_asn1(&raw)
}

fn parse_text_asn1(raw: &str) -> ToolResult<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput("input is empty".to_owned()));
    }
    if trimmed.contains("-----BEGIN ") {
        let parsed = pem::parse(trimmed)
            .map_err(|e| ToolError::InvalidInput(format!("invalid PEM block: {e}")))?;
        return Ok(parsed.into_contents());
    }
    let hex_clean: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-')
        .collect();
    let hex_body = hex_clean
        .strip_prefix("0x")
        .or_else(|| hex_clean.strip_prefix("0X"))
        .unwrap_or(&hex_clean);
    if hex_body.len() >= 4
        && hex_body.len().is_multiple_of(2)
        && hex_body.bytes().all(|b| b.is_ascii_hexdigit())
    {
        if let Ok(b) = hex::decode(hex_body) {
            if b.first()
                .is_some_and(|t| *t == 0x30 || *t == 0x31 || (*t & 0x1F) > 0)
            {
                return Ok(b);
            }
        }
    }
    let b64: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    STANDARD
        .decode(&b64)
        .or_else(|_| STANDARD_NO_PAD.decode(&b64))
        .or_else(|_| URL_SAFE.decode(&b64))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&b64))
        .map_err(|_| {
            ToolError::InvalidInput(
                "input must be a PEM block, Base64 DER, or Hex-encoded ASN.1 bytes".into(),
            )
        })
}

struct Asn1Node {
    offset: usize,
    header_len: usize,
    content_len: usize,
    tag_name: String,
    value_summary: Option<String>,
    children: Vec<Asn1Node>,
}

impl Asn1Node {
    fn render_tree(&self, depth: usize, out: &mut Vec<String>) {
        let pad = "  ".repeat(depth);
        let summary = self
            .value_summary
            .as_deref()
            .map(|s| format!(": {s}"))
            .unwrap_or_default();
        out.push(format!(
            "{pad}[@{offset:04X} +{hl}+{cl}] {tag}{summary}",
            offset = self.offset,
            hl = self.header_len,
            cl = self.content_len,
            tag = self.tag_name
        ));
        for child in &self.children {
            child.render_tree(depth + 1, out);
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "offset": self.offset,
            "header_len": self.header_len,
            "content_len": self.content_len,
            "tag": self.tag_name,
            "value": self.value_summary,
            "children": self.children.iter().map(Asn1Node::to_json).collect::<Vec<_>>(),
        })
    }
}

fn parse_tlv(
    bytes: &[u8],
    start: usize,
    depth: usize,
    cancel: &CancellationToken,
) -> ToolResult<(Asn1Node, usize)> {
    cancel.check()?;
    if depth > 64 {
        return Err(ToolError::InvalidInput(
            "ASN.1 nesting depth exceeded 64".into(),
        ));
    }
    if start >= bytes.len() {
        return Err(ToolError::InvalidInput(
            "unexpected EOF reading ASN.1 tag".into(),
        ));
    }
    let tag_byte = bytes[start];
    let class = (tag_byte >> 6) & 0x03;
    let constructed = (tag_byte & 0x20) != 0;
    let mut tag_num = (tag_byte & 0x1F) as u32;
    let mut pos = start + 1;

    if tag_num == 0x1F {
        tag_num = 0;
        loop {
            let b = *bytes
                .get(pos)
                .ok_or_else(|| ToolError::InvalidInput("truncated high-tag ASN.1 header".into()))?;
            pos += 1;
            tag_num = (tag_num << 7) | (b & 0x7F) as u32;
            if (b & 0x80) == 0 {
                break;
            }
        }
    }

    let len_byte = *bytes
        .get(pos)
        .ok_or_else(|| ToolError::InvalidInput("truncated ASN.1 length byte".into()))?;
    pos += 1;
    let content_len: usize = if (len_byte & 0x80) == 0 {
        len_byte as usize
    } else {
        let count = (len_byte & 0x7F) as usize;
        if count == 0 || count > 4 {
            return Err(ToolError::InvalidInput(format!(
                "unsupported ASN.1 length encoding at offset 0x{start:X}"
            )));
        }
        if pos + count > bytes.len() {
            return Err(ToolError::InvalidInput(
                "truncated ASN.1 multi-byte length".into(),
            ));
        }
        let mut l = 0usize;
        for &b in &bytes[pos..pos + count] {
            l = (l << 8) | (b as usize);
        }
        pos += count;
        l
    };

    let header_len = pos - start;
    let end = pos
        .checked_add(content_len)
        .ok_or_else(|| ToolError::InvalidInput("ASN.1 length overflow".into()))?;
    if end > bytes.len() {
        return Err(ToolError::InvalidInput(format!(
            "ASN.1 element at 0x{start:X} declares {content_len} bytes, exceeding input length {}",
            bytes.len()
        )));
    }
    let content = &bytes[pos..end];
    let tag_name = format_tag_name(class, constructed, tag_num);

    let mut children = Vec::new();
    let mut summary = None;

    if constructed {
        let mut child_pos = pos;
        while child_pos < end {
            let (child, next_pos) = parse_tlv(bytes, child_pos, depth + 1, cancel)?;
            children.push(child);
            child_pos = next_pos;
        }
    } else if class == 0 {
        summary = decode_universal_primitive(tag_num, content, depth, cancel, &mut children);
    } else {
        // Context-specific / application primitive: show UTF-8 if printable else hex preview
        if !content.is_empty() && content.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            summary = Some(format!("\"{}\"", String::from_utf8_lossy(content)));
        } else {
            summary = Some(hex_preview(content));
        }
    }

    Ok((
        Asn1Node {
            offset: start,
            header_len,
            content_len,
            tag_name,
            value_summary: summary,
            children,
        },
        end,
    ))
}

fn format_tag_name(class: u8, constructed: bool, tag_num: u32) -> String {
    match class {
        0 => match tag_num {
            1 => "BOOLEAN".into(),
            2 => "INTEGER".into(),
            3 => "BIT STRING".into(),
            4 => "OCTET STRING".into(),
            5 => "NULL".into(),
            6 => "OBJECT IDENTIFIER".into(),
            10 => "ENUMERATED".into(),
            12 => "UTF8String".into(),
            16 => "SEQUENCE".into(),
            17 => "SET".into(),
            19 => "PrintableString".into(),
            20 => "TeletexString".into(),
            22 => "IA5String".into(),
            23 => "UTCTime".into(),
            24 => "GeneralizedTime".into(),
            30 => "BMPString".into(),
            other => format!("UNIVERSAL({other})"),
        },
        1 => format!("APPLICATION[{tag_num}]"),
        2 => {
            if constructed {
                format!("[{tag_num}] (constructed)")
            } else {
                format!("[{tag_num}] (implicit)")
            }
        }
        _ => format!("PRIVATE[{tag_num}]"),
    }
}

fn decode_universal_primitive(
    tag_num: u32,
    content: &[u8],
    depth: usize,
    cancel: &CancellationToken,
    children: &mut Vec<Asn1Node>,
) -> Option<String> {
    match tag_num {
        1 => Some(if content.first().copied().unwrap_or(0) != 0 {
            "TRUE".into()
        } else {
            "FALSE".into()
        }),
        2 | 10 => {
            if content.len() <= 8 {
                let mut val: i128 = if content.first().is_some_and(|b| (b & 0x80) != 0) {
                    -1
                } else {
                    0
                };
                for &b in content {
                    val = (val << 8) | (b as i128);
                }
                Some(format!("{val} (0x{})", hex::encode_upper(content)))
            } else {
                Some(format!(
                    "({} bits) {}",
                    content.len() * 8,
                    hex_preview(content)
                ))
            }
        }
        3 => {
            if content.is_empty() {
                return Some("(empty)".into());
            }
            let unused = content[0];
            let payload = &content[1..];
            // Try decoding encapsulated DER inside BIT STRING (e.g. SubjectPublicKeyInfo)
            if unused == 0 && payload.first() == Some(&0x30) {
                if let Ok((node, consumed)) = parse_tlv(payload, 0, depth + 1, cancel) {
                    if consumed == payload.len() {
                        children.push(node);
                        return Some(format!("({} bits, encapsulates DER)", payload.len() * 8));
                    }
                }
            }
            Some(format!(
                "({} bits, unused={unused}) {}",
                payload.len() * 8 - (unused as usize).min(payload.len() * 8),
                hex_preview(payload)
            ))
        }
        4 => {
            // Try decoding encapsulated DER inside OCTET STRING (e.g. X.509 Extensions)
            if matches!(content.first(), Some(0x30 | 0x31 | 0x04)) {
                if let Ok((node, consumed)) = parse_tlv(content, 0, depth + 1, cancel) {
                    if consumed == content.len() {
                        children.push(node);
                        return Some(format!("({} bytes, encapsulates DER)", content.len()));
                    }
                }
            }
            Some(format!(
                "({} bytes) {}",
                content.len(),
                hex_preview(content)
            ))
        }
        5 => Some("null".into()),
        6 => {
            let oid = decode_oid(content);
            match oid_name(&oid) {
                Some(name) => Some(format!("{oid} ({name})")),
                None => Some(oid),
            }
        }
        12 | 19 | 20 | 22 => Some(format!("\"{}\"", String::from_utf8_lossy(content))),
        23 | 24 => Some(String::from_utf8_lossy(content).into_owned()),
        _ => Some(hex_preview(content)),
    }
}

fn hex_preview(bytes: &[u8]) -> String {
    if bytes.len() <= 24 {
        hex::encode_upper(bytes)
    } else {
        format!(
            "{}… ({} bytes)",
            hex::encode_upper(&bytes[..24]),
            bytes.len()
        )
    }
}

fn decode_oid(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let first = bytes[0];
    let (a, b) = if first < 40 {
        (0u32, first as u32)
    } else if first < 80 {
        (1u32, (first - 40) as u32)
    } else {
        (2u32, (first - 80) as u32)
    };
    let mut arcs = vec![a.to_string(), b.to_string()];
    let mut val: u128 = 0;
    for &byte in &bytes[1..] {
        val = (val << 7) | (byte & 0x7F) as u128;
        if (byte & 0x80) == 0 {
            arcs.push(val.to_string());
            val = 0;
        }
    }
    arcs.join(".")
}

fn oid_name(oid: &str) -> Option<&'static str> {
    Some(match oid {
        "1.2.840.113549.1.1.1" => "rsaEncryption",
        "1.2.840.113549.1.1.5" => "sha1WithRSAEncryption",
        "1.2.840.113549.1.1.11" => "sha256WithRSAEncryption",
        "1.2.840.113549.1.1.12" => "sha384WithRSAEncryption",
        "1.2.840.113549.1.1.13" => "sha512WithRSAEncryption",
        "1.2.840.113549.1.1.10" => "rsassaPSS",
        "1.2.840.10045.2.1" => "ecPublicKey",
        "1.2.840.10045.3.1.7" => "prime256v1 (P-256)",
        "1.3.132.0.34" => "secp384r1 (P-384)",
        "1.3.132.0.35" => "secp521r1 (P-521)",
        "1.2.840.10045.4.3.2" => "ecdsa-with-SHA256",
        "1.2.840.10045.4.3.3" => "ecdsa-with-SHA384",
        "1.3.101.110" => "X25519",
        "1.3.101.112" => "Ed25519",
        "1.3.101.113" => "Ed448",
        "2.5.4.3" => "commonName (CN)",
        "2.5.4.6" => "countryName (C)",
        "2.5.4.7" => "localityName (L)",
        "2.5.4.8" => "stateOrProvinceName (ST)",
        "2.5.4.10" => "organizationName (O)",
        "2.5.4.11" => "organizationalUnitName (OU)",
        "2.5.29.14" => "subjectKeyIdentifier",
        "2.5.29.15" => "keyUsage",
        "2.5.29.17" => "subjectAltName (SAN)",
        "2.5.29.19" => "basicConstraints",
        "2.5.29.35" => "authorityKeyIdentifier",
        "2.5.29.37" => "extKeyUsage",
        "1.3.6.1.5.5.7.3.1" => "serverAuth",
        "1.3.6.1.5.5.7.3.2" => "clientAuth",
        "1.3.6.1.5.5.7.3.3" => "codeSigning",
        "2.16.840.1.101.3.4.2.1" => "sha256",
        "2.16.840.1.101.3.4.2.2" => "sha384",
        "2.16.840.1.101.3.4.2.3" => "sha512",
        "1.2.840.113549.1.9.1" => "emailAddress",
        "1.2.840.113549.1.9.14" => "extensionRequest",
        _ => return None,
    })
}
