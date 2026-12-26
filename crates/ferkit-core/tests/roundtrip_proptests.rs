//! Property-based round-trip and resilience tests.
//!
//! Covers:
//! - Every registered inverse tool pair (`inverse_tool_id`) is mutually consistent.
//! - Exact codec pairs: `decode(encode(x)) == x` for arbitrary UTF-8 text (or
//!   constrained payloads where the format encodes a charset, e.g. QR).
//! - The intentionally lossy Markdown ↔ HTML pair preserves all words.
//! - `invert_options` is an involution: flipping twice restores the defaults.
//! - No registered tool panics on arbitrary text input with default options.

use std::sync::OnceLock;

use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use proptest::prelude::*;

fn registry() -> &'static ToolRegistry {
    static REG: OnceLock<ToolRegistry> = OnceLock::new();
    REG.get_or_init(ToolRegistry::with_builtin_tools)
}

fn run_with(
    reg: &ToolRegistry,
    id: &str,
    input: &ToolInput,
    opts: &[(&str, &str)],
) -> ToolResult<ToolOutput> {
    let tool = reg.get(id).unwrap_or_else(|| panic!("tool `{id}` missing"));
    let parsed = ToolOptions::from_pairs(&tool.options_schema(), opts.iter().copied())?;
    tool.execute(input, &parsed, &CancellationToken::new())
}

fn run_text(
    reg: &ToolRegistry,
    id: &str,
    input: &str,
    opts: &[(&str, &str)],
) -> ToolResult<ToolOutput> {
    run_with(reg, id, &ToolInput::from_text(input), opts)
}

fn arbitrary_text() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 0..48).prop_map(|chars| chars.into_iter().collect())
}

fn arbitrary_non_empty_text() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 1..48).prop_map(|chars| chars.into_iter().collect())
}

