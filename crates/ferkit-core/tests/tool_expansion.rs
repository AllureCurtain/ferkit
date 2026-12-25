use ferkit_core::{
    CancellationToken, Pipeline, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use serde_json::json;

fn run(id: &str, input: ToolInput, pairs: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = ToolRegistry::with_builtin_tools().get(id).unwrap();
    let opts = ToolOptions::from_pairs(&tool.options_schema(), pairs.iter().copied())?;
    tool.execute(&input, &opts, &CancellationToken::new())
}

#[test]
fn json_lines_chunk_boundaries_errors_and_lossless_round_trip() {
    let path = std::env::temp_dir().join(format!("ferkit-jsonl-{}.jsonl", std::process::id()));
    let data = format!(
        "\u{feff}\"{}汉\"\r\n \r\n{{!\r\nfalse\nnull\n[]\n12345678901234567890123",
        "a".repeat(65531)
    );
    std::fs::write(&path, &data).unwrap();
    let result = run(
        "jsonl-convert",
        ToolInput::from_file(&path),
        &[("on_error", "skip")],
    )
    .unwrap();
    std::fs::remove_file(path).unwrap();
    let info = result.structured.unwrap();
    assert_eq!(info["records"], 5);
    assert_eq!(info["skipped_blank"], 1);
    assert_eq!(info["errors"][0]["line"], 3);
    assert!(result
        .text
        .ends_with("汉\",false,null,[],12345678901234567890123]"));
    assert!(run(
        "jsonl-convert",
        ToolInput::from_text(data),
        &[("blank_lines", "error")]
    )
    .unwrap_err()
    .to_string()
    .contains("line 2"));
    let report = Pipeline::parse("jsonl-convert direction=array-to-jsonl | jsonl-convert")
        .unwrap()
        .execute(
            &ToolRegistry::with_builtin_tools(),
            &ToolInput::from_text("[true, {\n\"x\":\"a\\nb\"\n}, 12345678901234567890123]"),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(
        report.final_output.text,
        r#"[true,{"x":"a\nb"},12345678901234567890123]"#
    );
    assert!(run(
        "jsonl-convert",
        ToolInput::from_text("{}"),
        &[("direction", "array-to-jsonl")]
    )
    .is_err());
}

#[test]
fn unicode_graphemes_normalization_and_control_offsets() {
    let text = "e\u{301}👩‍💻";
    let result = run(
        "unicode-inspect",
        ToolInput::from_text(text),
        &[
            ("normalization", "nfc"),
            ("unit", "grapheme"),
            ("output", "normalized"),
        ],
    )
    .unwrap();
    assert_eq!(result.text, "é👩‍💻");
    let d = result.structured.unwrap();
    assert_eq!(
        json!([
            d["utf8_bytes"],
            d["utf16_units"],
            d["scalars"],
            d["graphemes"]
        ]),
        json!([14, 7, 5, 2])
    );
    assert_eq!(d["units"][1]["start"], 3);
    assert_eq!(d["matches"][0]["start"], 7);
    let result = run(
        "unicode-inspect",
        ToolInput::from_text("Ａ\u{202e}A"),
        &[("normalization", "nfkc"), ("limit", "1")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(result["truncated"], true);
    assert_eq!(result["matches"][0]["kind"], "bidi");
    assert_eq!(result["normalized"], "A\u{202e}A");
}

#[test]
fn raw_charset_bytes_and_pipeline_attachments() {
    let text = ToolInput::from_text("中文");
    let result = run("charset-convert", text.clone(), &[("to", "gbk")]).unwrap();
    assert_eq!(result.binary.unwrap().bytes, [0xd6, 0xd0, 0xce, 0xc4]);
    let recipe="charset-convert to=gbk | charset-convert input_encoding=previous-binary from=gbk to=utf-16be bom=add";
    let report = Pipeline::parse(recipe)
        .unwrap()
        .execute(
            &ToolRegistry::with_builtin_tools(),
            &text,
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(
        report.final_output.binary.unwrap().bytes,
        [0xfe, 0xff, 0x4e, 0x2d, 0x65, 0x87]
    );
    assert!(
        Pipeline::parse("unicode-inspect | charset-convert input_encoding=previous-binary")
            .unwrap()
            .execute(
                &ToolRegistry::with_builtin_tools(),
                &text,
                &CancellationToken::new()
            )
            .unwrap_err()
            .to_string()
            .contains("previous step")
    );
    assert_eq!(
        run(
            "charset-convert",
            ToolInput::from_text("cafÃ©"),
            &[("mode", "repair")]
        )
        .unwrap()
        .text,
        "café"
    );
    assert!(run(
        "charset-convert",
        ToolInput::from_bytes([0]),
        &[("from", "utf-16be")]
    )
    .is_err());
    assert!(run("charset-convert", text, &[("to", "windows-1252")]).is_err());
}

#[test]
fn binary_ranges_span_chunks_survive_eof_and_limit() {
    use ferkit_core::BinarySource;
    let pair = |left, right| ToolInput::BinaryPair {
        left: BinarySource::Bytes(left),
        right: BinarySource::Bytes(right),
    };
    let result = run(
        "file-compare",
        pair(vec![0, 255, 16], vec![0, 0, 16, 32]),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(result["different_bytes"], 2);
    assert_eq!(result["first_diff"], 1);
    assert_eq!(result["ranges"][1]["end"], 4);
    let mut right = vec![0; 65539];
    right[65535..65537].fill(123);
    right[65538] = 1;
    let result = run(
        "file-compare",
        pair(vec![0; 65539], right),
        &[("max_ranges", "1")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(result["ranges"][0]["end"], 65537);
    assert_eq!(result["truncated"], true);
    assert_eq!(result["different_bytes"], 3);
    assert_eq!(
        run("file-compare", pair(vec![], vec![]), &[])
            .unwrap()
            .structured
            .unwrap()["equal"],
        true
    );
}

#[test]
fn pointer_edits_search_and_tree_rows() {
    let doc = ToolInput::from_text(r#"{"a/b":{"~x":[0,false]}}"#);
    let ptr = "/a~1b/~0x/1";
    assert_eq!(
        run(
            "json-tree",
            doc.clone(),
            &[("action", "get"), ("pointer", ptr)]
        )
        .unwrap()
        .text,
        "false"
    );
    let found = run(
        "json-tree",
        doc.clone(),
        &[("action", "search"), ("query", "false")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(found[0]["pointer"], ptr);
    assert_eq!(found[0]["jsonpath"], r#"$["a/b"]["~x"][1]"#);
    let result = run(
        "json-tree",
        doc.clone(),
        &[
            ("action", "replace"),
            ("pointer", ptr),
            ("value_json", "true"),
        ],
    )
    .unwrap();
    assert_eq!(result.structured.unwrap().pointer(ptr), Some(&json!(true)));
    assert!(run(
        "json-tree",
        doc,
        &[("action", "remove"), ("pointer", "/missing")]
    )
    .is_err());
    let array = json!((0..10000).collect::<Vec<_>>());
    assert_eq!(
        ferkit_core::tools::json_data::json_tree::tree_rows(&array, &CancellationToken::new())
            .unwrap()
            .len(),
        10001
    );
}

#[test]
fn seeded_schema_generation_validates_constraints() {
    let input = ToolInput::from_text(r#"{"type":"integer","minimum":7,"maximum":7}"#);
    assert_eq!(
        run("json-mock", input, &[("count", "3")]).unwrap().text,
        "[7,7,7]"
    );
    let schema = json!({"$defs":{"code":{"type":"string","pattern":"^[A-Z]{2}[0-9]{3}$"}},"type":"object","properties":{"code":{"$ref":"#/$defs/code"},"items":{"type":"array","items":{"type":"integer","multipleOf":2},"minItems":3,"uniqueItems":true}},"required":["code","items"],"additionalProperties":false});
    let input = ToolInput::from_text(schema.to_string());
    let make = || {
        run(
            "json-mock",
            input.clone(),
            &[("count", "5"), ("seed", "123")],
        )
        .unwrap()
        .text
    };
    let a = make();
    assert_eq!(a, make());
    let validator = jsonschema::options().offline().build(&schema).unwrap();
    for record in serde_json::from_str::<Vec<serde_json::Value>>(&a).unwrap() {
        assert!(validator.is_valid(&record));
    }
    assert!(run(
        "json-mock",
        ToolInput::from_text(r#"{"type":"integer","minimum":10,"maximum":1}"#),
        &[]
    )
    .is_err());
}

#[test]
fn semantic_diffs_and_json_rendering() {
    let yaml = run(
        "yaml-diff",
        ToolInput::from_pair("a: &x 1\nb: *x\n---\na: 1", "{b: 1, a: 1}\n---\na: '1'"),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(yaml["type_changes"], json!(["/1/a"]));
    assert_eq!(yaml["total_changes"], 1);
    let mut old = json!({"stamp":1,"users":[{"id":2,"n":"b"},{"id":1}]});
    let new = json!({"stamp":2,"users":[{"id":1},{"id":2,"n":"c"}]});
    let opts = [
        ("ignore_paths", r#"["/stamp"]"#),
        ("array_keys", r#"{"/users":"id"}"#),
    ];
    let compare = |a: &serde_json::Value| {
        run(
            "json-diff",
            ToolInput::from_pair(a.to_string(), new.to_string()),
            &opts,
        )
        .unwrap()
        .structured
        .unwrap()
    };
    let patch = compare(&old)["patch"].clone();
    assert_eq!(patch[0]["path"], "/users/0/n");
    let patch: json_patch::Patch = serde_json::from_value(patch).unwrap();
    json_patch::patch(&mut old, &patch).unwrap();
    assert_eq!(compare(&old)["equal"], true);
    let formatted = run(
        "json-format",
        ToolInput::from_text(r#"{"item10":1,"item2":[1,2]}"#),
        &[
            ("key_order", "natural"),
            ("output_format", "json5"),
            ("collapse_depth", "1"),
        ],
    )
    .unwrap();
    assert_eq!(formatted.text, "{\n  item2: [1,2],\n  item10: 1\n}");
}

#[test]
fn xpath_namespaces_sequences_and_offline_boundaries() {
    let xml = ToolInput::from_text(r#"<r xmlns="urn:x"><a id="a">7</a><a id="b">9</a></r>"#);
    let query = |expr: &str| {
        run(
            "xml-query",
            xml.clone(),
            &[("xpath", expr), ("namespaces", r#"{"p":"urn:x"}"#)],
        )
    };
    assert_eq!(query("string(/p:r/p:a[1])").unwrap().text, "7");
    assert_eq!(query("/p:r/p:a/@id").unwrap().text, "a\nb");
    assert_eq!(query("count(//p:a)").unwrap().text, "2");
    assert_eq!(
        query("(//p:a[2], //p:a[1], true())").unwrap().text,
        "9\n7\ntrue"
    );
    assert!(query("collection('file:///')").is_err());
    assert!(query("unparsed-text('file:///example.txt')").is_err());
    let fragment = run(
        "xml-query",
        xml.clone(),
        &[("xpath", "/*/*[1]"), ("output", "xml")],
    )
    .unwrap();
    assert!(fragment.text.contains("urn:x") && fragment.text.contains(">7</a>"));
    assert!(query("doc('https://example.org/')").is_err());
    assert!(run("xml-query", ToolInput::from_text("<!DOCTYPE r><r/>"), &[]).is_err());
}
#[test]
fn templates_are_strict_bounded_and_escape_html() {
    let input = ToolInput::from_pair(
        "Hello {{ name | upper }}",
        r#"[{"name":"a"},{"name":"<b>"}]"#,
    );
    assert_eq!(
        run(
            "text-template",
            input.clone(),
            &[("batch", "true"), ("html_escape", "true")]
        )
        .unwrap()
        .text,
        "Hello A\nHello &lt;B&gt;"
    );
    assert!(run(
        "text-template",
        input,
        &[("batch", "true"), ("max_bytes", "3")]
    )
    .is_err());
    assert!(run(
        "text-template",
        ToolInput::from_pair("{{ missing }}", "{}"),
        &[]
    )
    .is_err());
    assert!(run(
        "text-template",
        ToolInput::from_pair("{% for n in range(5000) %}{{n}}{% endfor %}", "{}"),
        &[("fuel", "20")]
    )
    .is_err());
}

#[test]
fn sql_transpile_all_directions_preserve_literals_and_statement_boundaries() {
    for from in ["mysql", "sqlite", "postgres"] {
        for to in ["mysql", "sqlite", "postgres"] {
            if from == to {
                continue;
            }
            let out = run(
                "sql-transpile",
                ToolInput::from_text("SELECT 'a;b' AS s; /* ; */ SELECT 1 LIMIT 10 OFFSET 5;"),
                &[("from", from), ("to", to)],
            )
            .unwrap();
            assert_eq!(out.structured.unwrap()["count"], 2);
            assert!(out.text.contains("'a;b'"));
            assert!(out.text.ends_with(';'));
        }
    }
    let out = run(
        "sql-transpile",
        ToolInput::from_text("SELECT IFNULL(a, 0) FROM t LIMIT 5, 10"),
        &[],
    )
    .unwrap();
    assert_eq!(out.text, "SELECT COALESCE(a, 0) FROM t LIMIT 10 OFFSET 5");
    assert!(run("sql-transpile", ToolInput::from_text("SELECT ("), &[]).is_err());
}

#[test]
fn code_diff_locates_literals_and_ignores_only_trivia() {
    for (language, before, after) in [
        ("rust", "fn f(){g(1);}", "fn f() { g(2); }"),
        ("typescript", "let n: number=1;", "let n: number = 2;"),
        ("javascript", "const 名=1; // abc", "const 名 = 2;"),
        ("tsx", "const x=<A n={1}/>;", "const x = <A n={2} />;"),
        ("json", r#"{"汉":1}"#, r#"{ "汉": 2 }"#),
    ] {
        let compare = |b: &str| {
            run(
                "code-diff",
                ToolInput::from_pair(before, b),
                &[("language", language)],
            )
            .unwrap()
            .structured
            .unwrap()
        };
        let result = compare(after);
        assert_eq!(result["total_changes"], 1, "{language}: {result}");
        for (side, source, expected) in [("left", before, "1"), ("right", after, "2")] {
            let range = &result["changes"][0][side];
            assert_eq!(
                &source[range["start"].as_u64().unwrap() as usize
                    ..range["end"].as_u64().unwrap() as usize],
                expected,
                "{result}"
            );
        }
        assert_eq!(compare(&after.replace('2', "1"))["equal"], true);
    }
    let input = ToolInput::from_pair(r#"fn f(){g("a b");}"#, r#"fn f(){g("ab");}"#);
    assert_eq!(
        run("code-diff", input.clone(), &[])
            .unwrap()
            .structured
            .unwrap()["equal"],
        false
    );
    assert!(run(
        "code-diff",
        input,
        &[("max_nodes", "2"), ("fallback", "text")]
    )
    .is_err());
    let invalid = ToolInput::from_pair("fn (", "fn a(){}");
    assert!(run("code-diff", invalid.clone(), &[]).is_err());
    assert!(run("code-diff", invalid, &[("fallback", "text")])
        .unwrap()
        .text
        .starts_with("Text fallback"));
}

#[test]
fn openapi_diff_resolves_refs_and_checks_request_and_response_directions() {
    let old = json!({"openapi":"3.0.3","paths":{"/a~b":{"post":{
        "requestBody":{"content":{"application/json":{"schema":{"$ref":"#/components/schemas/P"}}}},
        "responses":{"200":{"content":{"application/json":{"schema":{"type":"array","items":{"type":"integer"}}}}}}
    }}},"components":{"schemas":{"P":{"type":"object","properties":{
        "name":{"type":"string","enum":["a","b"],"nullable":true},"next":{"$ref":"#/components/schemas/P"}
    }}}}});
    let compare = |a: &serde_json::Value, b: &serde_json::Value| {
        run(
            "openapi-diff",
            ToolInput::from_pair(a.to_string(), serde_yaml_ng::to_string(b).unwrap()),
            &[("output", "json")],
        )
        .map(|o| o.structured.unwrap())
    };
    assert_eq!(compare(&old, &old).unwrap()["total_changes"], 0);
    let mut new = old.clone();
    new["openapi"] = json!("3.1.0");
    new["components"]["schemas"]["P"]["required"] = json!(["name"]);
    new["components"]["schemas"]["P"]["properties"]["name"] = json!({"type":"string","enum":["a"]});
    let op = &mut new["paths"]["/a~b"]["post"];
    op["parameters"] = json!([{"name":"page","in":"query"}]);
    op["responses"]["200"]["content"]["application/json"]["schema"]["items"]["type"] =
        json!("string");
    let result = compare(&old, &new).unwrap();
    assert_eq!(result["breaking_count"], 4, "{result}");
    assert_eq!(result["total_changes"], 5);
    assert!(result["changes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["pointer"]
            .as_str()
            .unwrap()
            .starts_with("/paths/~1a~0b/post/")));
    let empty = json!({"openapi":"3.1.0","paths":{}});
    assert_eq!(
        compare(&old, &empty).unwrap()["changes"][0]["rule_id"],
        "operation-removed"
    );
    assert_eq!(compare(&empty, &old).unwrap()["breaking_count"], 0);
    new["components"]["schemas"]["P"] = json!({"$ref":"https://example.org/external"});
    assert!(compare(&old, &new).is_err());
}

#[test]
fn csv_query_preserves_quoted_fields_leading_zero_and_multiline_values() {
    let input = ToolInput::from_text(
        "\u{feff}id;amount;tag\r\n001;10;\"a;b\"\r\n002;2;\"x\ny\"\r\n003;1; \r\n004;2;z",
    );
    let out = run(
        "csv-query",
        input,
        &[
            ("select", r#"["tag","id"]"#),
            ("sort", "amount,-id"),
            (
                "filter",
                r#"{"all":[["amount",">=",2],{"any":[["id","!=","004"],["tag","=","z"]]}]}"#,
            ),
        ],
    )
    .unwrap();
    assert_eq!(out.text, "tag,id\nz,004\n\"x\ny\",002\na;b,001");
    let out = run(
        "csv-query",
        ToolInput::from_text("a,b\nx, \ny,3"),
        &[("header", "false"), ("offset", "1"), ("limit", "1")],
    )
    .unwrap();
    assert_eq!(out.text, "column1,column2\nx, ");
    assert!(run("csv-query", ToolInput::from_text("a,b\n1"), &[]).is_err());
}
#[test]
fn table_keys_join_diff_pivot_and_stable_dedup() {
    let pair = ToolInput::from_pair("id,name\n1,A\n2,B", "id,name\n2,C\n2,D\n3,E");
    for (mode, n) in [("inner", 2), ("left", 3), ("full", 4)] {
        let result = run("csv-join", pair.clone(), &[("join", mode)]).unwrap();
        assert_eq!(result.structured.unwrap()["rows"], n);
        if mode == "full" {
            assert_eq!(result.text, "id,name,name_right\n1,A,\n2,B,C\n2,B,D\n3,,E");
        }
    }
    assert!(run("csv-diff", pair, &[]).is_err());
    let pair = ToolInput::from_pair("id,name\n1,A\n2,B", "name,id\nB,2\nX,1");
    let change = run("csv-diff", pair.clone(), &[])
        .unwrap()
        .structured
        .unwrap();
    assert_eq!(change["total_changes"], 1);
    assert_eq!(change["changes"][0]["right_row"], 2);
    assert_eq!(
        run("csv-diff", pair, &[("ignore_columns", "name")])
            .unwrap()
            .structured
            .unwrap()["total_changes"],
        0
    );
    let data = ToolInput::from_text("id,month,n\n1,a,2\n2,b,1\n1,a,3");
    assert_eq!(
        run("csv-pivot", data.clone(), &[]).unwrap().text,
        "id,a,b\n1,5,\n2,,1"
    );
    assert_eq!(
        run(
            "data-dedup",
            data,
            &[("keys", "id,month"), ("keep", "last")]
        )
        .unwrap()
        .text,
        "id,month,n\n2,b,1\n1,a,3"
    );
}
#[test]
fn csv_statistics_and_profile_preserve_missing_and_find_outliers() {
    let result = run("csv-stats", ToolInput::from_text("v\n1\n2\n3\n\"\""), &[])
        .unwrap()
        .structured
        .unwrap();
    let x = &result["columns"][0];
    assert_eq!(x["null_rate"], 0.25);
    assert_eq!(x["mean"], 2.0);
    assert_eq!(x["sample_variance"], 1.0);
    let result = run(
        "data-profile",
        ToolInput::from_text("v\n1\n2\n2\n3\n100"),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(result["columns"][0]["outliers"][0]["row"], 5);
    assert_eq!(result["duplicate_count"], 1);
}

#[test]
fn fixed_width_rejects_partial_characters_and_roundtrips_cjk() {
    for (unit, widths) in [("bytes", "3,3"), ("display", "2,2"), ("chars", "1,1")] {
        let encoded = run(
            "fixed-width",
            ToolInput::from_text("甲,乙"),
            &[("widths", widths), ("unit", unit), ("direction", "encode")],
        )
        .unwrap();
        assert_eq!(encoded.text, "甲乙");
        let decoded = run(
            "fixed-width",
            ToolInput::from_text(encoded.text),
            &[("widths", widths), ("unit", unit)],
        )
        .unwrap();
        assert_eq!(decoded.text, "甲,乙");
    }
    assert!(run(
        "fixed-width",
        ToolInput::from_text("甲乙"),
        &[("unit", "bytes"), ("widths", "2,4")]
    )
    .is_err());
}
#[test]
fn workbook_roundtrip_preserves_text_and_reads_selected_sheet_range() {
    let csv = "phone,name\n001,A&B\n002,张三\n001,Alice";
    for to in ["xlsx", "ods"] {
        let out = run(
            "excel-convert",
            ToolInput::from_text(csv),
            &[("sheet", "Contacts"), ("to", to)],
        )
        .unwrap();
        let input = ToolInput::Bytes(out.binary.unwrap().bytes);
        assert_eq!(run("excel-convert", input.clone(), &[]).unwrap().text, csv);
        let pipe=Pipeline::parse(r#"excel-convert sheet=Contacts to=csv | data-dedup keys='["phone"]' keep=first | csv-query select='["phone","name"]' | table-convert from=csv to=json | json-schema-gen target=typescript"#).unwrap();
        let result = pipe
            .execute(
                &ToolRegistry::with_builtin_tools(),
                &input,
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(
            result.final_output.text.contains("phone: string"),
            "{}",
            result.final_output.text
        );
    }
    let mut book = rust_xlsxwriter::Workbook::new();
    book.add_worksheet().write_string(0, 0, "ignore").unwrap();
    let sheet = book.add_worksheet();
    sheet
        .write_string(1, 1, "name")
        .unwrap()
        .write_string(1, 2, "value")
        .unwrap();
    sheet
        .merge_range(2, 1, 3, 1, "豆", &rust_xlsxwriter::Format::new())
        .unwrap();
    sheet.write_formula(2, 2, "=1+1").unwrap();
    sheet
        .write_number_with_format(
            3,
            2,
            45292.0,
            &rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd"),
        )
        .unwrap();
    let input = ToolInput::Bytes(book.save_to_buffer().unwrap());
    let out = run(
        "excel-convert",
        input,
        &[("sheet", "2"), ("range", "B2:C4"), ("formulas", "true")],
    )
    .unwrap();
    assert_eq!(out.text, "name,value\n豆,=1+1\n豆,2024-01-01 00:00:00");
}
#[test]
fn parquet_projects_selected_row_groups_and_keeps_decimal_and_timestamp_precision() {
    use parquet::basic::{LogicalType, Repetition, TimeUnit, Type as PhysicalType};
    use parquet::data_type::{FixedLenByteArray, FixedLenByteArrayType, Int32Type, Int64Type};
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::types::Type;
    use std::sync::Arc;

    let skip_col = Type::primitive_type_builder("skip", PhysicalType::INT32)
        .with_repetition(Repetition::REQUIRED)
        .build()
        .unwrap();
    let amount_col = Type::primitive_type_builder("amount", PhysicalType::FIXED_LEN_BYTE_ARRAY)
        .with_repetition(Repetition::REQUIRED)
        .with_length(16)
        .with_precision(22)
        .with_scale(2)
        .with_logical_type(Some(LogicalType::decimal(2, 22)))
        .build()
        .unwrap();
    let at_col = Type::primitive_type_builder("at", PhysicalType::INT64)
        .with_repetition(Repetition::REQUIRED)
        .with_logical_type(Some(LogicalType::timestamp(false, TimeUnit::NANOS)))
        .build()
        .unwrap();
    let schema = Arc::new(
        Type::group_type_builder("schema")
            .with_fields(vec![
                Arc::new(skip_col),
                Arc::new(amount_col),
                Arc::new(at_col),
            ])
            .build()
            .unwrap(),
    );
    let props = Arc::new(WriterProperties::builder().build());
    let mut writer = SerializedFileWriter::new(Vec::new(), schema, props).unwrap();

    for (skip_val, amount_val, at_val) in [
        (0i32, 1i128, 0i64),
        (1i32, 12345678901234567890i128, 123456789i64),
    ] {
        let mut rg = writer.next_row_group().unwrap();
        let mut col0 = rg.next_column().unwrap().unwrap();
        col0.typed::<Int32Type>()
            .write_batch(&[skip_val], None, None)
            .unwrap();
        col0.close().unwrap();

        let mut col1 = rg.next_column().unwrap().unwrap();
        let dec = FixedLenByteArray::from(amount_val.to_be_bytes().to_vec());
        col1.typed::<FixedLenByteArrayType>()
            .write_batch(&[dec], None, None)
            .unwrap();
        col1.close().unwrap();

        let mut col2 = rg.next_column().unwrap().unwrap();
        col2.typed::<Int64Type>()
            .write_batch(&[at_val], None, None)
            .unwrap();
        col2.close().unwrap();

        rg.close().unwrap();
    }

    let input = ToolInput::Bytes(writer.into_inner().unwrap());
    let out = run(
        "parquet-viewer",
        input,
        &[("select", "at,amount"), ("row_groups", "2")],
    )
    .unwrap();
    assert_eq!(out.structured.unwrap()["rows"], 1);
    let row: serde_json::Value = serde_json::from_str(&out.text).unwrap();
    assert_eq!(row["amount"], "123456789012345678.90");
    assert_eq!(row["at"], "1970-01-01T00:00:00.123456789");
    assert!(row.get("skip").is_none());
}
