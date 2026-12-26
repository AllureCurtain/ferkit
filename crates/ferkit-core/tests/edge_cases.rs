//! Edge-case and malformed-input regression tests.
//!
//! Covers: empty input, large input, deeply nested JSON, invalid UTF-8 files,
//! UTF-16 surrogate escapes, RTL / zero-width characters, DST timezone
//! transitions, linear-time regex execution, and cancellation.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};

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

/// Writes a uniquely named temporary file and removes it on drop.
struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn new(tag: &str, bytes: &[u8]) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "ferkit-edge-{}-{nanos}-{seq}-{tag}.bin",
            std::process::id()
        ));
        std::fs::write(&path, bytes).expect("write temporary test file");
        Self { path }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

// ---------------------------------------------------------------------------
// Empty input
// ---------------------------------------------------------------------------

/// Every tool must either succeed or return an error on empty input — never panic.
#[test]
fn no_tool_panics_on_empty_input() {
    struct ToolPanicContext(&'static str);
    impl Drop for ToolPanicContext {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!(
                    "tool `{}` panicked on empty input with default options",
                    self.0
                );
            }
        }
    }

    let reg = registry();
    let input = ToolInput::from_text("");
    let cancel = CancellationToken::new();
    for tool in reg.list() {
        let _guard = ToolPanicContext(tool.id());
        let opts = ToolOptions::from_defaults(&tool.options_schema());
        let _ = tool.execute(&input, &opts, &cancel);
    }
}

#[test]
fn codecs_accept_empty_input_as_identity() {
    let reg = registry();
    // Encoders map the empty string to the empty string.
    for id in [
        "base64-encode",
        "url-encode",
        "hex-encode",
        "html-encode",
        "unicode-escape",
    ] {
        let out = run_text(reg, id, "", &[])
            .unwrap_or_else(|e| panic!("`{id}` should accept empty input, got {e:?}"));
        assert_eq!(out.text, "", "`{id}` must map empty input to empty output");
    }
    // Decoders either accept empty input as identity or reject it cleanly (never panic).
    for id in [
        "base64-decode",
        "url-decode",
        "hex-decode",
        "html-decode",
        "unicode-unescape",
    ] {
        match run_text(reg, id, "", &[]) {
            Ok(out) => assert_eq!(out.text, "", "`{id}` produced output for empty input"),
            Err(err) => assert!(
                !err.to_string().is_empty(),
                "`{id}` returned an empty error"
            ),
        }
    }

    // Whitespace-only inputs stay valid and are preserved by symmetric codecs.
    let spaces = " \t\r\n  ";
    let b64 = run_text(reg, "base64-encode", spaces, &[]).expect("base64-encode spaces");
    let dec = run_text(reg, "base64-decode", &b64.text, &[]).expect("base64-decode spaces");
    assert_eq!(
        dec.text, spaces,
        "whitespace must round-trip through base64"
    );
}

// ---------------------------------------------------------------------------
// Large input
// ---------------------------------------------------------------------------

#[test]
fn large_input_roundtrips_and_pipeline_respects_cancellation() {
    let reg = registry();
    // ~1 MiB of varied UTF-8 text (mixed ASCII, CJK, emoji, newlines).
    let unit = "FerKit 极速百宝箱 🚀 line\n";
    let big = unit.repeat((1024 * 1024) / unit.len() + 1);
    assert!(big.len() > 1024 * 1024);

    let encoded = run_text(reg, "base64-encode", &big, &[]).expect("base64-encode 1 MiB");
    assert!(encoded.text.len() > big.len());
    let decoded = run_text(reg, "base64-decode", &encoded.text, &[]).expect("base64-decode 1 MiB");
    assert_eq!(decoded.text, big);

    let gz = run_text(reg, "gzip-compress", &big, &[]).expect("gzip-compress 1 MiB");
    let gunzipped = run_text(reg, "gzip-decompress", &gz.text, &[]).expect("gzip-decompress 1 MiB");
    assert_eq!(gunzipped.text, big);

    // Cancellation is honored even before any work begins.
    let tool = reg.get("base64-encode").expect("base64-encode");
    let opts = ToolOptions::from_defaults(&tool.options_schema());
    let cancel = CancellationToken::new();
    cancel.cancel();
    let err = tool
        .execute(&ToolInput::from_text("hello"), &opts, &cancel)
        .expect_err("cancelled token must abort execution");
    assert!(err.is_cancelled(), "expected Cancelled, got {err:?}");
}