fn roundtrip_exact(encode_id: &str, decode_id: &str, text: &str, opts: &[(&str, &str)]) {
    let reg = registry();
    match run_text(reg, encode_id, text, opts) {
        Ok(encoded) => match run_text(reg, decode_id, &encoded.text, &[]) {
            Ok(decoded) => assert_eq!(
                decoded.text, text,
                "{encode_id} -> {decode_id} changed the payload\n  input:   {text:?}\n  encoded: {:?}\n  decoded: {:?}",
                encoded.text, decoded.text
            ),
            Err(err) => panic!(
                "{decode_id} rejected the output of {encode_id}\n  input:   {text:?}\n  encoded: {:?}\n  error:   {err:?}",
                encoded.text
            ),
        },
        Err(err) => panic!("{encode_id} failed on valid UTF-8 input {text:?}: {err:?}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn base64_roundtrip(text in arbitrary_non_empty_text()) {
        roundtrip_exact("base64-encode", "base64-decode", &text, &[]);
    }

    #[test]
    fn url_roundtrip(text in arbitrary_text()) {
        roundtrip_exact("url-encode", "url-decode", &text, &[]);
    }

    #[test]
    fn hex_roundtrip(text in arbitrary_text()) {
        roundtrip_exact("hex-encode", "hex-decode", &text, &[]);
    }

    #[test]
    fn html_roundtrip(text in arbitrary_text()) {
        roundtrip_exact("html-encode", "html-decode", &text, &[]);
    }

    /// Default JS-style escaping leaves ASCII verbatim, so `\u` in the source would be
    /// ambiguous unless every character is escaped (`escape_ascii=true`); both variants
    /// must round-trip exactly.
    #[test]
    fn unicode_roundtrip(text in arbitrary_text()) {
        roundtrip_exact("unicode-escape", "unicode-unescape", &text, &[("escape_ascii", "true")]);
        roundtrip_exact(
            "unicode-escape",
            "unicode-unescape",
            &text.replace('\\', "\\\\"),
            &[],
        );
    }

    #[test]
    fn gzip_roundtrip(text in arbitrary_text()) {
        roundtrip_exact("gzip-compress", "gzip-decompress", &text, &[]);
    }

    #[test]
    fn qr_roundtrip(payload in "[A-Za-z0-9:/._?=&%+#-]{1,100}") {
        let reg = registry();
        let qr = run_text(reg, "qr-generate", &payload, &[("render", "png-data-uri")])
            .expect("qr-generate accepts ASCII payloads");
        prop_assert!(qr.text.starts_with("data:image/png;base64,"));
        let decoded = run_text(reg, "qr-decode", &qr.text, &[]).expect("qr-decode accepts generated QR");
        prop_assert_eq!(decoded.text.as_str(), payload.as_str());
    }

    #[test]
    fn markdown_html_roundtrip_preserves_words(doc in markdown_doc()) {
        let reg = registry();
        let html = run_text(reg, "markdown-html", &doc, &[("mode", "html")])
            .expect("markdown-html accepts generated markdown");
        prop_assert!(html.text.contains("<"), "expected HTML tags in {:?}", html.text);
        let back = run_text(reg, "html-to-markdown", &html.text, &[])
            .expect("html-to-markdown accepts generated HTML");
        for token in alnum_tokens(&doc) {
            prop_assert!(
                back.text.contains(&token),
                "lost token {token:?} for doc:\n{doc}\nhtml:\n{}\nback:\n{}",
                html.text,
                back.text
            );
        }
        // And the Markdown produced from HTML must itself render again.
        let html_again = run_text(reg, "markdown-html", &back.text, &[("mode", "html")])
            .expect("markdown-html accepts its own round-tripped markdown");
        prop_assert!(!html_again.text.trim().is_empty());
    }
}

fn markdown_doc() -> impl Strategy<Value = String> {
    let word = "[A-Za-z][A-Za-z0-9]{0,8}";
    let sentence = prop::collection::vec(word, 1..5).prop_map(|words| words.join(" "));
    let heading = (1usize..4, sentence.clone())
        .prop_map(|(level, title)| format!("{} {title}", "#".repeat(level)));
    let paragraph = sentence.clone().prop_map(|text| format!("{text}."));
    let bullet = sentence.prop_map(|text| format!("- {text}"));
    let block = prop_oneof![heading, paragraph, bullet];
    prop::collection::vec(block, 1..5).prop_map(|blocks| blocks.join("\n\n"))
}

fn alnum_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Every declared inverse pair must resolve to a real tool that declares the inverse back.
#[test]
fn inverse_pairs_are_registered_and_mutually_consistent() {
    let reg = registry();
    let mut pairs = Vec::new();
    for tool in reg.list() {
        if let Some(inverse_id) = tool.inverse_tool_id() {
            let inverse = reg
                .get(inverse_id)
                .unwrap_or_else(|| panic!("`{}` names missing inverse `{inverse_id}`", tool.id()));
            assert_eq!(
                inverse.inverse_tool_id(),
                Some(tool.id()),
                "inverse of `{}` ({inverse_id}) must point back",
                tool.id()
            );
            assert_eq!(
                tool.category(),
                inverse.category(),
                "inverse pair ({}, {inverse_id}) should share a category",
                tool.id()
            );
            pairs.push((tool.id().to_owned(), inverse.id().to_owned()));
        }
    }
    let expected = [
        ("base64-encode", "base64-decode"),
        ("gzip-compress", "gzip-decompress"),
        ("hex-encode", "hex-decode"),
        ("html-encode", "html-decode"),
        ("html-to-markdown", "markdown-html"),
        ("qr-decode", "qr-generate"),
        ("unicode-escape", "unicode-unescape"),
        ("url-encode", "url-decode"),
    ];
    assert_eq!(
        pairs.len(),
        expected.len() * 2,
        "unexpected inverse pairs: {pairs:?}"
    );
    for (a, b) in expected {
        assert!(
            pairs.iter().any(|(x, y)| x == a && y == b),
            "missing inverse pair {a} -> {b}"
        );
    }
}

/// `invert_options` is an involution: flipping twice (when it returns `true` on defaults)
/// restores the default option values exactly.
#[test]
fn invert_options_is_an_involution() {
    let reg = registry();
    for tool in reg.list() {
        let schema = tool.options_schema();
        let defaults = ToolOptions::from_defaults(&schema);
        let mut once = defaults.clone();
        if tool.invert_options(&mut once) {
            assert_ne!(
                once,
                defaults,
                "`{}` reported invert_options=true but changed nothing",
                tool.id()
            );
            let mut twice = once.clone();
            let flipped_again = tool.invert_options(&mut twice);
            assert!(
                flipped_again,
                "`{}` invert_options returned true once then false",
                tool.id()
            );
            assert_eq!(
                twice,
                defaults,
                "`{}` invert_options flipped twice but did not restore defaults",
                tool.id()
            );
            assert!(
                tool.can_invert_options(&defaults),
                "`{}` can_invert_options disagrees with invert_options",
                tool.id()
            );
        } else if tool.can_invert_options(&defaults) {
            // `can_invert_options` is defined as "does invert_options return true"; this
            // branch is unreachable unless an override diverges from the default impl.
            panic!(
                "`{}` can_invert_options=true but invert_options=false",
                tool.id()
            );
        }
    }
}

#[test]
fn curl_parse_handles_multibyte_utf8_short_flags_without_panic() {
    let reg = registry();
    let tool = reg.get("curl-parse").expect("curl-parse registered");
    let opts = ToolOptions::from_defaults(&tool.options_schema());
    let cancel = CancellationToken::new();
    for sample in [
        "-¡",
        "curl -¡ https://example.com",
        "curl -X中 https://example.com",
    ] {
        let _ = tool.execute(&ToolInput::from_text(sample), &opts, &cancel);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// No registered tool may panic on arbitrary text input with default options.
    /// Errors (invalid input, missing required options, etc.) are fine.
    #[test]
    fn no_tool_panics_on_arbitrary_text(text in arbitrary_text()) {
        struct ToolPanicContext<'a>(&'static str, &'a str);
        impl Drop for ToolPanicContext<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    eprintln!("tool `{}` panicked on input {:?}", self.0, self.1);
                }
            }
        }

        let reg = registry();
        let input = ToolInput::from_text(text.as_str());
        let cancel = CancellationToken::new();
        for tool in reg.list() {
            let _guard = ToolPanicContext(tool.id(), &text);
            let opts = ToolOptions::from_defaults(&tool.options_schema());
            let _ = tool.execute(&input, &opts, &cancel);
        }
    }
}
