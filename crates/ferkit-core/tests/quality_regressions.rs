//! Quality, performance, and accuracy regression tests for Wave 1B (`ferkit-core`).

use ferkit_core::{
    CancellationToken, OptionValue, Pipeline, SmartDetector, StepCapture, ToolInput, ToolOptions,
    ToolRegistry,
};

fn run(
    reg: &ToolRegistry,
    id: &str,
    input: &ToolInput,
    opts: &[(&str, &str)],
) -> ferkit_core::ToolResult<ferkit_core::ToolOutput> {
    let tool = reg.get(id).expect("tool should exist");
    let mut options = ToolOptions::new();
    for (k, v) in opts {
        if *v == "true" {
            options.insert(*k, OptionValue::Bool(true));
        } else if *v == "false" {
            options.insert(*k, OptionValue::Bool(false));
        } else {
            options.insert(*k, OptionValue::Text((*v).to_owned()));
        }
    }
    tool.execute(input, &options, &CancellationToken::new())
}

#[test]
fn tool_declarative_capability_flags() {
    let reg = ToolRegistry::with_builtin_tools();

    assert!(reg.get("text-diff").unwrap().supports_native_diff());
    assert!(!reg.get("json-format").unwrap().supports_native_diff());

    assert!(reg.get("regex-test").unwrap().supports_range_highlights());
    assert!(reg
        .get("unicode-inspect")
        .unwrap()
        .supports_range_highlights());
    assert!(!reg.get("text-diff").unwrap().supports_range_highlights());

    for id in ["file-compare", "code-diff", "openapi-diff", "yaml-diff"] {
        assert!(
            reg.get(id).unwrap().supports_change_jump(),
            "{id} should support change jump"
        );
    }
    assert!(!reg.get("text-diff").unwrap().supports_change_jump());

    assert!(reg.get("json-tree").unwrap().supports_json_tree());
    assert!(!reg.get("json-format").unwrap().supports_json_tree());

    assert!(reg.get("directory-diff").unwrap().accepts_directory());
    assert!(reg.get("duplicate-files").unwrap().accepts_directory());
    assert!(reg.get("pdf-merge").unwrap().accepts_multi_file_manifest());
    assert!(!reg.get("json-format").unwrap().accepts_directory());
    assert!(!reg
        .get("json-format")
        .unwrap()
        .accepts_multi_file_manifest());
}

