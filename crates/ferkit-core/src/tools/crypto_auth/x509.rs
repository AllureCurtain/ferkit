//! X.509 PEM (single or certificate chain) & Base64/Hex DER Certificate Inspector (`x509-decode`).

use std::net::{Ipv4Addr, Ipv6Addr};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use x509_parser::extensions::GeneralName;
use x509_parser::pem::Pem;
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::ToolOptions;
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::decode_hex_clean;

/// Parses X.509 PEM certificates (including full chains) or Base64/Hex DER certificates offline.
pub struct X509DecodeTool;

impl Tool for X509DecodeTool {
    fn id(&self) -> &'static str {
        "x509-decode"
    }

    fn name(&self) -> &'static str {
        "X.509 SSL Certificate Inspector"
    }

    fn summary(&self) -> &'static str {
        "Decode PEM chains or DER X.509 certificates offline: Subject, Issuer, SANs, validity & SHA-256 fingerprint"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["x509", "cert", "pem"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "x509",
            "pem",
            "der",
            "ssl",
            "tls",
            "certificate",
            "san",
            "issuer",
            "expiry",
            "chain",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        if sample.contains("-----BEGIN CERTIFICATE-----") {
            Confidence::new(0.99)
        } else {
            Confidence::NONE
        }
    }

    fn detect_bytes(&self, header: &[u8]) -> Confidence {
        if header.len() >= 4 && header[0] == 0x30 && header[1] == 0x82 {
            let len = u16::from_be_bytes([header[2], header[3]]) as usize;
            if len >= 64 {
                return Confidence::new(0.72);
            }
        }
        Confidence::NONE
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
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput(
                "empty certificate input".to_owned(),
            ));
        }

        let der_blocks: Vec<Vec<u8>> = if trimmed.contains("-----BEGIN ") {
            let mut blocks = Vec::new();
            for item in Pem::iter_from_buffer(trimmed.as_bytes()) {
                cancel.check()?;
                let pem = item.map_err(|e| {
                    ToolError::InvalidInput(format!("invalid PEM certificate block: {e}"))
                })?;
                if pem.label.eq_ignore_ascii_case("CERTIFICATE")
                    || pem.label.eq_ignore_ascii_case("X509 CERTIFICATE")
                    || pem.label.eq_ignore_ascii_case("TRUSTED CERTIFICATE")
                {
                    blocks.push(pem.contents);
                }
            }
            if blocks.is_empty() {
                return Err(ToolError::InvalidInput(
                    "no `CERTIFICATE` PEM blocks found in input".to_owned(),
                ));
            }
            blocks
        } else {
            // Try Base64 DER or Hex DER
            let cleaned_b64: String = trimmed
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect();
            let der = STANDARD
                .decode(&cleaned_b64)
                .or_else(|_| decode_hex_clean(trimmed).map_err(|_| base64::DecodeError::InvalidPadding))
                .map_err(|_| {
                    ToolError::InvalidInput(
                        "expected PEM (`-----BEGIN CERTIFICATE-----`), Base64 DER, or Hex DER certificate"
                            .to_owned(),
                    )
                })?;
            vec![der]
        };

        let mut parsed_certs = Vec::with_capacity(der_blocks.len());
        for (idx, der) in der_blocks.iter().enumerate() {
            cancel.check()?;
            let (_, cert) = X509Certificate::from_der(der).map_err(|e| {
                ToolError::InvalidInput(format!(
                    "invalid X.509 DER structure at certificate #{}: {e}",
                    idx + 1
                ))
            })?;
            parsed_certs.push(cert_to_json(&cert, der));
        }

        let structured = if parsed_certs.len() == 1 {
            let mut single = parsed_certs.pop().unwrap_or(Value::Null);
            if let Some(obj) = single.as_object_mut() {
                obj.insert("chain_length".to_owned(), json!(1));
            }
            single
        } else {
            let mut leaf = parsed_certs[0].clone();
            if let Some(obj) = leaf.as_object_mut() {
                obj.insert("chain_length".to_owned(), json!(parsed_certs.len()));
                obj.insert("chain".to_owned(), Value::Array(parsed_certs));
            }
            leaf
        };

        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn cert_to_json(cert: &X509Certificate<'_>, der: &[u8]) -> Value {
    let fingerprint_bytes = Sha256::digest(der);
    let sha256_fp = fingerprint_bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");

    let mut san_dns = Vec::new();
    let mut san_ips = Vec::new();
    let mut san_uris = Vec::new();
    if let Ok(Some(san_ext)) = cert.subject_alternative_name() {
        for gn in &san_ext.value.general_names {
            match gn {
                GeneralName::DNSName(d) => san_dns.push((*d).to_owned()),
                GeneralName::URI(u) => san_uris.push((*u).to_owned()),
                GeneralName::IPAddress(bytes) => {
                    if bytes.len() == 4 {
                        san_ips.push(
                            Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string(),
                        );
                    } else if bytes.len() == 16 {
                        let mut arr = [0u8; 16];
                        arr.copy_from_slice(bytes);
                        san_ips.push(Ipv6Addr::from(arr).to_string());
                    }
                }
                _ => {}
            }
        }
    }

    let not_before_ts = cert.validity().not_before.timestamp();
    let not_after_ts = cert.validity().not_after.timestamp();
    let now_ts = Utc::now().timestamp();
    let remaining_days = (not_after_ts - now_ts) as f64 / 86_400.0;

    let sig_oid = cert.signature_algorithm.algorithm.to_id_string();
    let pub_oid = cert.public_key().algorithm.algorithm.to_id_string();

    json!({
        "subject": cert.subject().to_string(),
        "issuer": cert.issuer().to_string(),
        "serial_hex": cert.raw_serial_as_string(),
        "version": cert.version().0 + 1,
        "is_ca": cert.is_ca(),
        "signature_algorithm": oid_friendly_name(&sig_oid).unwrap_or(sig_oid.as_str()),
        "signature_algorithm_oid": sig_oid,
        "public_key_algorithm": oid_friendly_name(&pub_oid).unwrap_or(pub_oid.as_str()),
        "public_key_algorithm_oid": pub_oid,
        "validity": {
            "not_before_utc": Utc.timestamp_opt(not_before_ts, 0).single().map(|d| d.to_rfc3339()),
            "not_after_utc": Utc.timestamp_opt(not_after_ts, 0).single().map(|d| d.to_rfc3339()),
            "is_valid_now": now_ts >= not_before_ts && now_ts <= not_after_ts,
            "days_remaining": (remaining_days * 10.0).round() / 10.0,
        },
        "subject_alt_names": {
            "dns": san_dns,
            "ips": san_ips,
            "uris": san_uris,
        },
        "sha256_fingerprint": sha256_fp,
    })
}

fn oid_friendly_name(oid: &str) -> Option<&'static str> {
    match oid {
        "1.2.840.113549.1.1.1" => Some("rsaEncryption"),
        "1.2.840.113549.1.1.4" => Some("md5WithRSAEncryption"),
        "1.2.840.113549.1.1.5" => Some("sha1WithRSAEncryption"),
        "1.2.840.113549.1.1.10" => Some("rsassaPss"),
        "1.2.840.113549.1.1.11" => Some("sha256WithRSAEncryption"),
        "1.2.840.113549.1.1.12" => Some("sha384WithRSAEncryption"),
        "1.2.840.113549.1.1.13" => Some("sha512WithRSAEncryption"),
        "1.2.840.10045.2.1" => Some("id-ecPublicKey"),
        "1.2.840.10045.4.3.2" => Some("ecdsa-with-SHA256"),
        "1.2.840.10045.4.3.3" => Some("ecdsa-with-SHA384"),
        "1.2.840.10045.4.3.4" => Some("ecdsa-with-SHA512"),
        "1.3.101.110" => Some("X25519"),
        "1.3.101.112" => Some("Ed25519"),
        "1.3.101.113" => Some("Ed448"),
        _ => None,
    }
}
