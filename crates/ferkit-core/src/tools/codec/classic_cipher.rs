//! Classic ciphers & phonetic / telegraph encodings (`classic-cipher`):
//! ROT13, ROT47, Caesar cipher (shift or brute-force all 25 shifts), XOR, Morse code, NATO phonetic.

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const MORSE_TABLE: &[(char, &str)] = &[
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('0', "-----"),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('.', ".-.-.-"),
    (',', "--..--"),
    ('?', "..--.."),
    ('\'', ".----."),
    ('!', "-.-.--"),
    ('/', "-..-."),
    ('(', "-.--."),
    (')', "-.--.-"),
    ('&', ".-..."),
    (':', "---..."),
    (';', "-.-.-."),
    ('=', "-...-"),
    ('+', ".-.-."),
    ('-', "-....-"),
    ('_', "..--.-"),
    ('"', ".-..-."),
    ('$', "...-..-"),
    ('@', ".--.-."),
];

const NATO_TABLE: &[(char, &str)] = &[
    ('A', "Alfa"),
    ('B', "Bravo"),
    ('C', "Charlie"),
    ('D', "Delta"),
    ('E', "Echo"),
    ('F', "Foxtrot"),
    ('G', "Golf"),
    ('H', "Hotel"),
    ('I', "India"),
    ('J', "Juliett"),
    ('K', "Kilo"),
    ('L', "Lima"),
    ('M', "Mike"),
    ('N', "November"),
    ('O', "Oscar"),
    ('P', "Papa"),
    ('Q', "Quebec"),
    ('R', "Romeo"),
    ('S', "Sierra"),
    ('T', "Tango"),
    ('U', "Uniform"),
    ('V', "Victor"),
    ('W', "Whiskey"),
    ('X', "X-ray"),
    ('Y', "Yankee"),
    ('Z', "Zulu"),
    ('0', "Zero"),
    ('1', "One"),
    ('2', "Two"),
    ('3', "Three"),
    ('4', "Four"),
    ('5', "Five"),
    ('6', "Six"),
    ('7', "Seven"),
    ('8', "Eight"),
    ('9', "Nine"),
];

/// Transforms text using ROT13, ROT47, Caesar cipher (shift or brute force), XOR, Morse code, or NATO phonetic.
pub struct ClassicCipherTool;

impl Tool for ClassicCipherTool {
    fn id(&self) -> &'static str {
        "classic-cipher"
    }

    fn name(&self) -> &'static str {
        "ROT / Caesar / XOR / Morse / NATO"
    }

    fn summary(&self) -> &'static str {
        "Apply ROT13, ROT47, Caesar cipher (with brute force), repeating-key XOR, Morse code, or NATO phonetic"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["rot13", "rot47", "caesar", "xor", "morse", "nato"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "rot13", "rot47", "caesar", "shift", "xor", "morse", "nato", "phonetic", "cipher",
            "ctf",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Cipher / Encoding",
                "Transformation to apply",
                vec![
                    "rot13",
                    "rot47",
                    "caesar",
                    "caesar-bruteforce",
                    "xor-encrypt-hex",
                    "xor-decrypt-hex",
                    "morse-encode",
                    "morse-decode",
                    "nato-encode",
                    "nato-decode",
                ],
                "rot13",
            ),
            OptionSpec::int_opt(
                "shift",
                "Caesar Shift",
                "Alphabet shift (-25..=25) for Caesar mode",
                3,
                Some(-25),
                Some(25),
            ),
            OptionSpec::text_opt(
                "key",
                "XOR Key",
                "Repeating XOR key (UTF-8 string, or prefix `hex:` for raw hex key bytes)",
                "secret",
            ),
        ]
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "rot13") {
            "morse-encode" => Some("morse-decode"),
            "morse-decode" => Some("morse-encode"),
            "nato-encode" => Some("nato-decode"),
            "nato-decode" => Some("nato-encode"),
            "xor-encrypt-hex" => Some("xor-decrypt-hex"),
            "xor-decrypt-hex" => Some("xor-encrypt-hex"),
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
            "Gur Dhvpx Oebja Sbk Whzcf Bire Gur Ynml Qbt.",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_to_text()?;
        let mode = options.get_str("mode", "rot13");
        let shift = options.get_i64("shift", 3);
        let key_str = options.get_str("key", "secret");

        match mode {
            "rot13" => Ok(ToolOutput::with_structured(
                caesar_shift(&text, 13),
                json!({ "mode": "rot13" }),
            )),
            "rot47" => Ok(ToolOutput::with_structured(
                rot47(&text),
                json!({ "mode": "rot47" }),
            )),
            "caesar" => Ok(ToolOutput::with_structured(
                caesar_shift(&text, shift),
                json!({ "mode": "caesar", "shift": shift }),
            )),
            "caesar-bruteforce" => {
                let mut rows = Vec::with_capacity(25);
                let mut lines = Vec::with_capacity(25);
                for s in 1..=25 {
                    let shifted = caesar_shift(&text, s);
                    lines.push(format!("ROT{s:02}: {shifted}"));
                    rows.push(json!({ "shift": s, "text": shifted }));
                }
                Ok(ToolOutput::with_structured(
                    lines.join("\n"),
                    json!({ "mode": "caesar-bruteforce", "candidates": rows }),
                ))
            }
            "xor-encrypt-hex" => {
                let key = parse_xor_key(key_str)?;
                let xored = xor_bytes(text.as_bytes(), &key);
                let hex_out = hex::encode(&xored);
                Ok(ToolOutput::with_structured(
                    hex_out.clone(),
                    json!({ "mode": mode, "bytes": xored.len(), "hex": hex_out }),
                ))
            }
            "xor-decrypt-hex" => {
                let key = parse_xor_key(key_str)?;
                let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
                let raw = hex::decode(&clean)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid hex ciphertext: {e}")))?;
                let plain = xor_bytes(&raw, &key);
                let out = String::from_utf8(plain.clone()).unwrap_or_else(|_| {
                    format!(
                        "/* Non-UTF-8 ({} bytes) */\nhex: {}",
                        plain.len(),
                        hex::encode(&plain)
                    )
                });
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "bytes": plain.len(), "hex": hex::encode(&plain) }),
                ))
            }
            "morse-encode" => {
                let encoded = encode_morse(&text);
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({ "mode": mode }),
                ))
            }
            "morse-decode" => {
                let decoded = decode_morse(&text)?;
                Ok(ToolOutput::with_structured(
                    decoded,
                    json!({ "mode": mode }),
                ))
            }
            "nato-encode" => {
                let encoded = encode_nato(&text);
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({ "mode": mode }),
                ))
            }
            "nato-decode" => {
                let decoded = decode_nato(&text);
                Ok(ToolOutput::with_structured(
                    decoded,
                    json!({ "mode": mode }),
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn caesar_shift(input: &str, shift: i64) -> String {
    let s = shift.rem_euclid(26) as u8;
    input
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                (b'a' + (c as u8 - b'a' + s) % 26) as char
            } else if c.is_ascii_uppercase() {
                (b'A' + (c as u8 - b'A' + s) % 26) as char
            } else {
                c
            }
        })
        .collect()
}