#[test]
fn smart_detector_har_priority_and_id_gen_no_false_positive() {
    let reg = ToolRegistry::with_builtin_tools();

    let har = r#"{"log":{"version":"1.2","creator":{"name":"WebInspector","version":"1.0"},"entries":[]}}"#;
    let har_hits = SmartDetector::detect(&reg, har);
    assert_eq!(
        har_hits.first().map(|m| m.tool_id),
        Some("har-sanitize"),
        "HAR JSON should rank har-sanitize above json-format: {har_hits:?}"
    );
    assert!(har_hits[0].confidence >= 0.95);

    let uuid = "550e8400-e29b-41d4-a716-446655440000";
    assert_eq!(
        reg.get("id-gen").unwrap().detect(uuid).score(),
        0.0,
        "id-gen must not claim UUIDs"
    );
    let uuid_hits = SmartDetector::detect(&reg, uuid);
    assert_eq!(
        uuid_hits.first().map(|m| m.tool_id),
        Some("id-inspect"),
        "id-inspect should win UUID detection: {uuid_hits:?}"
    );

    let repair = reg.get("json-repair").unwrap();
    assert_eq!(repair.detect(r#"{"valid": true}"#).score(), 0.0);
    assert_eq!(
        repair.detect("plain english text without json").score(),
        0.0
    );
    assert!(repair.detect(r#"{a: 1, 'b': 2,}"#).is_match());

    // Large Base64 and URL-encoded samples (> 64 KiB) still detect accurately via bounded prefix.
    let big_b64 = "RmVyS2l0".repeat(9000);
    assert!(reg
        .get("base64-decode")
        .unwrap()
        .detect(&big_b64)
        .is_match());
    let big_url = "https%3A%2F%2Fexample.com%2Fsearch%3Fq%3Dferkit%20rust%26p%3D1&".repeat(1200);
    assert!(reg.get("url-decode").unwrap().detect(&big_url).is_match());
}

#[test]
fn code_format_css_nested_pseudo_class_calc_and_scss_minify() {
    let reg = ToolRegistry::with_builtin_tools();

    let nested_css =
        "@media (max-width: 768px) { a:hover { color: red; } p::before { content: 'x'; } }";
    let formatted = run(
        &reg,
        "code-format",
        &ToolInput::from_text(nested_css),
        &[("language", "css"), ("mode", "pretty")],
    )
    .unwrap();
    assert!(
        formatted.text.contains("a:hover"),
        "nested :hover must not be broken into `a: hover`: {}",
        formatted.text
    );
    assert!(
        !formatted.text.contains("a: hover"),
        "must not insert space inside pseudo-class: {}",
        formatted.text
    );
    assert!(formatted.text.contains("color: red;"));
    assert!(formatted.text.contains("p::before"));

    let calc_css = ".box { width: calc(100% + 10px - 2rem); margin: 0 auto; }";
    let minified = run(
        &reg,
        "code-format",
        &ToolInput::from_text(calc_css),
        &[("language", "css"), ("mode", "minify")],
    )
    .unwrap();
    assert!(
        minified.text.contains("calc(100% + 10px - 2rem)"),
        "calc() operators must preserve surrounding spaces: {}",
        minified.text
    );

    let scss = "// line comment\n$accent: #09f;\n/* block comment */\n.card {\n  width: calc(100% + 8px);\n  &:hover {\n    color: $accent;\n  }\n}\n";
    let scss_min = run(
        &reg,
        "code-format",
        &ToolInput::from_text(scss),
        &[("language", "scss"), ("mode", "minify")],
    )
    .unwrap();
    assert!(
        !scss_min.text.contains('\n'),
        "SCSS minify must remove newlines: {}",
        scss_min.text
    );
    assert!(!scss_min.text.contains("line comment"));
    assert!(!scss_min.text.contains("block comment"));
    assert!(scss_min.text.contains("calc(100% + 8px)"));
    assert!(scss_min.text.contains("&:hover{color:$accent}"));
}

#[test]
fn code_diff_zero_json_roundtrip_for_js_ts_tsx_json() {
    let reg = ToolRegistry::with_builtin_tools();

    // JavaScript: comments/whitespace ignored, template & regex & literal changes localized.
    let js_same = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "const re = /a b/g; // old\nconst msg = `hi ${name}`;",
            "/* new */\nconst re=/a b/g;const msg=`hi ${name}`;",
        ),
        &[("language", "javascript")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(js_same["equal"], true, "{js_same}");

    // TypeScript: type annotation change detected precisely.
    let ts_diff = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "export function sum(a: number, b: number): number { return a + b; }",
            "export function sum(a: number, b: bigint): bigint { return BigInt(a) + b; }",
        ),
        &[("language", "typescript")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(ts_diff["equal"], false, "{ts_diff}");
    assert!(ts_diff["total_changes"].as_u64().unwrap() >= 1);

    // TSX: JSX attribute change detected cleanly.
    let tsx_diff = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "export const App = () => <Button label=\"Save\" />;",
            "export const App = () => <Button label=\"Publish\" />;",
        ),
        &[("language", "tsx")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(tsx_diff["total_changes"], 1, "{tsx_diff}");
    assert_eq!(tsx_diff["changes"][0]["left"]["text"], "\"Save\"");
    assert_eq!(tsx_diff["changes"][0]["right"]["text"], "\"Publish\"");

    // JSON: formatting ignored, numeric value change detected.
    let json_diff = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "{\"version\": 1.5, \"ok\": true}",
            "{\n  \"version\": 2.5,\n  \"ok\": true\n}",
        ),
        &[("language", "json")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(json_diff["total_changes"], 1, "{json_diff}");
    assert_eq!(json_diff["changes"][0]["left"]["text"], "1.5");
    assert_eq!(json_diff["changes"][0]["right"]["text"], "2.5");
}

#[test]
fn cjk_pangu_spacing_streaming_and_cancellation() {
    let reg = ToolRegistry::with_builtin_tools();
    let out = run(
        &reg,
        "cjk-text",
        &ToolInput::from_text("使用Rust和GPUI构建FerKit1.0工具箱"),
        &[("mode", "pangu-spacing")],
    )
    .unwrap();
    assert_eq!(out.text, "使用 Rust 和 GPUI 构建 FerKit1.0 工具箱");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let tool = reg.get("cjk-text").unwrap();
    let err = tool.execute(
        &ToolInput::from_text("中文ABC".repeat(2000)),
        &ToolOptions::new(),
        &cancel,
    );
    assert!(err.is_err());
}

#[test]
fn openapi_diff_path_param_rename_required_field_and_schema_security_rules() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. Path template parameter rename should NOT be breaking operation-removed/added.
    let old_path_spec = r#"
openapi: 3.0.3
paths:
  /pets/{id}:
    get:
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: string
      responses:
        '200':
          description: OK
"#;
    let new_path_spec = r#"
openapi: 3.0.3
paths:
  /pets/{petId}:
    get:
      parameters:
        - name: petId
          in: path
          required: true
          schema:
            type: string
      responses:
        '200':
          description: OK
"#;
    let rename_out = run(
        &reg,
        "openapi-diff",
        &ToolInput::from_pair(old_path_spec, new_path_spec),
        &[("output", "json")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(rename_out["breaking_count"], 0, "{rename_out}");
    assert_eq!(rename_out["total_changes"], 1, "{rename_out}");
    assert_eq!(
        rename_out["changes"][0]["rule_id"],
        "path-parameter-renamed"
    );

    // 2. required-added field name, format, deprecated, allOf, and security changes.
    let old_spec = r#"
openapi: 3.0.3
paths:
  /users:
    post:
      security:
        - apiKey: []
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              properties:
                email:
                  type: string
              allOf:
                - type: object
                  properties:
                    role:
                      type: string
      responses:
        '200':
          description: OK
"#;
    let new_spec = r#"
openapi: 3.0.3
paths:
  /users:
    post:
      deprecated: true
      security:
        - oauth2: []
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              required: [email]
              properties:
                email:
                  type: string
                  format: email
              allOf:
                - type: object
                  properties:
                    role:
                      type: string
                - type: object
                  properties:
                    org:
                      type: string
      responses:
        '200':
          description: OK
"#;
    let diff = run(
        &reg,
        "openapi-diff",
        &ToolInput::from_pair(old_spec, new_spec),
        &[("output", "json")],
    )
    .unwrap()
    .structured
    .unwrap();
    let changes = diff["changes"].as_array().unwrap();
    let rules: Vec<&str> = changes
        .iter()
        .filter_map(|c| c["rule_id"].as_str())
        .collect();

    assert!(rules.contains(&"deprecated-changed"), "{diff}");
    assert!(rules.contains(&"security-changed"), "{diff}");
    assert!(rules.contains(&"format-changed"), "{diff}");
    assert!(rules.contains(&"allOf-changed"), "{diff}");
    let req_change = changes
        .iter()
        .find(|c| c["rule_id"] == "required-added")
        .expect("should contain required-added");
    assert!(
        req_change["pointer"]
            .as_str()
            .unwrap()
            .ends_with("/required/email"),
        "required-added pointer should include field name: {req_change}"
    );
    assert_eq!(req_change["severity"], "breaking");
}

#[test]
fn schema_gen_widens_arrays_and_disambiguates_colliding_nested_types() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. Mixed int + float array and merged nested object array.
    let sample = r#"{
        "scores": [1, 2.5, 3],
        "records": [
            {"id": 1, "meta": {"a": 10}},
            {"id": 2.5, "extra": "ok", "meta": {"b": true}}
        ]
    }"#;
    let rust_out = run(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(sample),
        &[("target", "rust-serde"), ("root_name", "Report")],
    )
    .unwrap();
    assert!(
        rust_out.text.contains("pub scores: Vec<f64>"),
        "int + float array should widen to Vec<f64>: {}",
        rust_out.text
    );
    assert!(
        rust_out.text.contains("pub id: f64"),
        "int + float field across object array should widen to f64: {}",
        rust_out.text
    );
    assert!(
        rust_out.text.contains("pub extra: Option<String>"),
        "partial field should be Option: {}",
        rust_out.text
    );
    assert!(
        rust_out.text.contains("pub a: Option<i64>")
            && rust_out.text.contains("pub b: Option<bool>"),
        "nested objects inside object array should merge keys recursively: {}",
        rust_out.text
    );

    // 2. Colliding nested object names (`user.address` vs `company.address` AND `a_b.c` vs `a.b_c`).
    let colliding = r#"{
        "user": { "address": { "city": "NYC" } },
        "company": { "address": { "zip": "10001" } },
        "a_b": { "c": { "x": 1 } },
        "a": { "b_c": { "y": 2 } }
    }"#;
    let ts_out = run(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(colliding),
        &[("target", "typescript"), ("root_name", "Root")],
    )
    .unwrap();
    let iface_names: Vec<&str> = ts_out
        .text
        .lines()
        .filter_map(|line| {
            line.strip_prefix("export interface ")
                .and_then(|rest| rest.split_whitespace().next())
        })
        .collect();
    let unique: std::collections::HashSet<&str> = iface_names.iter().copied().collect();
    assert_eq!(
        iface_names.len(),
        unique.len(),
        "must not emit duplicate interface names: {iface_names:?}\n{}",
        ts_out.text
    );
    assert!(unique.contains("RootUserAddress"));
    assert!(unique.contains("RootCompanyAddress"));
    assert!(unique.contains("RootABC"));
    assert!(unique.contains("RootABC2"));
}

#[test]
fn pipeline_empty_cancel_and_final_step_preview_truncation() {
    let reg = ToolRegistry::with_builtin_tools();

    // Empty pipeline checks cancellation token.
    let empty = Pipeline::from_steps(vec![]);
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(empty
        .execute_with_trace(
            &reg,
            &ToolInput::from_text("hi"),
            &cancelled,
            StepCapture::Skip,
        )
        .is_err());

    // Final step > 64 KiB output is truncated in StepTrace.output_text when StepCapture::Capture is set,
    // while final_output.text stays intact and output_bytes reports true size.
    let pipe = Pipeline::parse("base64-encode").unwrap();
    let big_input = "A".repeat(80 * 1024);
    let result = pipe
        .execute_with_trace(
            &reg,
            &ToolInput::from_text(big_input),
            &CancellationToken::new(),
            StepCapture::Capture,
        )
        .unwrap();
    assert!(result.final_output.text.len() > 100 * 1024);
    let last_trace = result.steps.last().unwrap();
    assert_eq!(last_trace.output_bytes, result.final_output.text.len());
    let preview = last_trace.output_text.as_str();
    assert!(preview.ends_with('…'));
    assert!(
        preview.len() <= 64 * 1024 + 4,
        "final step trace preview should be capped at 64 KiB: {}",
        preview.len()
    );
}

#[test]
fn keycode_info_declares_supports_key_capture() {
    let reg = ToolRegistry::with_builtin_tools();
    assert!(reg.get("keycode-info").unwrap().supports_key_capture());
    assert!(!reg.get("json-format").unwrap().supports_key_capture());
    assert!(!reg.get("benchmark").unwrap().supports_key_capture());
}

#[test]
fn schema_gen_mixed_3_element_array_does_not_revive_uuid_or_timestamp() {
    let reg = ToolRegistry::with_builtin_tools();

    let mixed_uuid = r#"[
        {"id":"550e8400-e29b-41d4-a716-446655440000"},
        {"id":"plain"},
        {"id":"550e8400-e29b-41d4-a716-446655440001"}
    ]"#;
    let uuid_ddl = run(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(mixed_uuid),
        &[("target", "sql-ddl"), ("root_name", "Events")],
    )
    .unwrap();
    assert!(
        uuid_ddl.text.contains("id VARCHAR(255)"),
        "3-element mixed UUID array must stay VARCHAR(255): {}",
        uuid_ddl.text
    );
    assert!(
        !uuid_ddl.text.contains("UUID"),
        "3-element mixed UUID array must not revive UUID: {}",
        uuid_ddl.text
    );

    let mixed_ts = r#"[
        {"ts":"2026-01-01T00:00:00Z"},
        {"ts":"not-a-timestamp"},
        {"ts":"2026-01-02T12:30:00Z"}
    ]"#;
    let ts_ddl = run(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(mixed_ts),
        &[("target", "sql-ddl"), ("root_name", "Logs")],
    )
    .unwrap();
    assert!(
        ts_ddl.text.contains("ts VARCHAR(255)"),
        "3-element mixed timestamp array must stay VARCHAR(255): {}",
        ts_ddl.text
    );
    assert!(
        !ts_ddl.text.contains("TIMESTAMPTZ"),
        "3-element mixed timestamp array must not revive TIMESTAMPTZ: {}",
        ts_ddl.text
    );
}

