//! Recursive ASN.1 BER/DER/PEM TLV tree & OID inspector (`asn1-decode`) powered by `asn1-rs` & `oid-registry`.

use std::sync::OnceLock;

use asn1_rs::{Any, Class, FromBer, Oid, Tag};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use oid_registry::OidRegistry;
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Decodes arbitrary ASN.1 BER/DER binary structures from PEM, Base64, or Hex into an
/// annotated TLV tree with PKI / X.509 / RFC OID names backed by `asn1-rs` and `oid-registry`.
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

    fn accepts_binary_input(&self) -> bool {
        true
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

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(crate::tools::samples::SAMPLE_X509_PEM))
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

fn oid_registry() -> &'static OidRegistry<'static> {
    static REGISTRY: OnceLock<OidRegistry<'static>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        OidRegistry::default()
            .with_crypto()
            .with_x500()
            .with_x509()
            .with_nist_algs()
            .with_pkcs1()
            .with_pkcs7()
            .with_pkcs9()
            .with_pkcs12()
            .with_x962()
    })
}

fn decode_asn1_input(input: &ToolInput) -> ToolResult<Vec<u8>> {
    if matches!(input, ToolInput::File(_) | ToolInput::Bytes(_)) {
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
                .is_some_and(|t| *t == 0x30 || *t == 0x31 || (*t & 0x1f) > 0)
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
    let slice = bytes
        .get(start..)
        .ok_or_else(|| ToolError::InvalidInput("unexpected EOF reading ASN.1 element".into()))?;
    if slice.is_empty() {
        return Err(ToolError::InvalidInput(
            "unexpected EOF reading ASN.1 tag".into(),
        ));
    }

    let (rest, any) = Any::from_ber(slice).map_err(|e| {
        ToolError::InvalidInput(format!("invalid ASN.1 BER/DER at offset 0x{start:X}: {e}"))
    })?;
    let consumed = slice.len() - rest.len();
    let content = any.data;
    let content_len = content.len();
    let header_len = consumed.saturating_sub(content_len);
    let end = start + consumed;

    let class = any.header.class();
    let constructed = any.header.is_constructed();
    let tag = any.header.tag();
    let tag_name = format_tag_name(class, constructed, tag);

    let mut children = Vec::new();
    let mut summary = None;

    if constructed {
        // Note: For indefinite-length BER encodings, `any.data` excludes the trailing 00 00 EOC.
        let mut child_off = 0usize;
        while child_off < content.len() {
            let (mut child, next_rel) = parse_tlv(content, child_off, depth + 1, cancel)?;
            adjust_offsets(&mut child, start + header_len);
            children.push(child);
            child_off = next_rel;
        }
    } else if class == Class::Universal {
        summary = decode_universal_primitive(tag, content, depth, cancel, &mut children);
    } else if !content.is_empty() && content.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
        summary = Some(format!("\"{}\"", String::from_utf8_lossy(content)));
    } else {
        summary = Some(hex_preview(content));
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

fn adjust_offsets(node: &mut Asn1Node, base: usize) {
    node.offset += base;
    for child in &mut node.children {
        adjust_offsets(child, base);
    }
}

fn format_tag_name(class: Class, constructed: bool, tag: Tag) -> String {
    match class {
        Class::Universal => match tag {
            Tag::Boolean => "BOOLEAN".into(),
            Tag::Integer => "INTEGER".into(),
            Tag::BitString => "BIT STRING".into(),
            Tag::OctetString => "OCTET STRING".into(),
            Tag::Null => "NULL".into(),
            Tag::Oid => "OBJECT IDENTIFIER".into(),
            Tag::Enumerated => "ENUMERATED".into(),
            Tag::Utf8String => "UTF8String".into(),
            Tag::Sequence => "SEQUENCE".into(),
            Tag::Set => "SET".into(),
            Tag::NumericString => "NumericString".into(),
            Tag::PrintableString => "PrintableString".into(),
            Tag::T61String => "TeletexString".into(),
            Tag::Ia5String => "IA5String".into(),
            Tag::UtcTime => "UTCTime".into(),
            Tag::GeneralizedTime => "GeneralizedTime".into(),
            Tag::VisibleString => "VisibleString".into(),
            Tag::BmpString => "BMPString".into(),
            other => format!("UNIVERSAL({})", other.0),
        },
        Class::Application => format!("APPLICATION[{}]", tag.0),
        Class::ContextSpecific => {
            if constructed {
                format!("[{}] (constructed)", tag.0)
            } else {
                format!("[{}] (implicit)", tag.0)
            }
        }
        Class::Private => format!("PRIVATE[{}]", tag.0),
    }
}

fn decode_universal_primitive(
    tag: Tag,
    content: &[u8],
    depth: usize,
    cancel: &CancellationToken,
    children: &mut Vec<Asn1Node>,
) -> Option<String> {
    match tag {
        Tag::Boolean => Some(if content.first().copied().unwrap_or(0) != 0 {
            "TRUE".into()
        } else {
            "FALSE".into()
        }),
        Tag::Integer | Tag::Enumerated => {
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
        Tag::BitString => {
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
        Tag::OctetString => {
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
        Tag::Null => Some("null".into()),
        Tag::Oid => {
            let oid = Oid::new(content.into());
            let dotted = oid.to_id_string();
            let reg = oid_registry();
            if let Some(entry) = reg.get(&oid) {
                Some(format!("{dotted} ({})", entry.sn()))
            } else if let Some(name) = extra_oid_name(&dotted) {
                Some(format!("{dotted} ({name})"))
            } else {
                Some(dotted)
            }
        }
        Tag::Utf8String
        | Tag::PrintableString
        | Tag::T61String
        | Tag::Ia5String
        | Tag::NumericString
        | Tag::VisibleString => Some(format!("\"{}\"", String::from_utf8_lossy(content))),
        Tag::UtcTime | Tag::GeneralizedTime => Some(String::from_utf8_lossy(content).into_owned()),
        Tag::BmpString if content.len().is_multiple_of(2) => {
            let (pairs, _) = content.as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().map(|c| u16::from_be_bytes(*c)).collect();
            Some(format!("\"{}\"", String::from_utf16_lossy(&units)))
        }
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

/// Supplemental common PKI OIDs (e.g. RFC 8410 EdDSA / X25519) if absent from selected registry sets.
fn extra_oid_name(oid: &str) -> Option<&'static str> {
    Some(match oid {
        "1.3.101.110" => "X25519",
        "1.3.101.111" => "X448",
        "1.3.101.112" => "Ed25519",
        "1.3.101.113" => "Ed448",
        _ => return None,
    })
}
