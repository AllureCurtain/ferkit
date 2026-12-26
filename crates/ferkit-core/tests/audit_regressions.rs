//! Regression and parser-resilience tests covering the engineering audit fixes.

use std::sync::OnceLock;

use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};

fn registry() -> &'static ToolRegistry {
    static REG: OnceLock<ToolRegistry> = OnceLock::new();
    REG.get_or_init(ToolRegistry::with_builtin_tools)
}

#[allow(dead_code)]
fn run_with(id: &str, input: &ToolInput, opts: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let reg = registry();
    let tool = reg.get(id).unwrap_or_else(|| panic!("tool `{id}` missing"));
    let parsed = ToolOptions::from_pairs(&tool.options_schema(), opts.iter().copied())?;
    tool.execute(input, &parsed, &CancellationToken::new())
}

#[allow(dead_code)]
fn run_text(id: &str, input: &str, opts: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    run_with(id, &ToolInput::from_text(input), opts)
}

#[test]
fn no_tool_option_metadata_contains_corrupted_as_compact_suffix() {
    let reg = registry();
    for tool in reg.list() {
        for opt in tool.options_schema() {
            assert!(
                !opt.label.contains("as_compact"),
                "tool `{}` option `{}` has corrupted label: {}",
                tool.id(),
                opt.key,
                opt.label
            );
            assert!(
                !opt.description.contains("as_compact"),
                "tool `{}` option `{}` has corrupted description: {}",
                tool.id(),
                opt.key,
                opt.description
            );
            assert!(
                !opt.default
                    .as_str()
                    .is_some_and(|s| s.contains("as_compact")),
                "tool `{}` option `{}` has corrupted default: {:?}",
                tool.id(),
                opt.key,
                opt.default
            );
        }
    }
}

#[cfg(feature = "text-diff")]
#[test]
fn list_convert_custom_preset_uses_clean_closing_paren() {
    let out = run_text("list-convert", "alpha\nbeta", &[("preset", "custom")])
        .expect("list-convert custom preset");
    assert_eq!(out.text, "('alpha', 'beta')");
}

#[cfg(feature = "crypto-auth")]
#[test]
fn totp_uri_option_is_marked_secret() {
    let tool = registry().get("totp").expect("totp tool");
    let uri_opt = tool
        .options_schema()
        .into_iter()
        .find(|o| o.key == "uri")
        .expect("totp uri option");
    assert!(uri_opt.secret, "totp `uri` option must be marked secret");
}

