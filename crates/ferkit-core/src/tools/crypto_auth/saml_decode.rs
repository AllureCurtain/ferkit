//! SAML 2.0 AuthnRequest / Response decoder & inspector (`saml-decode`).

use std::io::Read as _;

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use flate2::read::{DeflateDecoder, ZlibDecoder};
use quick_xml::events::Event;
use quick_xml::{Reader, Writer};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Decodes SAML 2.0 HTTP-Redirect (URL-encoded + Base64 + Raw Deflate) or HTTP-POST (Base64)
/// payloads into formatted XML plus extracted Issuer, NameID, Audience, Conditions, and Attributes.
pub struct SamlDecodeTool;

impl Tool for SamlDecodeTool {
    fn id(&self) -> &'static str {
        "saml-decode"
    }

    fn name(&self) -> &'static str {
        "SAML 2.0 Request/Response Decoder"
    }

    fn summary(&self) -> &'static str {
        "Decode SAMLRequest/SAMLResponse (Redirect Deflate, POST Base64, or raw XML) and inspect claims"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["saml", "saml-parse"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "saml",
            "sso",
            "idp",
            "sp",
            "assertion",
            "authnrequest",
            "deflate",
            "xml",
            "okta",
            "azure",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.contains("SAMLRequest=") || s.contains("SAMLResponse=") {
            return Confidence::new(0.95);
        }
        if s.contains("urn:oasis:names:tc:SAML:2.0")
            || s.contains("<samlp:AuthnRequest")
            || s.contains("<samlp:Response")
            || s.contains("<saml:Assertion")
        {
            return Confidence::new(0.94);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "output",
            "Output View",
            "Show summary + formatted XML, XML only, or structured JSON claims",
            vec!["summary-and-xml", "xml-only", "json"],
            "summary-and-xml",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("output", "summary-and-xml") {
            "json" => (None, Some("json")),
            _ => (None, Some("html")),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("output", "summary-and-xml") {
            "json" => "json",
            "xml-only" => "xml",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("PHNhbWxwOlJlc3BvbnNlIHhtbG5zOnNhbWxwPSJ1cm46b2FzaXM6bmFtZXM6dGM6U0FNTDoyLjA6cHJvdG9jb2wiIElEPSJfZGVtbzEiPjxJc3N1ZXI+aHR0cHM6Ly9pZHAuZmVya2l0LmRldi9zYW1sPC9Jc3N1ZXI+PFN1YmplY3Q+PE5hbWVJRD5kZXZAZmVya2l0LmRldjwvTmFtZUlEPjwvU3ViamVjdD48L3NhbWxwOlJlc3BvbnNlPg=="))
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

        let (xml_raw, binding) = decode_saml_payload(trimmed)?;
        let pretty_xml = pretty_print_xml(&xml_raw).unwrap_or_else(|_| xml_raw.clone());
        let claims = extract_saml_claims(&xml_raw);

        let structured = json!({
            "binding_detected": binding,
            "claims": claims,
            "xml": pretty_xml,
        });

        let output = options.get_str("output", "summary-and-xml");
        match output {
            "xml-only" => Ok(ToolOutput::with_structured(pretty_xml, structured)),
            "json" => {
                let text = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, structured))
            }
            "summary-and-xml" => {
                let mut lines = vec![format!("Binding: {binding}")];
                if let Some(obj) = claims.as_object() {
                    for (k, v) in obj {
                        if !v.is_null() && v != &json!([]) && v != &json!({}) {
                            lines.push(format!("{k}: {v}"));
                        }
                    }
                }
                lines.push(String::new());
                lines.push("--- SAML XML ---".to_owned());
                lines.push(pretty_xml);
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "output".to_owned(),
                reason: format!("unsupported output view `{other}`"),
            }),
        }
    }
}

fn decode_saml_payload(input: &str) -> ToolResult<(String, &'static str)> {
    let trimmed = input.trim();
    if trimmed.starts_with('<') {
        return Ok((trimmed.to_owned(), "raw-xml"));
    }

    // Extract SAMLRequest=... or SAMLResponse=... from full URL or query string
    let candidate = if let Some(val) = extract_query_param(trimmed, "SAMLRequest")
        .or_else(|| extract_query_param(trimmed, "SAMLResponse"))
    {
        val
    } else {
        trimmed.to_owned()
    };

    // URL-decode if percent-encoded
    let url_decoded = if candidate.contains('%') || candidate.contains('+') {
        urlencoding::decode(&candidate)
            .map(|c| c.into_owned())
            .unwrap_or(candidate)
    } else {
        candidate
    };

    let compact: String = url_decoded.chars().filter(|c| !c.is_whitespace()).collect();

    let bytes = STANDARD
        .decode(&compact)
        .or_else(|_| STANDARD_NO_PAD.decode(&compact))
        .or_else(|_| URL_SAFE.decode(&compact))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&compact))
        .map_err(|e| ToolError::InvalidInput(format!("invalid SAML Base64 payload: {e}")))?;

    // Check if directly UTF-8 XML (HTTP-POST binding)
    if let Ok(text) = std::str::from_utf8(&bytes) {
        if text.trim_start().starts_with('<') {
            return Ok((text.to_owned(), "HTTP-POST (Base64 XML)"));
        }
    }

    // Try Raw Deflate (HTTP-Redirect binding per SAML 2.0 spec)
    let mut deflated = String::new();
    if DeflateDecoder::new(&bytes[..])
        .take(16 * 1024 * 1024)
        .read_to_string(&mut deflated)
        .is_ok()
        && deflated.trim_start().starts_with('<')
    {
        return Ok((deflated, "HTTP-Redirect (URL + Base64 + Raw Deflate)"));
    }

    // Fallback: Zlib wrapper
    let mut zlib_out = String::new();
    if ZlibDecoder::new(&bytes[..])
        .take(16 * 1024 * 1024)
        .read_to_string(&mut zlib_out)
        .is_ok()
        && zlib_out.trim_start().starts_with('<')
    {
        return Ok((zlib_out, "Zlib + Base64 XML"));
    }

    Err(ToolError::InvalidInput(
        "decoded payload is neither raw XML nor DEFLATE-compressed SAML XML".into(),
    ))
}

