//! Upstream differential regressions for `ferkit-core`:
//! - OpenAPI 3.0/3.1 compatibility matrix (aligned with `oasdiff` rules)
//! - Structural code diff matrix across 7 languages (aligned with Difftastic semantics)
//! - Tabular analytics matrix (`csv-query`, `csv-stats`, `csv-join`, `csv-diff`, `csv-pivot`, `data-profile`)
//! - SVG optimizer reference/whitespace/style preservation regressions

#![cfg(feature = "full")]
#![forbid(unsafe_code)]

use ferkit_core::{CancellationToken, ToolError, ToolInput, ToolOptions, ToolOutput, ToolRegistry};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::Value;

fn run_single(
    reg: &ToolRegistry,
    tool_id: &str,
    input: &str,
    pairs: &[(&str, &str)],
) -> ToolOutput {
    let tool = reg
        .get(tool_id)
        .unwrap_or_else(|| panic!("missing tool `{tool_id}`"));
    let opts = ToolOptions::from_pairs(&tool.options_schema(), pairs.iter().copied())
        .unwrap_or_else(|e| panic!("invalid options for `{tool_id}`: {e}"));
    tool.execute(
        &ToolInput::from_text(input),
        &opts,
        &CancellationToken::new(),
    )
    .unwrap_or_else(|e| panic!("tool `{tool_id}` failed: {e}"))
}

fn run_pair(
    reg: &ToolRegistry,
    tool_id: &str,
    left: &str,
    right: &str,
    pairs: &[(&str, &str)],
) -> ToolOutput {
    let tool = reg
        .get(tool_id)
        .unwrap_or_else(|| panic!("missing tool `{tool_id}`"));
    let opts = ToolOptions::from_pairs(&tool.options_schema(), pairs.iter().copied())
        .unwrap_or_else(|e| panic!("invalid options for `{tool_id}`: {e}"));
    tool.execute(
        &ToolInput::from_pair(left, right),
        &opts,
        &CancellationToken::new(),
    )
    .unwrap_or_else(|e| panic!("tool `{tool_id}` failed: {e}"))
}

fn structured(out: &ToolOutput) -> &Value {
    out.structured
        .as_ref()
        .expect("expected structured JSON output")
}

fn approx_eq(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} (±{eps}), got {actual}"
    );
}

fn has_rule(data: &Value, rule_id: &str, severity: &str) -> bool {
    data["changes"]
        .as_array()
        .expect("changes array")
        .iter()
        .any(|c| c["rule_id"] == rule_id && c["severity"] == severity)
}

// ============================================================================
// 1. OpenAPI compatibility matrix (aligned with oasdiff rules)
// ============================================================================

#[test]
fn openapi_diff_breaking_matrix() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. Endpoint / operation removed
    let base = r#"
openapi: 3.0.3
paths:
  /pets:
    get:
      responses:
        '200':
          description: OK
  /orders:
    post:
      responses:
        '201':
          description: Created
"#;
    let removed_op = r#"
openapi: 3.0.3
paths:
  /pets:
    get:
      responses:
        '200':
          description: OK
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        base,
        removed_op,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert!(data["breaking_count"].as_u64().expect("breaking_count") > 0);
    assert!(has_rule(data, "operation-removed", "breaking"));

    // 2. New required query and header parameters
    let old_params = r#"
openapi: 3.0.3
paths:
  /items:
    get:
      parameters: []
      responses:
        '200':
          description: OK
"#;
    let new_req_params = r#"
openapi: 3.0.3
paths:
  /items:
    get:
      parameters:
        - name: tenant
          in: query
          required: true
          schema: { type: string }
        - name: X-Api-Key
          in: header
          required: true
          schema: { type: string }
      responses:
        '200':
          description: OK
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        old_params,
        new_req_params,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert_eq!(data["breaking_count"], 2);
    assert!(has_rule(data, "parameter-added", "breaking"));

    // 3. New required request body property + request enum narrowed + request nullable removed
    let old_req = r#"
