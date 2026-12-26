//! Comprehensive integration & regression tests for all 19 Data Formats & Codec tools:
//! - JSON & Data Formats (6): `json-format`, `json-query`, `data-convert`, `binary-codec`, `json-schema-gen`, `env-convert`
//! - Encoders, Compression & Escapes (13): `gzip-compress`, `gzip-decompress`, `base64-encode`,
//!   `base64-decode`, `url-encode`, `url-decode`, `hex-encode`, `hex-decode`, `html-encode`,
//!   `html-decode`, `unicode-escape`, `unicode-unescape`, `string-escape`

use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

fn run(
    reg: &ToolRegistry,
    id: &str,
    input: &str,
    opts: &[(&str, &str)],
) -> ferkit_core::ToolResult<ferkit_core::ToolOutput> {
    let tool = reg.get(id).unwrap_or_else(|| panic!("tool `{id}` missing"));
    let parsed = ToolOptions::from_pairs(&tool.options_schema(), opts.iter().copied())
        .expect("valid test options");
    tool.execute(
        &ToolInput::from_text(input),
        &parsed,
        &CancellationToken::new(),
    )
}

#[test]
fn json_format_and_json_query_cover_options_and_errors() {
    let reg = ToolRegistry::with_builtin_tools();

    let formatted = run(
        &reg,
        "json-format",
        r#"{"b":1,"a":[2,3]}"#,
        &[("sort_keys", "true")],
    )
    .expect("json-format");
    assert!(formatted.text.find("\"a\"").unwrap() < formatted.text.find("\"b\"").unwrap());

    let minified = run(
        &reg,
        "json-format",
        "{\n  \"x\": 1\n}",
        &[("minify", "true")],
    )
    .expect("json-format minify");
    assert_eq!(minified.text, r#"{"x":1}"#);

    assert!(run(&reg, "json-format", "{invalid", &[]).is_err());

    let queried = run(
        &reg,
        "json-query",
        r#"{"items":[{"name":"a","v":1},{"name":"b","v":2}]}"#,
        &[("filter", "[.items[].name]")],
    )
    .expect("json-query");
    let v: serde_json::Value = serde_json::from_str(&queried.text).unwrap();
    assert_eq!(v, serde_json::json!(["a", "b"]));

    let compact = run(
        &reg,
        "json-query",
        r#"{"greeting":"hello"}"#,
        &[("filter", ".greeting"), ("compact", "true")],
    )
    .expect("json-query compact");
    assert_eq!(compact.text.trim(), "\"hello\"");
}

#[test]
fn data_convert_handles_json_yaml_toml_and_sparse_csv_union() {
    let reg = ToolRegistry::with_builtin_tools();

    let yaml = run(
        &reg,
        "data-convert",
        r#"{"name":"ferkit","v":1}"#,
        &[("to", "yaml")],
    )
    .expect("json->yaml");
    let back = run(
        &reg,
        "data-convert",
        &yaml.text,
        &[("from", "yaml"), ("to", "json")],
    )
    .expect("yaml->json");
    assert!(back.text.contains("\"name\": \"ferkit\""));

    let toml_out = run(
        &reg,
        "data-convert",
        r#"{"name":"ferkit","v":1}"#,
        &[("to", "toml")],
    )
    .expect("json->toml");
    assert!(toml_out.text.contains("name = \"ferkit\""));

    let array = run(&reg, "data-convert", "[1, 2]", &[("to", "toml")]).unwrap();
    let parsed: toml::Value = toml::from_str(&array.text).unwrap();
    assert_eq!(parsed["items"], toml::Value::try_from([1, 2]).unwrap());
    assert_eq!(array.structured, Some(serde_json::json!([1, 2])));

    // Regression: CSV export must emit the ordered union of keys across ALL rows, not only row 0!
    let sparse = r#"[{"id":1,"a":"x"},{"id":2,"b":"y"},{"id":3,"a":"z","c":true}]"#;
    let csv_out = run(&reg, "data-convert", sparse, &[("to", "csv")]).expect("json->csv");
    let first_line = csv_out.text.lines().next().unwrap();
    assert_eq!(first_line, "id,a,b,c");
    assert!(csv_out.text.contains("2,,y,"));
    assert!(csv_out.text.contains("3,z,,true"));
}

#[test]
fn binary_codec_roundtrips_msgpack_cbor_and_guards_protobuf_overflow() {
    let reg = ToolRegistry::with_builtin_tools();
    let sample = r#"{"ok":true,"n":42,"msg":"你好"}"#;

    for fmt in ["msgpack", "cbor"] {
        let enc = run(
            &reg,
            "binary-codec",
            sample,
            &[
                ("format", fmt),
                ("direction", "json-to-binary"),
                ("encoding", "hex"),
            ],
        )
        .expect("encode binary");
        let dec = run(
            &reg,
            "binary-codec",
            &enc.text,
            &[
                ("format", fmt),
                ("direction", "binary-to-json"),
                ("encoding", "hex"),
            ],
        )
        .expect("decode binary");
        let v: serde_json::Value = serde_json::from_str(&dec.text).unwrap();
        assert_eq!(v["msg"], "你好");
        assert_eq!(v["n"], 42);
    }

    // Valid Protobuf wire: field 1 varint 150 (08 96 01), field 2 string "hi" (12 02 68 69)
    let pb = run(
        &reg,
        "binary-codec",
        "08960112026869",
        &[("format", "protobuf-wire"), ("encoding", "hex")],
    )
    .expect("protobuf decode");
    assert!(pb.text.contains("150"));
    assert!(pb.text.contains("hi"));

    // Regression: crafted 64-bit length-delimited field must return InvalidInput, never panic or OOM!
    let evil_pb = "12ffffffffffffffffff01"; // field 2 wire type 2, length = u64::MAX
    assert!(run(
        &reg,
        "binary-codec",
        evil_pb,
        &[("format", "protobuf-wire"), ("encoding", "hex")]
    )
    .is_err());

    // Regression: 10th varint byte > 1 overflows u64
    let overflow_varint = "08ffffffffffffffffff02";
    assert!(run(
        &reg,
        "binary-codec",
        overflow_varint,
        &[("format", "protobuf-wire"), ("encoding", "hex")]
    )
    .is_err());
}

#[test]
fn json_schema_gen_handles_keywords_collisions_merged_arrays_and_scalar_roots() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: Rust path keywords (`self`, `super`, `crate`, `Self`), raw keywords (`type`),
    // colliding normalized names (`user-id` & `user_id`), and heterogeneous array items!
    let input = r#"{
        "self": 1,
        "super": 2,
        "crate": 3,
        "type": "event",
        "user-id": "a",
        "user_id": "b",
        "items": [{"id": 1}, {"id": 2, "extra": "ok"}]
    }"#;
    let rust_out =
        run(&reg, "json-schema-gen", input, &[("target", "rust-serde")]).expect("rust schema gen");
    assert!(rust_out.text.contains("pub self_field:"));
    assert!(rust_out.text.contains("pub super_field:"));
    assert!(rust_out.text.contains("pub crate_field:"));
    assert!(rust_out.text.contains("pub r#type:"));
    assert!(rust_out.text.contains("pub user_id:"));
    assert!(rust_out.text.contains("pub user_id_2:"));
    // Merged array element fields: `extra` must be Option<String>
    assert!(rust_out.text.contains("pub extra: Option<String>"));

    // TypeScript target + empty key quoting
    let ts_out = run(
        &reg,
        "json-schema-gen",
        r#"{"": 1, "ok": true}"#,
        &[("target", "typescript")],
    )
    .expect("ts schema gen");
    assert!(ts_out.text.contains("\"\""), "empty TS key must be quoted");

    // Top-level array root emits `pub type` / `export type`
    let arr_rs = run(
        &reg,
        "json-schema-gen",
        "[1, 2, 3]",
        &[("target", "rust-serde")],
    )
    .expect("array root rust");
    assert!(arr_rs.text.contains("pub type RootPayload = Vec<i64>;"));

    let arr_ts = run(
        &reg,
        "json-schema-gen",
        "[1, 2, 3]",
        &[("target", "typescript")],
    )
    .expect("array root ts");
    assert!(arr_ts.text.contains("export type RootPayload = number[];"));

    // JSON Schema target
    let js = run(
        &reg,
        "json-schema-gen",
        r#"{"a":1}"#,
        &[("target", "json-schema")],
    )
    .expect("json-schema");
    assert!(js.text.contains("json-schema.org"));
}