fn extract_query_param(input: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=");
    let idx = input.find(&needle)?;
    let rest = &input[idx + needle.len()..];
    let val = rest.split(['&', '#', ' ', '\n', '\r']).next()?;
    Some(val.to_owned())
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_owned()
}

fn extract_saml_claims(xml: &str) -> serde_json::Value {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut root_type = None::<String>;
    let mut id = None::<String>;
    let mut issue_instant = None::<String>;
    let mut destination = None::<String>;
    let mut acs_url = None::<String>;
    let mut issuer = None::<String>;
    let mut name_id = None::<String>;
    let mut status_code = None::<String>;
    let mut not_before = None::<String>;
    let mut not_on_or_after = None::<String>;
    let mut audiences: Vec<String> = Vec::new();
    let mut attributes: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();

    let mut cur_tag = String::new();
    let mut cur_attr_name: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let lname = local_name(e.name().as_ref());
                if root_type.is_none() {
                    root_type = Some(lname.clone());
                    for attr in e.attributes().flatten() {
                        let k = local_name(attr.key.as_ref());
                        let v = String::from_utf8_lossy(&attr.value).into_owned();
                        match k.as_str() {
                            "ID" => id = Some(v),
                            "IssueInstant" => issue_instant = Some(v),
                            "Destination" => destination = Some(v),
                            "AssertionConsumerServiceURL" => acs_url = Some(v),
                            _ => {}
                        }
                    }
                }
                match lname.as_str() {
                    "StatusCode" => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "Value" {
                                status_code =
                                    Some(String::from_utf8_lossy(&attr.value).into_owned());
                            }
                        }
                    }
                    "Conditions" => {
                        for attr in e.attributes().flatten() {
                            let k = local_name(attr.key.as_ref());
                            let v = String::from_utf8_lossy(&attr.value).into_owned();
                            if k == "NotBefore" {
                                not_before = Some(v);
                            } else if k == "NotOnOrAfter" {
                                not_on_or_after = Some(v);
                            }
                        }
                    }
                    "Attribute" => {
                        cur_attr_name = e
                            .attributes()
                            .flatten()
                            .find(|a| local_name(a.key.as_ref()) == "Name")
                            .map(|a| String::from_utf8_lossy(&a.value).into_owned());
                    }
                    _ => {}
                }
                cur_tag = lname;
            }
            Ok(Event::Text(e)) => {
                let txt = String::from_utf8_lossy(e.as_ref()).trim().to_owned();
                if txt.is_empty() {
                    continue;
                }
                match cur_tag.as_str() {
                    "Issuer" if issuer.is_none() => issuer = Some(txt),
                    "NameID" if name_id.is_none() => name_id = Some(txt),
                    "Audience" => audiences.push(txt),
                    "AttributeValue" => {
                        if let Some(ref attr_name) = cur_attr_name {
                            attributes
                                .entry(attr_name.clone())
                                .and_modify(|v| {
                                    if let Some(arr) = v.as_array_mut() {
                                        arr.push(json!(txt));
                                    } else {
                                        let prev = v.clone();
                                        *v = json!([prev, txt]);
                                    }
                                })
                                .or_insert_with(|| json!(txt));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let lname = local_name(e.name().as_ref());
                if lname == "Attribute" {
                    cur_attr_name = None;
                }
                cur_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    json!({
        "root_element": root_type,
        "id": id,
        "issue_instant": issue_instant,
        "destination": destination,
        "acs_url": acs_url,
        "issuer": issuer,
        "name_id": name_id,
        "status_code": status_code,
        "not_before": not_before,
        "not_on_or_after": not_on_or_after,
        "audiences": audiences,
        "attributes": attributes,
    })
}

fn pretty_print_xml(xml: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(ev) => writer.write_event(ev).map_err(|e| e.to_string())?,
            Err(e) => return Err(e.to_string()),
        }
    }
    String::from_utf8(writer.into_inner()).map_err(|e| e.to_string())
}