openapi: 3.0.3
paths:
  /users:
    post:
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              required: [name]
              properties:
                name: { type: string }
                role:
                  type: string
                  enum: [admin, editor, viewer]
                nickname:
                  type: string
                  nullable: true
      responses:
        '200':
          description: OK
"#;
    let new_req = r#"
openapi: 3.0.3
paths:
  /users:
    post:
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              required: [name, email]
              properties:
                name: { type: string }
                email: { type: string }
                role:
                  type: string
                  enum: [admin, editor]
                nickname:
                  type: string
                  nullable: false
      responses:
        '200':
          description: OK
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        old_req,
        new_req,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert!(data["breaking_count"].as_u64().expect("breaking_count") >= 3);
    assert!(has_rule(data, "required-added", "breaking"));
    assert!(has_rule(data, "enum-changed", "breaking"));
    assert!(has_rule(data, "nullable-changed", "breaking"));

    // 4. Response field type changed + response status code removed + response became nullable
    let old_resp = r#"
openapi: 3.0.3
paths:
  /users/{id}:
    get:
      parameters:
        - name: id
          in: path
          required: true
          schema: { type: string }
      responses:
        '200':
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  age: { type: string }
                  email:
                    type: string
                    nullable: false
        '202':
          description: Accepted
"#;
    let new_resp = r#"
openapi: 3.0.3
paths:
  /users/{id}:
    get:
      parameters:
        - name: id
          in: path
          required: true
          schema: { type: string }
      responses:
        '200':
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  age: { type: integer }
                  email:
                    type: string
                    nullable: true
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        old_resp,
        new_resp,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert!(data["breaking_count"].as_u64().expect("breaking_count") >= 3);
    assert!(has_rule(data, "type-changed", "breaking"));
    assert!(has_rule(data, "response-removed", "breaking"));
    assert!(has_rule(data, "nullable-changed", "breaking"));
}

#[test]
fn openapi_diff_compatible_and_equivalence_matrix() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. Endpoint added, optional query param added, request enum widened, response enum narrowed,
    //    path parameter renamed
    let old_spec = r#"
openapi: 3.0.3
paths:
  /pets/{id}:
    get:
      parameters:
        - name: id
          in: path
          required: true
          schema: { type: string }
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              properties:
                tier:
                  type: string
                  enum: [free, pro]
      responses:
        '200':
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  status:
                    type: string
                    enum: [ok, queued, archived]
"#;
    let new_spec = r#"
openapi: 3.0.3
paths:
  /pets/{petId}:
    get:
      parameters:
        - name: petId
          in: path
          required: true
          schema: { type: string }
        - name: include_meta
          in: query
          required: false
          schema: { type: boolean }
      requestBody:
        required: true
        content:
          application/json:
            schema:
              type: object
              properties:
                tier:
                  type: string
                  enum: [free, pro, enterprise]
      responses:
        '200':
          description: OK
          content:
            application/json:
              schema:
                type: object
                properties:
                  status:
                    type: string
                    enum: [ok, queued]
  /health:
    get:
      responses:
        '200':
          description: Healthy
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        old_spec,
        new_spec,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert_eq!(
        data["breaking_count"], 0,
        "unexpected breaking changes: {data}"
    );
    assert!(has_rule(data, "operation-added", "compatible"));
    assert!(has_rule(data, "parameter-added", "compatible"));
    assert!(has_rule(data, "enum-changed", "compatible"));
    assert!(has_rule(data, "path-parameter-renamed", "compatible"));

    // 2. Equivalent JSON vs YAML specs produce zero changes
    let yaml_spec = r#"
openapi: "3.1.0"
paths:
  /v1/ping:
    get:
      responses:
        "200":
          description: OK
          content:
            application/json:
              schema:
                type: object
                required: [ok]
                properties:
                  ok:
                    type: boolean