#[test]
fn cancelled_token_short_circuits_representative_tools() {
    let reg = registry();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let input = ToolInput::from_text("hello world");
    for id in [
        "base64-encode",
        "url-encode",
        "hex-encode",
        "html-encode",
        "unicode-escape",
        "gzip-compress",
        "hash",
        "json-format",
        "regex-test",
    ] {
        let tool = reg.get(id).unwrap_or_else(|| panic!("tool `{id}` missing"));
        let opts = ToolOptions::from_defaults(&tool.options_schema());
        let err = tool
            .execute(&input, &opts, &cancel)
            .expect_err("cancelled token must abort execution");
        assert!(
            err.is_cancelled(),
            "`{id}` must honor cancellation, got {err:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Deeply nested JSON
// ---------------------------------------------------------------------------

#[test]
fn deeply_nested_json_is_rejected_without_stack_overflow() {
    let reg = registry();
    let depth = 5_000;
    let deep_array = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let deep_object = format!("{}1{}", "{\"a\":".repeat(depth), "}".repeat(depth));

    for payload in [&deep_array, &deep_object] {
        let err = run_text(reg, "json-format", payload, &[])
            .expect_err("deeply nested JSON must be rejected, not parsed unboundedly");
        let msg = format!("{err}").to_lowercase();
        assert!(
            msg.contains("recursion") || msg.contains("depth") || msg.contains("json"),
            "unexpected error for deeply nested JSON: {err}"
        );
    }
    let _ = run_text(reg, "json-query", &deep_array, &[("filter", ".")])
        .expect_err("json-query must also reject excessively deep JSON");
    let _ = run_text(
        reg,
        "json-schema-validate",
        &deep_array,
        &[("schema", "{\"type\":\"array\"}")],
    )
    .expect_err("json-schema-validate must also reject excessively deep JSON");

    // Moderate nesting (well under serde_json's default 128 limit) still works.
    let depth = 64;
    let ok_json = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let formatted = run_text(reg, "json-format", &ok_json, &[("minify", "true")])
        .expect("depth-64 JSON must format fine");
    assert_eq!(formatted.text, ok_json);
}

// ---------------------------------------------------------------------------
// Invalid UTF-8 via file input
// ---------------------------------------------------------------------------

#[test]
fn invalid_utf8_file_splits_text_tools_from_binary_tools() {
    let reg = registry();
    let bytes: &[u8] = &[0x00, 0xff, 0xfe, 0x80, b'h', b'i'];
    let file = TempFile::new("invalid-utf8", bytes);
    let input = ToolInput::from_file(&file.path);

    // Text-only tools must return a clean error, not panic or lossily substitute.
    let text_err = run_with(reg, "json-format", &input, &[])
        .expect_err("json-format must reject non-UTF-8 file bytes");
    assert!(
        !text_err.to_string().is_empty(),
        "error message should explain the failure"
    );
    assert!(
        run_with(reg, "base64-decode", &input, &[]).is_err(),
        "base64-decode (text input) must reject non-UTF-8 file bytes"
    );

    // Binary-safe tools read the raw bytes verbatim.
    let encoded = run_with(reg, "base64-encode", &input, &[])
        .expect("base64-encode must handle arbitrary binary files");
    assert_eq!(encoded.text, "AP/+gGhp");

    let hashed = run_with(reg, "hash", &input, &[("algorithm", "sha256")])
        .expect("hash must handle arbitrary binary files");
    assert_eq!(
        hashed.text.trim(),
        "205cfa5a2fa44413f497d95878df11c4a9accddba0061bdecabcce62c2327b02"
    );

    // gzip-compress consumes file bytes too and encodes them as base64 text.
    let gz = run_with(reg, "gzip-compress", &input, &[])
        .expect("gzip-compress must handle arbitrary binary files");
    assert!(
        gz.text.len() > 8,
        "expected base64 gzip payload, got {:?}",
        gz.text
    );
    assert!(
        gz.text.bytes().all(|b| b.is_ascii_graphic()),
        "gzip-compress should emit base64 text, got {:?}",
        gz.text
    );
    // Feeding corrupt/truncated archive text yields an error instead of a panic.
    assert!(run_text(reg, "gzip-decompress", &gz.text[..gz.text.len() / 2], &[]).is_err());
}

// ---------------------------------------------------------------------------
// Unicode surrogate escapes & invisible characters
// ---------------------------------------------------------------------------

#[test]
fn unicode_surrogate_pairs_and_lone_surrogates() {
    let reg = registry();

    // Standard JavaScript UTF-16 surrogate pair decodes to a single scalar (🚀 U+1F680).
    let pair = run_text(reg, "unicode-unescape", "\\uD83D\\uDE80", &[])
        .expect("surrogate pair must decode");
    assert_eq!(pair.text, "🚀");

    // Rust brace syntax handles code points above the BMP directly.
    let brace = run_text(reg, "unicode-unescape", r"\u{1f680}", &[]).expect("brace escape");
    assert_eq!(brace.text, "🚀");

    // A lone high surrogate cannot form a scalar value: it is left verbatim
    // rather than panicking or emitting invalid UTF-8.
    let lone =
        run_text(reg, "unicode-unescape", r"\uD83D", &[]).expect("lone surrogate must not panic");
    assert_eq!(lone.text, r"\uD83D");

    let lone_low = run_text(reg, "unicode-unescape", r"\uDE80x", &[])
        .expect("lone low surrogate must not panic");
    assert_eq!(lone_low.text, r"\uDE80x");

    // The default JS-style encoder emits UTF-16 surrogate pairs for non-BMP chars.
    let encoded = run_text(reg, "unicode-escape", "🚀", &[]).expect("unicode-escape");
    assert_eq!(encoded.text, "\\ud83d\\ude80");
    let back = run_text(reg, "unicode-unescape", &encoded.text, &[]).expect("unicode-unescape");
    assert_eq!(back.text, "🚀");
}

#[test]
fn rtl_and_zero_width_characters_are_preserved() {
    let reg = registry();
    // RTL override, RLM, zero-width space/joiner, BOM, combining accent, variation selector.
    let tricky =
        "hello\u{200B}world\u{200D}\u{202E}abc\u{202C}\u{200F} \u{FEFF}e\u{0301}\u{FE0F} مرحبا";
    for (enc, dec, ascii_output) in [
        ("base64-encode", "base64-decode", true),
        ("hex-encode", "hex-decode", true),
        ("url-encode", "url-decode", true),
        ("html-encode", "html-decode", false),
        ("unicode-escape", "unicode-unescape", false),
    ] {
        let encoded = run_text(reg, enc, tricky, &[]).unwrap_or_else(|e| panic!("{enc}: {e:?}"));
        if ascii_output {
            assert!(
                encoded.text.is_ascii(),
                "`{enc}` output should be ASCII-safe, got {:?}",
                encoded.text
            );
        }
        let decoded =
            run_text(reg, dec, &encoded.text, &[]).unwrap_or_else(|e| panic!("{dec}: {e:?}"));
        assert_eq!(
            decoded.text, tricky,
            "invisible RTL/zero-width characters were altered by {enc} -> {dec}"
        );
    }

    // `html-encode` escapes invisible markup-sensitive characters exactly once.
    let escaped =
        run_text(reg, "html-encode", "x\u{200B}<&>\"'\u{202E}y", &[]).expect("html-encode");
    assert!(escaped.text.contains("&lt;&amp;&gt;&quot;&#39;"));
    let unescaped = run_text(reg, "html-decode", &escaped.text, &[]).expect("html-decode");
    assert_eq!(unescaped.text, "x\u{200B}<&>\"'\u{202E}y");

    // Same guarantees on a byte-level round-trip with CRLF line endings.
    let crlf = "a\r\nb\r\n\u{200B}c\r\n";
    let hexed = run_text(reg, "hex-encode", crlf, &[]).expect("hex-encode crlf");
    let back = run_text(reg, "hex-decode", &hexed.text, &[]).expect("hex-decode crlf");
    assert_eq!(back.text, crlf);
}

// ---------------------------------------------------------------------------
// DST-aware timezone conversion
// ---------------------------------------------------------------------------

#[test]
fn timezone_convert_handles_dst_boundaries() {
    let reg = registry();
    // US Eastern DST starts 2026-03-08 at 02:00 local (clocks jump to 03:00).
    let before = run_text(
        reg,
        "timezone-convert",
        "2026-03-08 01:30:00",
        &[
            ("source_tz", "America/New_York"),
            ("target_zones", "America/New_York, UTC"),
        ],
    )
    .expect("timezone-convert before DST");
    let after = run_text(
        reg,
        "timezone-convert",
        "2026-03-08 03:30:00",
        &[
            ("source_tz", "America/New_York"),
            ("target_zones", "America/New_York, UTC"),
        ],
    )
    .expect("timezone-convert after DST");

    let zone_offset = |out: &ToolOutput, zone: &str| -> i64 {
        let structured = out.structured.as_ref().expect("structured timezone output");
        let zones = structured["zones"].as_array().expect("zones array");
        zones
            .iter()
            .find(|z| z["timezone"] == zone)
            .unwrap_or_else(|| panic!("zone {zone} missing from output"))["offset_seconds"]
            .as_i64()
            .expect("offset_seconds is integer")
    };

    assert_eq!(
        zone_offset(&before, "America/New_York"),
        -5 * 3600,
        "01:30 on 2026-03-08 is still EST (UTC-5)"
    );
    assert_eq!(
        zone_offset(&after, "America/New_York"),
        -4 * 3600,
        "03:30 on 2026-03-08 is EDT (UTC-4)"
    );
    assert_eq!(zone_offset(&before, "UTC"), 0);

    // Fall-back transition (2026-11-01): 00:30 is EDT (UTC-4), 02:30 is EST (UTC-5).
    let fall_before = run_text(
        reg,
        "timezone-convert",
        "2026-11-01 00:30:00",
        &[
            ("source_tz", "America/New_York"),
            ("target_zones", "America/New_York"),
        ],
    )
    .expect("timezone-convert fall-back before");
    let fall_after = run_text(
        reg,
        "timezone-convert",
        "2026-11-01 02:30:00",
        &[
            ("source_tz", "America/New_York"),
            ("target_zones", "America/New_York"),
        ],
    )
    .expect("timezone-convert fall-back after");
    assert_eq!(zone_offset(&fall_before, "America/New_York"), -4 * 3600);
    assert_eq!(zone_offset(&fall_after, "America/New_York"), -5 * 3600);

    // Unknown timezone names must be a clean option error.
    let err = run_text(
        reg,
        "timezone-convert",
        "2026-03-08 01:30:00",
        &[("target_zones", "Mars/Olympus_Mons")],
    )
    .expect_err("unknown IANA zone must be rejected");
    assert!(
        format!("{err}").contains("Mars/Olympus_Mons"),
        "unexpected error: {err}"
    );
}

// ---------------------------------------------------------------------------
// Regex linear-time guarantees & malformed inputs
// ---------------------------------------------------------------------------

#[test]
fn regex_test_rejects_nested_quantifier_blowup_in_linear_time() {
    let reg = registry();
    // Classic catastrophic-backtracking pattern for backtracking engines.
    // Rust's regex crate uses a DFA/NFA hybrid with linear-time guarantees.
    let haystack = format!("{}!", "a".repeat(50_000));
    let start = Instant::now();
    let out = run_text(
        reg,
        "regex-test",
        &haystack,
        &[("pattern", "(a+)+$"), ("max_matches", "10")],
    )
    .expect("regex-test should handle adversarial pattern");
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "regex (a+)+$ took {elapsed:?} on 50k chars; expected linear-time execution"
    );
    // No match: the string ends with '!'.
    let structured = out
        .structured
        .as_ref()
        .expect("regex-test structured output");
    assert_eq!(
        structured["match_count"], 0,
        "unexpected match output: {}",
        out.text
    );
    assert_eq!(structured["matches"].as_array().map(Vec::len), Some(0));

    // Invalid pattern syntax is a clean InvalidOption error, not a panic.
    let err = run_text(reg, "regex-test", "abc", &[("pattern", "(unclosed")])
        .expect_err("invalid regex must be rejected");
    assert!(
        format!("{err}").contains("pattern"),
        "unexpected error: {err}"
    );
}

#[test]
fn malformed_decoder_inputs_return_clean_errors() {
    let reg = registry();
    // Base64 with characters outside the alphabet.
    assert!(run_text(reg, "base64-decode", "!!! not base64 !!!", &[]).is_err());
    // Hex with invalid digits / odd length.
    assert!(run_text(reg, "hex-decode", "zz", &[]).is_err());
    assert!(run_text(reg, "hex-decode", "abc", &[]).is_err());
    // Gzip payload that is not compressed.
    assert!(run_text(reg, "gzip-decompress", "definitely not gzip", &[]).is_err());
    // QR decode of plain text that is not an image.
    assert!(run_text(reg, "qr-decode", "not an image", &[]).is_err());
    // Invalid JSON for json-format.
    assert!(run_text(reg, "json-format", "{\"a\":", &[]).is_err());
    // Invalid UTF-8 percent-escape for url-decode.
    assert!(run_text(reg, "url-decode", "%FF%FE", &[]).is_err());
}