fn rot47(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            let code = c as u32;
            if (33..=126).contains(&code) {
                char::from_u32(33 + ((code - 33 + 47) % 94)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

fn parse_xor_key(key: &str) -> ToolResult<Vec<u8>> {
    if key.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "key".to_owned(),
            reason: "XOR key cannot be empty".to_owned(),
        });
    }
    if let Some(hex_part) = key.strip_prefix("hex:") {
        let bytes = hex::decode(hex_part.trim()).map_err(|e| ToolError::InvalidOption {
            key: "key".to_owned(),
            reason: format!("invalid hex XOR key: {e}"),
        })?;
        if bytes.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "key".to_owned(),
                reason: "hex XOR key cannot be empty".to_owned(),
            });
        }
        Ok(bytes)
    } else {
        Ok(key.as_bytes().to_vec())
    }
}

fn xor_bytes(data: &[u8], key: &[u8]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(i, &b)| b ^ key[i % key.len()])
        .collect()
}

fn encode_morse(input: &str) -> String {
    let mut words = Vec::new();
    for word in input.split_whitespace() {
        let mut syms = Vec::new();
        for ch in word.chars() {
            let upper = ch.to_ascii_uppercase();
            if let Some((_, code)) = MORSE_TABLE.iter().find(|&&(c, _)| c == upper) {
                syms.push(*code);
            }
        }
        if !syms.is_empty() {
            words.push(syms.join(" "));
        }
    }
    words.join(" / ")
}

fn decode_morse(input: &str) -> ToolResult<String> {
    let mut words = Vec::new();
    for word in input.split('/') {
        let mut decoded_word = String::new();
        for tok in word.split_whitespace() {
            if let Some((ch, _)) = MORSE_TABLE.iter().find(|&&(_, code)| code == tok) {
                decoded_word.push(*ch);
            } else {
                return Err(ToolError::InvalidInput(format!(
                    "unrecognized Morse sequence `{tok}`"
                )));
            }
        }
        if !decoded_word.is_empty() {
            words.push(decoded_word);
        }
    }
    Ok(words.join(" "))
}

fn encode_nato(input: &str) -> String {
    let mut parts = Vec::new();
    for ch in input.chars() {
        if ch.is_whitespace() {
            parts.push("/".to_owned());
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        if let Some((_, word)) = NATO_TABLE.iter().find(|&&(c, _)| c == upper) {
            parts.push((*word).to_owned());
        } else {
            parts.push(ch.to_string());
        }
    }
    parts.join(" ")
}

fn decode_nato(input: &str) -> String {
    let mut out = String::new();
    for tok in input.split_whitespace() {
        if tok == "/" {
            out.push(' ');
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if let Some((ch, _)) = NATO_TABLE.iter().find(|&&(_, w)| {
            w.eq_ignore_ascii_case(&lower)
                || (lower == "alpha" && w == "Alfa")
                || (lower == "juliet" && w == "Juliett")
                || (lower == "xray" && w == "X-ray")
        }) {
            out.push(*ch);
        } else if tok.chars().count() == 1 {
            out.push_str(tok);
        }
    }
    out
}