#[test]
fn code_diff_tsx_text_apostrophes_do_not_swallow_closing_tags() {
    let reg = ToolRegistry::with_builtin_tools();

    let single_apostrophe = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "const A = () => <p>It's a test</p>;",
            "const A = () => <p>It's a real test</p>;",
        ),
        &[("language", "tsx")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(single_apostrophe["equal"], false, "{single_apostrophe}");
    assert_eq!(single_apostrophe["total_changes"], 1, "{single_apostrophe}");
    assert_eq!(single_apostrophe["changes"][0]["right"]["text"], "real");

    let multi_apostrophe = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "const A = () => <p>We don't and won't break</p>;",
            "const A = () => <p>We don't and won't fail</p>;",
        ),
        &[("language", "tsx")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(multi_apostrophe["equal"], false, "{multi_apostrophe}");
    assert_eq!(multi_apostrophe["total_changes"], 1, "{multi_apostrophe}");
    assert_eq!(multi_apostrophe["changes"][0]["left"]["text"], "break");
    assert_eq!(multi_apostrophe["changes"][0]["right"]["text"], "fail");

    let attr_diff = run(
        &reg,
        "code-diff",
        &ToolInput::from_pair(
            "const B = () => <div title=\"it's ok\">Hello</div>;",
            "const B = () => <div title=\"it's fine\">Hello</div>;",
        ),
        &[("language", "tsx")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(attr_diff["equal"], false, "{attr_diff}");
    assert_eq!(attr_diff["total_changes"], 1, "{attr_diff}");
    assert_eq!(attr_diff["changes"][0]["left"]["text"], "\"it's ok\"");
    assert_eq!(attr_diff["changes"][0]["right"]["text"], "\"it's fine\"");
}