#[cfg(feature = "crypto-auth")]
#[test]
fn jwt_pinned_hs256_allows_explicit_pem_key_when_pinned() {
    // Sign an HS256 token using a PEM-formatted literal string as the HMAC secret.
    let pem_like = "-----BEGIN PUBLIC KEY-----\nTEST\n-----END PUBLIC KEY-----";
    let signed = run_text(
        "jwt-sign",
        r#"{"sub":"alice"}"#,
        &[("algorithm", "HS256"), ("secret", pem_like)],
    )
    .expect("jwt-sign HS256");
    let token = signed
        .structured
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(|v| v.as_str())
        .expect("token in structured output");

    // In `auto` mode, PEM-like string with HS256 must be rejected (algorithm confusion guard).
    let auto_err = run_text("jwt-decode", token, &[("secret", pem_like)])
        .expect_err("auto mode should block PEM-like HMAC secret");
    assert!(auto_err.to_string().contains("algorithm"));

    // With `algorithm=HS256` explicitly pinned, verification must succeed as documented.
    let verified = run_text(
        "jwt-decode",
        token,
        &[("secret", pem_like), ("algorithm", "HS256")],
    )
    .expect("explicitly pinned HS256 should verify");
    assert_eq!(
        verified
            .structured
            .as_ref()
            .and_then(|v| v.get("signature_verified"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
}

#[cfg(feature = "crypto-auth")]
#[test]
fn kdf_derive_argon2id_honors_iterations_option() {
    let out_t1 = run_text(
        "kdf-derive",
        "hunter2",
        &[
            ("algorithm", "argon2id"),
            ("salt", "00112233445566778899aabbccddeeff"),
            ("iterations", "1"),
        ],
    )
    .expect("argon2id t=1");
    let out_t3 = run_text(
        "kdf-derive",
        "hunter2",
        &[
            ("algorithm", "argon2id"),
            ("salt", "00112233445566778899aabbccddeeff"),
            ("iterations", "3"),
        ],
    )
    .expect("argon2id t=3");

    assert_ne!(
        out_t1.text, out_t3.text,
        "Argon2id output must change when `iterations` (t_cost) changes"
    );
    assert_eq!(
        out_t3
            .structured
            .as_ref()
            .and_then(|v| v.get("iterations"))
            .and_then(|v| v.as_u64()),
        Some(3)
    );
}

#[cfg(feature = "format-dev")]
#[test]
fn code_format_handles_cjk_css_unclosed_html_attrs_and_raw_tags() {
    // 1. CSS with CJK comments & selectors must not mojibake UTF-8 bytes.
    let css = "/* 中文注释 */ .按钮 { content: \"你好世界\"; color: #fff; }";
    let pretty_css = run_text(
        "code-format",
        css,
        &[("language", "css"), ("mode", "pretty")],
    )
    .expect("format CJK CSS");
    assert!(pretty_css.text.contains("中文注释"));
    assert!(pretty_css.text.contains("按钮"));
    assert!(pretty_css.text.contains("你好世界"));

    let mini_css = run_text(
        "code-format",
        css,
        &[("language", "css"), ("mode", "minify")],
    )
    .expect("minify CJK CSS");
    assert!(mini_css.text.contains("按钮"));
    assert!(mini_css.text.contains("你好世界"));

    // 2. Unclosed `<` with multi-byte UTF-8 must never panic.
    let unclosed = run_text(
        "code-format",
        "<div><你好",
        &[("language", "html"), ("mode", "pretty")],
    )
    .expect("unclosed HTML with CJK");
    assert!(unclosed.text.contains("<你好"));

    // 3. `>` inside quoted attribute value must not split the tag prematurely.
    let attr_gt = run_text(
        "code-format",
        "<div data-expr=\"a > b\"><span title=\"1 > 0\">ok</span></div>",
        &[("language", "html"), ("mode", "pretty")],
    )
    .expect("HTML attribute with >");
    assert!(attr_gt.text.contains("data-expr=\"a > b\""));
    assert!(attr_gt.text.contains("title=\"1 > 0\""));

    // 4. `<pre>` and `<script>` bodies must be preserved verbatim (no collapsing spaces/comments).
    let raw_html =
        "<div><pre>  a   b\n  c</pre><script>const x = 1; // keep\nconst y = 2;</script></div>";
    let mini_html = run_text(
        "code-format",
        raw_html,
        &[("language", "html"), ("mode", "minify")],
    )
    .expect("minify HTML with raw tags");
    assert!(
        mini_html.text.contains("<pre>  a   b\n  c</pre>"),
        "pre whitespace was corrupted: {}",
        mini_html.text
    );
    assert!(
        mini_html
            .text
            .contains("<script>const x = 1; // keep\nconst y = 2;</script>"),
        "script newline/comment was corrupted: {}",
        mini_html.text
    );

    // 5. Pre-cancelled token cancels code-format immediately.
    let cancel = CancellationToken::new();
    cancel.cancel();
    let tool = registry().get("code-format").expect("code-format");
    let opts = ToolOptions::from_pairs(
        &tool.options_schema(),
        [("language", "css"), ("mode", "pretty")],
    )
    .expect("opts");
    let err = tool
        .execute(&ToolInput::from_text(css), &opts, &cancel)
        .expect_err("cancelled code-format must error");
    assert!(err.to_string().to_ascii_lowercase().contains("cancel"));
}

#[cfg(feature = "text-diff")]
#[test]
fn cjk_text_rmb_uses_exact_decimal_integer_arithmetic() {
    // 999_999_999_999_999.99 exceeds f64's 53-bit exact integer mantissa (~9e15 cents),
    // so an f64 implementation loses precision on the trailing fen/jiao digits.
    let out = run_text(
        "cjk-text",
        "999999999999999.99",
        &[("mode", "rmb-uppercase")],
    )
    .expect("exact large RMB");
    assert!(
        out.text.ends_with("玖角玖分"),
        "expected exact 玖角玖分 suffix, got: {}",
        out.text
    );

    // Half-up rounding on 3rd decimal digit
    let rounded =
        run_text("cjk-text", "12.345", &[("mode", "rmb-uppercase")]).expect("rounded RMB");
    assert_eq!(rounded.text, "壹拾贰元叁角伍分");
}

#[cfg(feature = "text-diff")]
#[test]
fn llm_token_does_not_claim_json_output_syntax() {
    let tool = registry().get("llm-token").expect("llm-token");
    assert_eq!(tool.syntax_languages(&ToolOptions::default()), (None, None));
}

#[test]
fn tool_input_pair_splits_crlf_and_all_canonical_separators() {
    let crlf_a = ToolInput::from_text("left1\r\n---FERKIT_SPLIT---\r\nright1");
    assert_eq!(
        crlf_a.try_borrow_pair().expect("crlf sentinel"),
        Some(("left1".into(), "right1".into()))
    );

    let crlf_b = ToolInput::from_text("left2\r\n===\r\nright2");
    assert_eq!(
        crlf_b.try_borrow_pair().expect("crlf ==="),
        Some(("left2".into(), "right2".into()))
    );

    let crlf_c = ToolInput::from_text("left3\r\n---\r\nright3");
    assert_eq!(
        crlf_c.try_borrow_pair().expect("crlf ---"),
        Some(("left3".into(), "right3".into()))
    );
}

#[cfg(feature = "generate-media")]
#[test]
fn image_inspect_bakes_exif_orientation_and_rejects_decompression_bombs() {
    // 1. Construct a real 4x2 JPEG and inject an EXIF Orientation=6 (90° CW) APP1 segment.
    let img = image::RgbImage::from_fn(4, 2, |x, y| {
        image::Rgb([(x * 60) as u8, (y * 120) as u8, 200])
    });
    let mut raw_jpg = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut raw_jpg);
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut cursor, image::ImageFormat::Jpeg)
        .expect("encode 4x2 JPEG");
    assert_eq!(&raw_jpg[..2], &[0xff, 0xd8]);

    let app1_exif: [u8; 36] = [
        0xff, 0xe1, 0x00, 0x22, // APP1 marker + length (34)
        b'E', b'x', b'i', b'f', 0x00, 0x00, // Exif header
        b'I', b'I', 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00, // Little-endian TIFF header
        0x01, 0x00, // 1 IFD entry
        0x12, 0x01, // Tag: Orientation (0x0112)
        0x03, 0x00, // Type: SHORT (3)
        0x01, 0x00, 0x00, 0x00, // Count: 1
        0x06, 0x00, 0x00, 0x00, // Value: 6 (Rotate 90 CW)
        0x00, 0x00, 0x00, 0x00, // Next IFD offset: 0
    ];
    let mut exif_jpg = Vec::with_capacity(raw_jpg.len() + app1_exif.len());
    exif_jpg.extend_from_slice(&raw_jpg[..2]);
    exif_jpg.extend_from_slice(&app1_exif);
    exif_jpg.extend_from_slice(&raw_jpg[2..]);

    let stripped = run_with(
        "image-inspect",
        &ToolInput::from_bytes(exif_jpg),
        &[("mode", "strip-to-png")],
    )
    .expect("strip-to-png with EXIF orientation");

    let structured = stripped.structured.as_ref().expect("structured metadata");
    assert_eq!(
        structured
            .get("orientation_applied")
            .and_then(|v| v.as_u64()),
        Some(6)
    );
    // 4x2 rotated 90° CW MUST become 2x4!
    let out_dims = structured
        .get("output_dimensions")
        .and_then(|v| v.as_array())
        .expect("output_dimensions array");
    assert_eq!(out_dims[0].as_u64(), Some(2));
    assert_eq!(out_dims[1].as_u64(), Some(4));

    let (png_bytes, mime) = stripped.resolved_binary().expect("PNG output bytes");
    assert_eq!(mime.as_ref(), "image/png");
    let decoded = image::load_from_memory(&png_bytes).expect("decode output PNG");
    assert_eq!((decoded.width(), decoded.height()), (2, 4));

    // 2. Oversized PNG header (50_000 x 50_000) must be rejected cleanly by bounded limits.
    fn png_crc(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
        let mut crc: u32 = 0xffff_ffff;
        for &b in chunk_type.iter().chain(data.iter()) {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    let mut bomb_png = Vec::new();
    bomb_png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&50_000u32.to_be_bytes());
    ihdr.extend_from_slice(&50_000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    bomb_png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
    bomb_png.extend_from_slice(b"IHDR");
    bomb_png.extend_from_slice(&ihdr);
    bomb_png.extend_from_slice(&png_crc(b"IHDR", &ihdr).to_be_bytes());
    bomb_png.extend_from_slice(&0u32.to_be_bytes());
    bomb_png.extend_from_slice(b"IEND");
    bomb_png.extend_from_slice(&png_crc(b"IEND", &[]).to_be_bytes());

    let bomb_input = ToolInput::from_bytes(bomb_png);
    assert!(
        run_with("image-inspect", &bomb_input, &[("mode", "strip-to-png")]).is_err(),
        "50000x50000 PNG bomb must be rejected by image-inspect"
    );
    assert!(
        run_with("qr-decode", &bomb_input, &[]).is_err(),
        "50000x50000 PNG bomb must be rejected by qr-decode"
    );
}

#[test]
fn json_repair_rejects_stalled_array_values_and_keeps_truncation_repair() {
    for input in ["[}", "[1:2]", "{items: [1, /* missing value */ }"] {
        assert!(
            matches!(
                run_text("json-repair", input, &[]),
                Err(ferkit_core::ToolError::InvalidInput(_))
            ),
            "expected an invalid array delimiter in {input:?}"
        );
    }

    let repaired = run_text("json-repair", "[1 2,", &[("minify", "true")]).unwrap();
    assert_eq!(repaired.text, "[1,2]");
}

#[test]
fn high_risk_parsers_never_panic_on_malformed_or_truncated_inputs() {
    let weird_strings = [
        "",
        "\0\x01\x02\x7f",
        "<",
        "<!-- unclosed comment 中文",
        "<script>const a = '你好",
        "{{{{[[[[\"unclosed",
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        "From: broken\r\nContent-Type: multipart/mixed; boundary=\r\n\r\n--",
        "data:image/png;base64,!!!not-base64!!!",
        "中文🚀\u{200d}👨‍👩‍👧‍👦\"'`\\/<>",
    ];

    let tool_ids = [
        "code-format",
        "json-repair",
        "x509-decode",
        "asn1-decode",
        "eml-parse",
        "qr-decode",
        "image-inspect",
        "gzip-decompress",
    ];

    let reg = registry();
    for id in tool_ids {
        let Some(tool) = reg.get(id) else {
            continue;
        };
        let opts = ToolOptions::from_defaults(&tool.options_schema());
        for sample in weird_strings {
            // Must return Ok or clean Err — never panic.
            let _ = tool.execute(
                &ToolInput::from_text(sample),
                &opts,
                &CancellationToken::new(),
            );
        }
        // Also test arbitrary invalid UTF-8 / truncated binary bytes.
        let _ = tool.execute(
            &ToolInput::from_bytes(vec![0x1f, 0x8b, 0x08, 0xff, 0x00, 0xfe]),
            &opts,
            &CancellationToken::new(),
        );
    }
}

#[cfg(feature = "generate-media")]
#[test]
fn raster_tools_reject_text_file_paths_and_accept_file_input() {
    struct TempFileGuard(std::path::PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    let qr = run_text(
        "qr-generate",
        "ferkit-p0-check",
        &[("render", "png-data-uri")],
    )
    .expect("generate QR PNG");
    let (png_bytes, _) = qr.resolved_binary().expect("QR PNG bytes");

    let unique = format!(
        "ferkit-raster-guard-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let path = std::env::temp_dir().join(unique);
    std::fs::write(&path, &png_bytes).expect("write temp PNG");
    let _guard = TempFileGuard(path.clone());
    let path_str = path.to_string_lossy().into_owned();

    // Passing a real local file path as Text must be rejected (prevents MCP local file read).
    assert!(
        run_text("image-inspect", &path_str, &[]).is_err(),
        "image-inspect must reject local file path passed as Text"
    );
    assert!(
        run_text("qr-decode", &path_str, &[]).is_err(),
        "qr-decode must reject local file path passed as Text"
    );

    // Passing the same file via ToolInput::File must continue to succeed.
    let file_input = ToolInput::from_file(&path);
    let inspected =
        run_with("image-inspect", &file_input, &[]).expect("image-inspect accepts ToolInput::File");
    assert!(inspected.structured.is_some());

    let decoded =
        run_with("qr-decode", &file_input, &[]).expect("qr-decode accepts ToolInput::File");
    assert!(
        decoded.text.contains("ferkit-p0-check"),
        "expected decoded QR payload, got: {}",
        decoded.text
    );
}

#[cfg(feature = "file-docs")]
#[test]
fn file_docs_auto_mode_handles_data_uri_and_enforces_plain_limit() {
    let sample_uri = registry()
        .get("file-type")
        .expect("file-type tool")
        .sample_input()
        .expect("file-type sample")
        .left;

    // Valid Data URI with leading whitespace works in `auto` mode via Text and Rope.
    let padded = format!("  \n{sample_uri}");
    let out = run_with(
        "file-type",
        &ToolInput::from_text(padded.clone()),
        &[("input_encoding", "auto")],
    )
    .expect("auto mode should decode valid data URI");
    assert_eq!(
        out.structured
            .as_ref()
            .and_then(|v| v.get("mime"))
            .and_then(|v| v.as_str()),
        Some("image/png")
    );

    let rope_out = run_with(
        "file-type",
        &ToolInput::from_rope(ropey::Rope::from_str(&padded)),
        &[("input_encoding", "auto")],
    )
    .expect("auto mode should decode valid data URI from Rope");
    assert_eq!(
        rope_out
            .structured
            .as_ref()
            .and_then(|v| v.get("mime"))
            .and_then(|v| v.as_str()),
        Some("image/png")
    );

    // Non-data-URI text exceeding 128 MiB must still be rejected with the 128 MiB limit.
    let oversized_plain = "a".repeat(128 * 1024 * 1024 + 16);
    let err = run_with(
        "file-type",
        &ToolInput::from_text(oversized_plain),
        &[("input_encoding", "auto")],
    )
    .expect_err("auto mode must reject non-data-URI text > 128 MiB");
    assert!(
        err.to_string().contains("128 MiB"),
        "expected 128 MiB error message, got: {err}"
    );
}