#[test]
fn env_convert_masks_dsn_preserves_escaped_backslashes_and_quotes_docker_args() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: `\\n` inside double-quoted dotenv must become literal `\n`, NOT a newline!
    // And `DSN` keys must be masked when `mask_secrets=true`.
    let env_src = "APP_NAME=ferkit\nREGEX=\"foo\\\\nbar\"\nSENTRY_DSN=https://secret@sentry.io/1\nQUOTE_TEST=\"it's ok\"";
    let json_masked = run(
        &reg,
        "env-convert",
        env_src,
        &[("to", "json"), ("mask_secrets", "true")],
    )
    .expect("env->json masked");
    let v: serde_json::Value = serde_json::from_str(&json_masked.text).unwrap();
    assert_eq!(v["REGEX"], r"foo\nbar");
    assert!(v["SENTRY_DSN"].as_str().unwrap().contains("***"));

    // Regression: docker-args must safely single-quote values containing single quotes or `$`
    let docker =
        run(&reg, "env-convert", env_src, &[("to", "docker-args")]).expect("env->docker-args");
    assert!(docker.text.contains("--env 'QUOTE_TEST=it'\"'\"'s ok'"));

    let shell =
        run(&reg, "env-convert", env_src, &[("to", "shell-export")]).expect("env->shell-export");
    assert!(shell.text.contains("export APP_NAME='ferkit'"));
}

