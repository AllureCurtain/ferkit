//! PEM <-> JWK/JWKS Converter, RFC 7638 Thumbprint & PEM/CSR Inspector (`pem-jwk`).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{SigningKey, VerifyingKey};
use pkcs8::{DecodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PrivateKey, PublicKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use spki::{DecodePublicKey, EncodePublicKey};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts public/private PEM keys (RSA, EC P-256, EC P-384, Ed25519) into JWK / JWKS with
/// RFC 7638 SHA-256 thumbprints, converts JWK back to SPKI PEM, or inspects arbitrary PEM/CSR blocks.
pub struct PemJwkTool;

impl Tool for PemJwkTool {
    fn id(&self) -> &'static str {
        "pem-jwk"
    }

    fn name(&self) -> &'static str {
        "PEM <-> JWK / JWKS & CSR Inspector"
    }

    fn summary(&self) -> &'static str {
        "Convert RSA/EC/Ed25519 PEM keys to JWK/JWKS with RFC 7638 thumbprints, JWK to PEM, or inspect PEM/CSR"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jwk", "jwks", "pem-to-jwk", "jwk-to-pem", "csr-decode"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "pem",
            "jwk",
            "jwks",
            "thumbprint",
            "rfc7638",
            "csr",
            "rsa",
            "ecdsa",
            "ed25519",
            "spki",
            "pkcs8",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Auto-detect PEM vs JWK, or explicitly convert / inspect",
                vec!["auto", "pem-to-jwk", "pem-to-jwks", "jwk-to-pem", "inspect-pem"],
                "auto",
            ),
            OptionSpec::text_opt(
                "kid",
                "Key ID (kid)",
                "Optional `kid` field for generated JWK (defaults to RFC 7638 thumbprint when empty)",
                "",
            )
            .as_compact(),
        ]
    }

    fn detect(&self, input: &str) -> Confidence {
        let t = input.trim();
        if t.contains("-----BEGIN PUBLIC KEY-----")
            || t.contains("-----BEGIN PRIVATE KEY-----")
            || t.contains("-----BEGIN RSA PUBLIC KEY-----")
            || t.contains("-----BEGIN RSA PRIVATE KEY-----")
            || t.contains("-----BEGIN EC PRIVATE KEY-----")
            || t.contains("-----BEGIN CERTIFICATE REQUEST-----")
            || t.contains("-----BEGIN NEW CERTIFICATE REQUEST-----")
        {
            return Confidence::new(0.90);
        }
        if t.starts_with('{')
            && t.ends_with('}')
            && t.contains("\"kty\"")
            && (t.contains("\"crv\"") || t.contains("\"n\"") || t.contains("\"k\""))
        {
            return Confidence::new(0.94);
        }
        Confidence::NONE
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "auto") {
            "jwk-to-pem" => (Some("json"), None),
            _ => (None, Some("json")),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "auto") {
            "jwk-to-pem" => "pem",
            _ => "json",
        }
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "auto") {
            "pem-to-jwk" | "pem-to-jwks" => Some("jwk-to-pem"),
            "jwk-to-pem" => Some("pem-to-jwk"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            crate::tools::samples::SAMPLE_ED25519_PUBLIC_PEM,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let trimmed = raw.trim();
        let mode_opt = options.get_str("mode", "auto");
        let kid_override = options.get_str("kid", "").trim();

        let mode = if mode_opt == "auto" {
            if trimmed.starts_with('{') {
                "jwk-to-pem"
            } else if trimmed.contains("CERTIFICATE REQUEST") {
                "inspect-pem"
            } else {
                "pem-to-jwk"
            }
        } else {
            mode_opt
        };

        match mode {
            "pem-to-jwk" | "pem-to-jwks" => {
                let mut jwk = pem_to_public_jwk(trimmed)?;
                let thumbprint = jwk_rfc7638_thumbprint(&jwk)?;
                let kid = if kid_override.is_empty() {
                    thumbprint.clone()
                } else {
                    kid_override.to_owned()
                };
                if let Some(map) = jwk.as_object_mut() {
                    map.insert("kid".to_owned(), Value::String(kid.clone()));
                }
                let out_val = if mode == "pem-to-jwks" {
                    json!({ "keys": [jwk.clone()] })
                } else {
                    jwk.clone()
                };
                let pretty = serde_json::to_string_pretty(&out_val)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(
                    pretty,
                    json!({
                        "mode": mode,
                        "kid": kid,
                        "thumbprint_sha256": thumbprint,
                        "jwk": jwk,
                    }),
                ))
            }
            "jwk-to-pem" => {
                let val: Value = serde_json::from_str(trimmed)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid JWK/JWKS JSON: {e}")))?;
                let keys: Vec<&Value> = if let Some(arr) = val.get("keys").and_then(Value::as_array)
                {
                    arr.iter().collect()
                } else {
                    vec![&val]
                };
                if keys.is_empty() {
                    return Err(ToolError::InvalidInput("JWKS contains no keys".to_owned()));
                }
                let mut pems = Vec::with_capacity(keys.len());
                let mut thumbprints = Vec::with_capacity(keys.len());
                for key in keys {
                    let pem_str = jwk_to_spki_pem(key)?;
                    let tp = jwk_rfc7638_thumbprint(key)?;
                    pems.push(pem_str.trim_end().to_owned());
                    thumbprints.push(tp);
                }
                let combined = pems.join("\n\n");
                Ok(ToolOutput::with_structured(
                    combined,
                    json!({
                        "mode": "jwk-to-pem",
                        "key_count": pems.len(),
                        "thumbprints_sha256": thumbprints,
                    }),
                ))
            }
            "inspect-pem" => inspect_pem_blocks(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn pem_to_public_jwk(pem_str: &str) -> ToolResult<Value> {
    // 1. Try Ed25519 SPKI or PKCS#8
    if let Ok(vk) = VerifyingKey::from_public_key_pem(pem_str) {
        return Ok(json!({
            "kty": "OKP",
            "crv": "Ed25519",
            "x": URL_SAFE_NO_PAD.encode(vk.as_bytes()),
        }));
    }
    if let Ok(sk) = SigningKey::from_pkcs8_pem(pem_str) {
        let vk = sk.verifying_key();
        return Ok(json!({
            "kty": "OKP",
            "crv": "Ed25519",
            "x": URL_SAFE_NO_PAD.encode(vk.as_bytes()),
        }));
    }

    // 2. Try ECDSA P-256 SPKI or PKCS#8
    if let Ok(pk) = p256::PublicKey::from_public_key_pem(pem_str) {
        return ec_sec1_to_jwk("P-256", 32, &pk.to_sec1_bytes());
    }
    if let Ok(sk) = p256::SecretKey::from_pkcs8_pem(pem_str) {
        return ec_sec1_to_jwk("P-256", 32, &sk.public_key().to_sec1_bytes());
    }

    // 3. Try ECDSA P-384 SPKI or PKCS#8
    if let Ok(pk) = p384::PublicKey::from_public_key_pem(pem_str) {
        return ec_sec1_to_jwk("P-384", 48, &pk.to_sec1_bytes());
    }
    if let Ok(sk) = p384::SecretKey::from_pkcs8_pem(pem_str) {
        return ec_sec1_to_jwk("P-384", 48, &sk.public_key().to_sec1_bytes());
    }

    // 4. Try RSA SPKI or PKCS#8
    if let Ok(pk) = PublicKey::from_public_key_pem(pem_str) {
        return Ok(rsa_pub_to_jwk(&pk));
    }
    if let Ok(sk) = PrivateKey::from_pkcs8_pem(pem_str) {
        return Ok(rsa_pub_to_jwk(&sk.to_public_key()));
    }

    Err(ToolError::InvalidInput(
        "could not parse PEM as Ed25519, EC P-256, EC P-384, or RSA SPKI/PKCS#8 key".to_owned(),
    ))
}

fn ec_sec1_to_jwk(crv: &str, coord_len: usize, sec1: &[u8]) -> ToolResult<Value> {
    if sec1.len() != 1 + 2 * coord_len || sec1[0] != 0x04 {
        return Err(ToolError::Execution(format!(
            "unexpected SEC1 uncompressed point length ({}) for {crv}",
            sec1.len()
        )));
    }
    let x = &sec1[1..1 + coord_len];
    let y = &sec1[1 + coord_len..];
    Ok(json!({
        "kty": "EC",
        "crv": crv,
        "x": URL_SAFE_NO_PAD.encode(x),
        "y": URL_SAFE_NO_PAD.encode(y),
    }))
}

fn rsa_pub_to_jwk(pk: &PublicKey) -> Value {
    let n_raw = pk.n_bytes();
    let e_raw = pk.e_bytes();
    let n_bytes = strip_leading_zero(&n_raw);
    let e_bytes = strip_leading_zero(&e_raw);
    json!({
        "kty": "RSA",
        "n": URL_SAFE_NO_PAD.encode(n_bytes),
        "e": URL_SAFE_NO_PAD.encode(e_bytes),
    })
}

fn strip_leading_zero(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b != 0) {
        Some(pos) => &bytes[pos..],
        None => &[0u8],
    }
}

fn jwk_to_spki_pem(jwk: &Value) -> ToolResult<String> {
    let kty = jwk
        .get("kty")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::InvalidInput("JWK missing `kty` field".to_owned()))?;

    match kty {
        "OKP" => {
            let crv = jwk.get("crv").and_then(Value::as_str).unwrap_or("");
            if crv != "Ed25519" {
                return Err(ToolError::InvalidInput(format!(
                    "unsupported OKP curve `{crv}` (supported: Ed25519)"
                )));
            }
            let x_raw = decode_jwk_b64(jwk, "x")?;
            let arr: [u8; 32] = x_raw
                .try_into()
                .map_err(|_| ToolError::InvalidInput("Ed25519 `x` must be 32 bytes".to_owned()))?;
            let vk = VerifyingKey::from_bytes(&arr)
                .map_err(|e| ToolError::InvalidInput(format!("invalid Ed25519 public key: {e}")))?;
            vk.to_public_key_pem(LineEnding::LF)
                .map_err(|e| ToolError::Execution(format!("SPKI encode failed: {e}")))
        }
        "EC" => {
            let crv = jwk
                .get("crv")
                .and_then(Value::as_str)
                .ok_or_else(|| ToolError::InvalidInput("EC JWK missing `crv`".to_owned()))?;
            let x = decode_jwk_b64(jwk, "x")?;
            let y = decode_jwk_b64(jwk, "y")?;
            match crv {
                "P-256" => {
                    let sec1 = build_sec1_point(&x, &y, 32)?;
                    let pk = p256::PublicKey::from_sec1_bytes(&sec1).map_err(|e| {
                        ToolError::InvalidInput(format!("invalid P-256 JWK point: {e}"))
                    })?;
                    pk.to_public_key_pem(LineEnding::LF)
                        .map_err(|e| ToolError::Execution(format!("SPKI encode failed: {e}")))
                }
                "P-384" => {
                    let sec1 = build_sec1_point(&x, &y, 48)?;
                    let pk = p384::PublicKey::from_sec1_bytes(&sec1).map_err(|e| {
                        ToolError::InvalidInput(format!("invalid P-384 JWK point: {e}"))
                    })?;
                    pk.to_public_key_pem(LineEnding::LF)
                        .map_err(|e| ToolError::Execution(format!("SPKI encode failed: {e}")))
                }
                other => Err(ToolError::InvalidInput(format!(
                    "unsupported EC curve `{other}` (supported: P-256, P-384)"
                ))),
            }
        }
        "RSA" => {
            let n_bytes = decode_jwk_b64(jwk, "n")?;
            let e_bytes = decode_jwk_b64(jwk, "e")?;
            let n = BoxedUint::from_be_slice_vartime(&n_bytes);
            let e = BoxedUint::from_be_slice_vartime(&e_bytes);
            let pk = PublicKey::new(n, e)
                .map_err(|err| ToolError::InvalidInput(format!("invalid RSA JWK: {err}")))?;
            pk.to_public_key_pem(LineEnding::LF)
                .map_err(|err| ToolError::Execution(format!("SPKI encode failed: {err}")))
        }
        other => Err(ToolError::InvalidInput(format!(
            "unsupported JWK key type `{other}` (supported: RSA, EC, OKP)"
        ))),
    }
}

fn build_sec1_point(x: &[u8], y: &[u8], coord_len: usize) -> ToolResult<Vec<u8>> {
    if x.len() > coord_len || y.len() > coord_len {
        return Err(ToolError::InvalidInput(format!(
            "EC coordinate length exceeds {coord_len} bytes"
        )));
    }
    let mut sec1 = vec![0u8; 1 + 2 * coord_len];
    sec1[0] = 0x04;
    sec1[1 + (coord_len - x.len())..1 + coord_len].copy_from_slice(x);
    sec1[1 + coord_len + (coord_len - y.len())..].copy_from_slice(y);
    Ok(sec1)
}

fn decode_jwk_b64(jwk: &Value, field: &str) -> ToolResult<Vec<u8>> {
    let s = jwk
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::InvalidInput(format!("JWK missing `{field}` field")))?;
    URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|e| ToolError::InvalidInput(format!("invalid Base64URL in JWK `{field}`: {e}")))
}