"#;
    let json_spec = r#"{
  "openapi": "3.1.0",
  "paths": {
    "/v1/ping": {
      "get": {
        "responses": {
          "200": {
            "description": "OK",
            "content": {
              "application/json": {
                "schema": {
                  "type": "object",
                  "required": ["ok"],
                  "properties": {
                    "ok": { "type": "boolean" }
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        yaml_spec,
        json_spec,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert_eq!(data["total_changes"], 0);
    assert_eq!(data["breaking_count"], 0);

    // 3. Local $ref resolution equivalence
    let inline_spec = r#"
openapi: 3.0.3
paths:
  /pets:
    get:
      responses:
        '200':
          description: OK
          content:
            application/json:
              schema:
                type: object
                required: [id]
                properties:
                  id: { type: integer }
"#;
    let ref_spec = r#"
openapi: 3.0.3
components:
  schemas:
    Pet:
      type: object
      required: [id]
      properties:
        id: { type: integer }
  responses:
    PetOk:
      description: OK
      content:
        application/json:
          schema:
            $ref: '#/components/schemas/Pet'
paths:
  /pets:
    get:
      responses:
        '200':
          $ref: '#/components/responses/PetOk'
"#;
    let out = run_pair(
        &reg,
        "openapi-diff",
        inline_spec,
        ref_spec,
        &[("output", "json")],
    );
    let data = structured(&out);
    assert_eq!(data["total_changes"], 0);
    assert_eq!(data["breaking_count"], 0);
}

// ============================================================================
// 2. Code structural diff matrix (aligned with Difftastic semantics)
// ============================================================================

#[test]
fn code_diff_whitespace_invariance_across_all_seven_languages() {
    let reg = ToolRegistry::with_builtin_tools();
    let cases: &[(&str, &str, &str)] = &[
        (
            "rust",
            "fn add(a:i32,b:i32)->i32{let s=a+b;s}",
            "fn add(\n    a: i32,\n    b: i32\n) -> i32 {\n    let s = a + b;\n    s\n}\n",
        ),
        (
            "javascript",
            "function add(a,b){const s=a+b;return s;}",
            "function add( a , b ) {\n  const s = a + b;\n  return s;\n}\n",
        ),
        (
            "typescript",
            "export function add(a:number,b:number):number{return a+b;}",
            "export function add(\n  a: number,\n  b: number\n): number {\n  return a + b;\n}\n",
        ),
        (
            "tsx",
            "export const Card=(p:{title:string})=>(<div className=\"box\"><span>{p.title}</span></div>);",
            "export const Card = (p: { title: string }) => (\n  <div className=\"box\">\n    <span>{p.title}</span>\n  </div>\n);\n",
        ),
        (
            "json",
            r#"{"id":1,"tags":["a","b"],"nested":{"ok":true}}"#,
            "{\n  \"id\": 1,\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ],\n  \"nested\": {\n    \"ok\": true\n  }\n}\n",
        ),
        (
            "python",
            "def add(x,y):\n    return x+y\n",
            "def add( x ,  y ) :\n\n        return   x + y\n",
        ),
        (
            "go",
            "package main\nfunc add(a int,b int)int{return a+b}",
            "package main\n\nfunc add(a int, b int) int {\n\treturn a + b\n}\n",
        ),
    ];

    for &(lang, left, right) in cases {
        let out = run_pair(
            &reg,
            "code-diff",
            left,
            right,
            &[("language", lang), ("output", "json")],
        );
        let data = structured(&out);
        assert_eq!(
            data["equal"], true,
            "whitespace-only diff should be equal for `{lang}`: {data}"
        );
        assert_eq!(data["total_changes"], 0);
    }
}

#[test]
fn code_diff_comment_toggle_and_string_whitespace_sensitivity() {
    let reg = ToolRegistry::with_builtin_tools();

    // Comment-only edits across all comment-supporting languages
    let comment_cases: &[(&str, &str, &str)] = &[
        (
            "rust",
            "fn f() { let x = 1; }",
            "// note\nfn f() { let x = 1; }",
        ),
        ("javascript", "const x = 1;", "// note\nconst x = 1;"),
        (
            "typescript",
            "const x: number = 1;",
            "/* note */\nconst x: number = 1;",
        ),
        (
            "tsx",
            "const el = <div />;",
            "// jsx note\nconst el = <div />;",
        ),
        ("python", "x = 1\n", "# py note\nx = 1\n"),
        (
            "go",
            "package main\nvar x = 1\n",
            "package main\n// go note\nvar x = 1\n",
        ),
    ];

    for &(lang, left, right) in comment_cases {
        let ignored = run_pair(
            &reg,
            "code-diff",
            left,
            right,
            &[
                ("language", lang),
                ("ignore_comments", "true"),
                ("output", "json"),
            ],
        );
        let ignored_data = structured(&ignored);
        assert_eq!(
            ignored_data["equal"], true,
            "ignore_comments=true failed for `{lang}`: {ignored_data}"
        );

        let kept = run_pair(
            &reg,
            "code-diff",
            left,
            right,
            &[
                ("language", lang),
                ("ignore_comments", "false"),
                ("output", "json"),
            ],
        );
        let kept_data = structured(&kept);
        assert_eq!(
            kept_data["equal"], false,
            "ignore_comments=false must report comment edit for `{lang}`"
        );
        assert!(kept_data["total_changes"].as_u64().expect("total_changes") > 0);
    }

    // String literal internal whitespace differences MUST be detected in ALL 7 languages
    let string_cases: &[(&str, &str, &str)] = &[
        (
            "rust",
            r#"const S: &str = "hello world";"#,
            r#"const S: &str = "hello  world";"#,
        ),
        (
            "javascript",
            r#"const s = "hello world";"#,
            r#"const s = "hello  world";"#,
        ),
        (
            "typescript",
            r#"const s: string = "hello world";"#,
            r#"const s: string = "hello  world";"#,
        ),
        (
            "tsx",
            r#"const el = <div title="hello world" />;"#,
            r#"const el = <div title="hello  world" />;"#,
        ),
        (
            "json",
            r#"{"msg":"hello world"}"#,
            r#"{"msg":"hello  world"}"#,
        ),
        ("python", "s = \"hello world\"\n", "s = \"hello  world\"\n"),
        (
            "go",
            "package main\nvar s = \"hello world\"\n",
            "package main\nvar s = \"hello  world\"\n",
        ),
    ];

    for &(lang, left, right) in string_cases {
        let out = run_pair(
            &reg,
            "code-diff",
            left,
            right,
            &[("language", lang), ("output", "json")],
        );
        let data = structured(&out);
        assert_eq!(
            data["equal"], false,
            "string internal whitespace diff must be detected for `{lang}`"
        );
        assert_eq!(data["total_changes"], 1);
    }
}

#[test]
fn code_diff_exact_single_token_byte_range_and_text_fallback() {
    let reg = ToolRegistry::with_builtin_tools();

    let token_cases: &[(&str, &str, &str, &str, &str)] = &[
        (
            "rust",
            "fn f() -> i32 { 42 }",
            "fn f() -> i32 { 99 }",
            "42",
            "99",
        ),
        (
            "javascript",
            "const v = \"alpha\";",
            "const v = \"beta\";",
            "\"alpha\"",
            "\"beta\"",
        ),
        (
            "json",
            r#"{"count":10,"ok":true}"#,
            r#"{"count":25,"ok":true}"#,
            "10",
            "25",
        ),
        (
            "python",
            "total = 100 + 1\n",
            "total = 200 + 1\n",
            "100",
            "200",
        ),
        (
            "go",
            "package main\nconst n = 7\n",
            "package main\nconst n = 8\n",
            "7",
            "8",
        ),
    ];

    for &(lang, left, right, expected_left, expected_right) in token_cases {
        let out = run_pair(
            &reg,
            "code-diff",
            left,
            right,
            &[("language", lang), ("output", "json")],
        );
        let data = structured(&out);
        assert_eq!(data["equal"], false);
        assert_eq!(data["total_changes"], 1);
        let change = &data["changes"][0];
        assert_eq!(change["kind"], "modified");
        assert_eq!(change["left"]["text"], expected_left);
        assert_eq!(change["right"]["text"], expected_right);

        let l_start = change["left"]["start"].as_u64().expect("left.start") as usize;
        let l_end = change["left"]["end"].as_u64().expect("left.end") as usize;
        let r_start = change["right"]["start"].as_u64().expect("right.start") as usize;
        let r_end = change["right"]["end"].as_u64().expect("right.end") as usize;
        assert_eq!(&left[l_start..l_end], expected_left);
        assert_eq!(&right[r_start..r_end], expected_right);
    }

    // Parse failure with fallback=error fails, while fallback=text falls back gracefully
    let broken_left = "fn broken( {";
    let broken_right = "fn broken( { let x = 1; }";
    let tool = reg.get("code-diff").expect("code-diff");
    let err_opts = ToolOptions::from_pairs(
        &tool.options_schema(),
        [("language", "rust"), ("fallback", "error")],
    )
    .expect("err_opts");
    let err = tool
        .execute(
            &ToolInput::from_pair(broken_left, broken_right),
            &err_opts,
            &CancellationToken::new(),
        )
        .expect_err("expected parse error with fallback=error");
    assert!(matches!(err, ToolError::InvalidInput(_)));

    let fallback_out = run_pair(
        &reg,
        "code-diff",
        broken_left,
        broken_right,
        &[("language", "rust"), ("fallback", "text")],
    );
    assert!(fallback_out.text.starts_with("Text fallback:"));
    let fb_data = structured(&fallback_out);
    assert!(
        fb_data["fallback"]
            .as_str()
            .is_some_and(|msg| !msg.is_empty()),
        "expected fallback error reason in structured output: {fb_data}"
    );
}

// ============================================================================
// 3. Tabular analytics matrix (aligned with qsv / xan semantics)
// ============================================================================

#[test]
fn csv_query_sort_leading_zeros_filters_multiline_and_paging() {
    let reg = ToolRegistry::with_builtin_tools();

    // Numeric vs lexicographic sort & leading-zero preservation
    let sample = "id,amount,tag,note\n001,10,alpha-one,\"first\nline\"\n002,2,beta-two,second\n003,100,alpha-two,third\n004,20,gamma-one,fourth";
    let sorted = run_single(&reg, "csv-query", sample, &[("sort", "amount")]);
    let lines: Vec<&str> = sorted.text.lines().collect();
    assert_eq!(lines[0], "id,amount,tag,note");
    assert!(lines[1].starts_with("002,2,"));
    // 001 has a quoted multiline cell so check order via substring offsets
    let pos_002 = sorted.text.find("002,2,").expect("002");
    let pos_001 = sorted.text.find("001,10,").expect("001");
    let pos_004 = sorted.text.find("004,20,").expect("004");
    let pos_003 = sorted.text.find("003,100,").expect("003");
    assert!(pos_002 < pos_001 && pos_001 < pos_004 && pos_004 < pos_003);
    assert!(sorted.text.contains("\"first\nline\""));

    // Compound JSON {"all":[...]} and {"any":[...]} with contains / starts_with / ends_with
    let compound_filter = r#"{"all":[["amount",">=",10],{"any":[["tag","starts_with","alpha"],["tag","ends_with","-one"]]},["note","contains","f"]]}"#;
    let filtered = run_single(
        &reg,
        "csv-query",
        sample,
        &[("filter", compound_filter), ("sort", "amount")],
    );
    let data = structured(&filtered);
    assert_eq!(data["rows"], 2);
    assert!(filtered.text.contains("001,10,alpha-one,\"first\nline\""));
    assert!(filtered.text.contains("004,20,gamma-one,fourth"));

    // Offset / limit pagination + select projection
    let paged = run_single(
        &reg,
        "csv-query",
        sample,
        &[
            ("select", "id,amount"),
            ("sort", "amount"),
            ("offset", "1"),
            ("limit", "2"),
        ],
    );
    assert_eq!(paged.text, "id,amount\n001,10\n004,20");
    assert_eq!(structured(&paged)["rows"], 2);
}

#[test]
fn csv_stats_welford_null_rate_median_and_frequencies() {
    let reg = ToolRegistry::with_builtin_tools();

    // Even count: [2, 4, 4, 4, 5, 5, 7, 9] -> mean=5, pop var=4, pop stddev=2, median=4.5
    // Plus 2 blank cells -> 10 total rows, null_count=2, null_rate=0.2
    let even_csv = "val,cat\n2,a\n4,a\n4,b\n4,a\n5,b\n5,c\n7,a\n9,c\n,\n,";
    let out = run_single(&reg, "csv-stats", even_csv, &[]);
    let data = structured(&out);
    assert_eq!(data["rows"], 10);

    let val_col = &data["columns"][0];
    assert_eq!(val_col["name"], "val");
    assert_eq!(val_col["null_count"], 2);
    approx_eq(
        val_col["null_rate"].as_f64().expect("null_rate"),
        0.2,
        1e-12,
    );
    assert_eq!(val_col["numeric_count"], 8);
    approx_eq(val_col["mean"].as_f64().expect("mean"), 5.0, 1e-12);
    approx_eq(val_col["variance"].as_f64().expect("variance"), 4.0, 1e-12);
    approx_eq(val_col["stddev"].as_f64().expect("stddev"), 2.0, 1e-12);
    approx_eq(
        val_col["sample_variance"]
            .as_f64()
            .expect("sample_variance"),
        32.0 / 7.0,
        1e-12,
    );
    approx_eq(val_col["median"].as_f64().expect("median"), 4.5, 1e-12);

    let cat_col = &data["columns"][1];
    assert_eq!(cat_col["frequencies"]["a"], 4);
    assert_eq!(cat_col["frequencies"]["b"], 2);
    assert_eq!(cat_col["frequencies"]["c"], 2);

    // Odd count median: [10, 1, 2] -> median=2.0
    let odd_csv = "x\n10\n1\n2";
    let odd_out = run_single(&reg, "csv-stats", odd_csv, &[]);
    approx_eq(
        structured(&odd_out)["columns"][0]["median"]
            .as_f64()
            .expect("odd median"),
        2.0,
        1e-12,
    );
}

#[test]
fn csv_join_inner_left_full_duplicate_right_and_composite_keys() {
    let reg = ToolRegistry::with_builtin_tools();

    let left = "org,id,name\nacme,1,Ada\nacme,2,Bob\nbeta,1,Cara";
    let right = "org,id,role\nacme,1,dev\nacme,1,lead\nbeta,2,ops";

    let inner = run_pair(
        &reg,
        "csv-join",
        left,
        right,
        &[("keys", "org,id"), ("join", "inner")],
    );
    assert_eq!(structured(&inner)["rows"], 2);
    assert_eq!(
        inner.text,
        "org,id,name,role\nacme,1,Ada,dev\nacme,1,Ada,lead"
    );

    let left_join = run_pair(
        &reg,
        "csv-join",
        left,
        right,
        &[("keys", "org,id"), ("join", "left")],
    );
    assert_eq!(structured(&left_join)["rows"], 4);
    assert!(left_join.text.contains("acme,2,Bob,"));
    assert!(left_join.text.contains("beta,1,Cara,"));

    let full_join = run_pair(
        &reg,
        "csv-join",
        left,
        right,
        &[("keys", "org,id"), ("join", "full")],
    );
    assert_eq!(structured(&full_join)["rows"], 5);
    assert!(full_join.text.contains("beta,2,,ops"));
}

#[test]
fn csv_diff_reordering_invariance_single_cell_and_ignore_columns() {
    let reg = ToolRegistry::with_builtin_tools();

    let left = "id,name,updated_at\n1,Ada,2026-01-01\n2,Bob,2026-01-01\n3,Cara,2026-01-01";
    let reordered = "id,name,updated_at\n3,Cara,2026-01-01\n1,Ada,2026-01-01\n2,Bob,2026-01-01";

    // Row reordering yields 0 changes
    let same = run_pair(&reg, "csv-diff", left, reordered, &[("keys", "id")]);
    assert_eq!(structured(&same)["total_changes"], 0);

    // Single-cell value change localization
    let edited = "id,name,updated_at\n3,Cara,2026-01-01\n1,Ada,2026-01-01\n2,Robert,2026-01-02";
    let diff = run_pair(&reg, "csv-diff", left, edited, &[("keys", "id")]);
    let data = structured(&diff);
    assert_eq!(data["total_changes"], 2);
    let name_change = data["changes"]
        .as_array()
        .expect("changes")
        .iter()
        .find(|c| c["column"] == "name")
        .expect("name change");
    assert_eq!(name_change["kind"], "modified");
    assert_eq!(name_change["key"][0], "2");
    assert_eq!(name_change["before"], "Bob");
    assert_eq!(name_change["after"], "Robert");

    // Ignored column suppresses updated_at change
    let ignored = run_pair(
        &reg,
        "csv-diff",
        left,
        edited,
        &[("keys", "id"), ("ignore_columns", "updated_at")],
    );
    let ign_data = structured(&ignored);
    assert_eq!(ign_data["total_changes"], 1);
    assert_eq!(ign_data["changes"][0]["column"], "name");
}

#[test]
fn csv_pivot_aggregations_and_unpivot_roundtrip() {
    let reg = ToolRegistry::with_builtin_tools();

    let tidy = "group,month,amount\nA,Jan,2\nA,Jan,6\nA,Feb,10\nB,Jan,5";

    let sum_out = run_single(
        &reg,
        "csv-pivot",
        tidy,
        &[
            ("rows", "group"),
            ("column", "month"),
            ("value", "amount"),
            ("aggregate", "sum"),
        ],
    );
    assert_eq!(sum_out.text, "group,Feb,Jan\nA,10,8\nB,,5");

    let count_out = run_single(
        &reg,
        "csv-pivot",
        tidy,
        &[
            ("rows", "group"),
            ("column", "month"),
            ("value", "amount"),
            ("aggregate", "count"),
        ],
    );
    assert_eq!(count_out.text, "group,Feb,Jan\nA,1,2\nB,,1");

    let mean_out = run_single(
        &reg,
        "csv-pivot",
        tidy,
        &[
            ("rows", "group"),
            ("column", "month"),
            ("value", "amount"),
            ("aggregate", "mean"),
        ],
    );
    assert_eq!(mean_out.text, "group,Feb,Jan\nA,10,4\nB,,5");

    let min_out = run_single(
        &reg,
        "csv-pivot",
        tidy,
        &[
            ("rows", "group"),
            ("column", "month"),
            ("value", "amount"),
            ("aggregate", "min"),
        ],
    );
    assert_eq!(min_out.text, "group,Feb,Jan\nA,10,2\nB,,5");

    let max_out = run_single(
        &reg,
        "csv-pivot",
        tidy,
        &[
            ("rows", "group"),
            ("column", "month"),
            ("value", "amount"),
            ("aggregate", "max"),
        ],
    );
    assert_eq!(max_out.text, "group,Feb,Jan\nA,10,6\nB,,5");

    // Unpivot round-trip from pivoted sum table
    let unpivoted = run_single(
        &reg,
        "csv-pivot",
        &sum_out.text,
        &[("direction", "unpivot"), ("rows", "group")],
    );
    assert_eq!(
        unpivoted.text,
        "group,column,value\nA,Feb,10\nA,Jan,8\nB,Feb,\nB,Jan,5"
    );
}

#[test]
fn data_profile_iqr_outlier_detection_and_mixed_type_diagnostics() {
    let reg = ToolRegistry::with_builtin_tools();

    let csv = "score,mixed\n1,42\n2,true\n2,hello\n3,99\n100,world";
    let out = run_single(&reg, "data-profile", csv, &[]);
    let data = structured(&out);
    assert_eq!(data["rows"], 5);

    let score_col = &data["columns"][0];
    assert_eq!(score_col["name"], "score");
    assert_eq!(score_col["type"], "number");
    let outliers = score_col["outliers"].as_array().expect("outliers array");
    assert_eq!(outliers.len(), 1);
    assert_eq!(outliers[0]["row"], 5);
    approx_eq(
        outliers[0]["value"].as_f64().expect("outlier value"),
        100.0,
        1e-12,
    );

    let mixed_col = &data["columns"][1];
    assert_eq!(mixed_col["name"], "mixed");
    assert_eq!(mixed_col["type"], "mixed");
    let types: Vec<&str> = mixed_col["types"]
        .as_array()
        .expect("types array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(types.contains(&"number"));
    assert!(types.contains(&"boolean"));
    assert!(types.contains(&"text"));
}

// ============================================================================
// 4. SVG optimizer preservation regressions
// ============================================================================

#[test]
fn svg_optimize_preserves_defs_gradients_clip_mask_urls_text_ws_style_and_ids() {
    let reg = ToolRegistry::with_builtin_tools();

    let raw_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" version="1.1" viewBox="0, 0, 120, 80" opacity="1.0">
  <!-- removable comment -->
  <metadata><dc:title>Removable</dc:title></metadata>
  <defs>
    <linearGradient id="grad1" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#112233"/>
      <stop offset="100%" stop-color="#445566"/>
    </linearGradient>
    <clipPath id="clip1">
      <rect x="0" y="0" width="100" height="60"/>
    </clipPath>
    <mask id="mask1">
      <rect x="0" y="0" width="120" height="80" fill="#ffffff"/>
    </mask>
  </defs>
  <style>.label { fill: #222; font-family: monospace; }</style>
  <g></g>
  <g id="layer-main" clip-path="url(#clip1)" mask="url(#mask1)">
    <path id="curve1" fill="url(#grad1)" fill-opacity="1.0" d="M 10.0000 20.0000 L 30.5000 40.2500 Z"/>
    <text id="caption" class="label   primary">  keep   spaces  </text>
  </g>
</svg>"##;

    let out = run_single(&reg, "svg-optimize", raw_svg, &[("precision", "2")]);
    let data = structured(&out);
    assert!(
        out.text.len() <= raw_svg.len(),
        "optimized SVG should be smaller or equal"
    );
    assert_eq!(data["output_bytes"], out.text.len());
    assert!(data["bytes_saved"].as_i64().expect("bytes_saved") > 0);

    // Must remain valid well-formed XML
    let mut reader = Reader::from_str(&out.text);
    let mut depth = 0usize;
    loop {
        match reader.read_event().expect("valid XML event") {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.checked_sub(1).expect("balanced end tag"),
            Event::Eof => break,
            _ => {}
        }
    }
    assert_eq!(depth, 0);

    // Preserved semantic structures and references
    for required in [
        "<defs>",
        "<linearGradient",
        r#"id="grad1""#,
        "<clipPath",
        r#"id="clip1""#,
        "<mask",
        r#"id="mask1""#,
        r#"fill="url(#grad1)""#,
        r#"clip-path="url(#clip1)""#,
        r#"mask="url(#mask1)""#,
        r#"id="layer-main""#,
        r#"id="curve1""#,
        r#"<text id="caption" class="label primary">  keep   spaces  </text>"#,
        "<style>.label { fill: #222; font-family: monospace; }</style>",
    ] {
        assert!(
            out.text.contains(required),
            "expected optimized SVG to preserve `{required}`, got:\n{}",
            out.text
        );
    }

    // Stripped redundant metadata/comments/default attrs
    assert!(!out.text.contains("removable comment"));
    assert!(!out.text.contains("<metadata>"));
    assert!(!out.text.contains(r#"version="1.1""#));
    assert!(!out.text.contains(r#"opacity="1.0""#));
    assert!(!out.text.contains("<g></g>"));
}