#[test]
fn gzip_compress_and_decompress_support_all_formats_encodings_and_zip_bomb_guard() {
    let reg = ToolRegistry::with_builtin_tools();
    let payload = "FerKit streaming compression test payload 🚀 ".repeat(20);

    for fmt in ["gzip", "zlib", "deflate"] {
        for enc in ["base64", "hex"] {
            let compressed = run(
                &reg,
                "gzip-compress",
                &payload,
                &[("format", fmt), ("encoding", enc)],
            )
            .expect("compress");
            let decompressed = run(
                &reg,
                "gzip-decompress",
                &compressed.text,
                &[("format", fmt), ("encoding", enc)],
            )
            .expect("decompress");
            assert_eq!(decompressed.text, payload, "mismatch for {fmt}/{enc}");
        }
    }

    // Regression: Zip-bomb / huge decompression guard (2 MiB zeros exceeds max_output_mib=1)
    let big_zeros = "A".repeat(2 * 1024 * 1024);
    let tiny_gz = run(&reg, "gzip-compress", &big_zeros, &[("level", "9")]).expect("compress 2MiB");
    let err = run(
        &reg,
        "gzip-decompress",
        &tiny_gz.text,
        &[("max_output_mib", "1")],
    )
    .expect_err("must reject output > max_output_mib");
    assert!(err.to_string().contains("limit"));
}

#[test]
fn all_11_remaining_codec_and_escape_tools_roundtrip_including_utf8_and_edge_cases() {
    let reg = ToolRegistry::with_builtin_tools();

    // Base64 standard & url-safe
    let b64 = run(
        &reg,
        "base64-encode",
        "FerKit 极速 🚀",
        &[("url_safe", "true")],
    )
    .unwrap();
    let b64_dec = run(&reg, "base64-decode", &b64.text, &[]).unwrap();
    assert_eq!(b64_dec.text, "FerKit 极速 🚀");

    // URL encode/decode
    let ue = run(&reg, "url-encode", "a b+c/你好", &[]).unwrap();
    let ud = run(&reg, "url-decode", &ue.text, &[]).unwrap();
    assert_eq!(ud.text, "a b+c/你好");

    // Hex encode/decode including 0x prefix and multi-byte UTF-8
    let he = run(&reg, "hex-encode", "FerKit 🚀", &[("uppercase", "true")]).unwrap();
    let hd = run(&reg, "hex-decode", &format!("0x{}", he.text), &[]).unwrap();
    assert_eq!(hd.text, "FerKit 🚀");

    // HTML encode/decode
    let html_e = run(&reg, "html-encode", "<a href=\"x\">& 'ok'</a>", &[]).unwrap();
    assert!(html_e.text.contains("&lt;a"));
    let html_d = run(&reg, "html-decode", &html_e.text, &[]).unwrap();
    assert_eq!(html_d.text, "<a href=\"x\">& 'ok'</a>");

    // Unicode escape / unescape + Regression: `\\u0041` literal backslash must be preserved!
    let uni_e = run(&reg, "unicode-escape", "中🚀", &[]).unwrap();
    assert_eq!(uni_e.text, "\\u4e2d\\ud83d\\ude80");
    let uni_d = run(&reg, "unicode-unescape", &uni_e.text, &[]).unwrap();
    assert_eq!(uni_d.text, "中🚀");

    let literal_bs = run(&reg, "unicode-unescape", "\\\\u0041 and \\u0041", &[]).unwrap();
    assert_eq!(literal_bs.text, "\\\\u0041 and A");

    // String escape / unescape for JSON, Shell, SQL
    for syntax in ["json", "shell", "sql"] {
        let sample = "line1\n'quote' & \"double\"";
        let esc = run(
            &reg,
            "string-escape",
            sample,
            &[("syntax", syntax), ("mode", "escape")],
        )
        .unwrap();
        let unesc = run(
            &reg,
            "string-escape",
            &esc.text,
            &[("syntax", syntax), ("mode", "unescape")],
        )
        .unwrap();
        assert_eq!(
            unesc.text, sample,
            "string-escape roundtrip failed for {syntax}"
        );
    }
}