/// Computes the RFC 7638 canonical JWK SHA-256 thumbprint.
fn jwk_rfc7638_thumbprint(jwk: &Value) -> ToolResult<String> {
    let kty = jwk
        .get("kty")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::InvalidInput("JWK missing `kty`".to_owned()))?;
    let get = |k: &str| -> ToolResult<&str> {
        jwk.get(k)
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidInput(format!("JWK missing required member `{k}`")))
    };
    let canonical = match kty {
        "RSA" => format!(r#"{{"e":"{}","kty":"RSA","n":"{}"}}"#, get("e")?, get("n")?),
        "EC" => format!(
            r#"{{"crv":"{}","kty":"EC","x":"{}","y":"{}"}}"#,
            get("crv")?,
            get("x")?,
            get("y")?
        ),
        "OKP" => format!(
            r#"{{"crv":"{}","kty":"OKP","x":"{}"}}"#,
            get("crv")?,
            get("x")?
        ),
        "oct" => format!(r#"{{"k":"{}","kty":"oct"}}"#, get("k")?),
        other => {
            return Err(ToolError::InvalidInput(format!(
                "cannot compute RFC 7638 thumbprint for kty `{other}`"
            )));
        }
    };
    let digest = Sha256::digest(canonical.as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(digest))
}

fn inspect_pem_blocks(input: &str) -> ToolResult<ToolOutput> {
    let blocks = pem::parse_many(input)
        .map_err(|e| ToolError::InvalidInput(format!("invalid PEM input: {e}")))?;
    if blocks.is_empty() {
        return Err(ToolError::InvalidInput(
            "no PEM blocks found (expected `-----BEGIN ...-----`)".to_owned(),
        ));
    }

    let mut items = Vec::with_capacity(blocks.len());
    let mut lines = Vec::new();

    for (idx, blk) in blocks.iter().enumerate() {
        let tag = blk.tag();
        let der = blk.contents();
        let sha256_hex = hex::encode(Sha256::digest(der));
        let der_head = hex::encode(&der[..der.len().min(16)]);
        let ascii_strings = extract_asn1_printable_strings(der);
        let jwk_opt = pem_to_public_jwk(&pem::encode(blk)).ok();
        let thumbprint = jwk_opt
            .as_ref()
            .and_then(|j| jwk_rfc7638_thumbprint(j).ok());

        lines.push(format!("=== Block #{} : {} ===", idx + 1, tag));
        lines.push(format!("DER Size      : {} bytes", der.len()));
        lines.push(format!("SHA-256 (DER) : {sha256_hex}"));
        lines.push(format!("DER Prefix    : {der_head}"));
        if let Some(ref tp) = thumbprint {
            lines.push(format!("JWK Thumbprint: {tp}"));
        }
        if !ascii_strings.is_empty() {
            lines.push(format!("ASN.1 Strings : {}", ascii_strings.join(", ")));
        }
        lines.push(String::new());

        items.push(json!({
            "index": idx + 1,
            "tag": tag,
            "der_bytes": der.len(),
            "sha256": sha256_hex,
            "jwk_thumbprint": thumbprint,
            "asn1_strings": ascii_strings,
        }));
    }

    Ok(ToolOutput::with_structured(
        lines.join("\n").trim_end().to_owned(),
        json!({ "mode": "inspect-pem", "blocks": items }),
    ))
}

/// Lightly scans DER UTF8String/PrintableString/IA5String tags (useful for CSR CN/SAN/O inspection).
fn extract_asn1_printable_strings(der: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let mut i = 0;
    while i + 2 < der.len() {
        let tag = der[i];
        if matches!(tag, 0x0c | 0x13 | 0x16) {
            let len = der[i + 1] as usize;
            if (2..=128).contains(&len) && i + 2 + len <= der.len() {
                if let Ok(s) = std::str::from_utf8(&der[i + 2..i + 2 + len]) {
                    if s.chars().all(|c| !c.is_control()) && !found.contains(&s.to_owned()) {
                        found.push(s.to_owned());
                        i += 2 + len;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    found
}
