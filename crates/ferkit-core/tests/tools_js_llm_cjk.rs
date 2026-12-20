//! Regression tests for P2-2 text/dev hardening:
//! - `code-format`: JS lexer/pretty/minify (ASI, regex literals, nested templates, comments)
//! - `llm-token`: exact tiktoken BPE counting (feature `tiktoken`) + configurable pricing
//! - `cjk-text`: phrase-level SC <-> TC conversion with maximum forward matching

use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use serde_json::Value;

fn registry() -> &'static ToolRegistry {
    static REG: std::sync::OnceLock<ToolRegistry> = std::sync::OnceLock::new();
    REG.get_or_init(ToolRegistry::with_builtin_tools)
}

fn run_text(id: &str, input: &str, opts: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let reg = registry();
    let tool = reg.get(id).unwrap_or_else(|| panic!("tool `{id}` missing"));
    let parsed = ToolOptions::from_pairs(&tool.options_schema(), opts.iter().copied())?;
    tool.execute(
        &ToolInput::from_text(input),
        &parsed,
        &CancellationToken::new(),
    )
}

fn run_ok(id: &str, input: &str, opts: &[(&str, &str)]) -> ToolOutput {
    run_text(id, input, opts).unwrap_or_else(|e| panic!("`{id}` failed: {e}"))
}

// ---------------------------------------------------------------------------
// code-format (JS)
// ---------------------------------------------------------------------------

#[test]
fn js_pretty_formats_basic_function() {
    let out = run_ok(
        "code-format",
        "function f(a, b) { return a + b; }",
        &[("language", "js"), ("mode", "pretty")],
    );
    assert_eq!(out.text, "function f(a, b) {\n  return a + b;\n}");
}

#[test]
fn js_lexer_handles_regex_literals_and_division() {
    let src = "const re = /[\"'`{}//]+/g;\nconst url = /https?:\\/\\/[^\\s]+/;\nconst ratio = total / count / 2;\nconst opt = obj?.a ?? /x\\/y/.test(s);";
    let min = run_ok(
        "code-format",
        src,
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(
        min.text.contains("/[\"'`{}//]+/g"),
        "regex literal with quotes/slashes was mangled: {}",
        min.text
    );
    assert!(
        min.text.contains("/https?:\\/\\/[^\\s]+/"),
        "escaped-slash regex was mangled: {}",
        min.text
    );
    assert!(
        min.text.contains("total/count/2"),
        "division chain should minify without extra spaces: {}",
        min.text
    );
    assert!(
        min.text.contains("/x\\/y/.test(s)"),
        "regex literal after `??` should stay intact: {}",
        min.text
    );

    let pretty = run_ok(
        "code-format",
        src,
        &[("language", "js"), ("mode", "pretty")],
    );
    assert!(pretty.text.contains("/[\"'`{}//]+/g"));
    assert!(pretty.text.contains("total / count / 2"));
    assert!(pretty.text.contains("obj?.a ?? /x\\/y/.test(s)"));
    // Braces and semicolons inside regex character classes must not affect structure.
    assert!(
        pretty.text.lines().count() >= 4,
        "pretty output unexpectedly collapsed:\n{}",
        pretty.text
    );
}

#[test]
fn js_lexer_handles_nested_template_literals() {
    let src = "const msg = `outer ${ `inner ${fn({ a: 1, b: [2, 3] })} tail` } end`;\nconst x = 1;";
    for mode in ["pretty", "minify"] {
        let out = run_ok("code-format", src, &[("language", "js"), ("mode", mode)]);
        assert!(
            out.text
                .contains("`outer ${ `inner ${fn({ a: 1, b: [2, 3] })} tail` } end`"),
            "nested template literal was corrupted in {mode} mode:\n{}",
            out.text
        );
        assert!(
            out.text.contains("const x")
                || out.text.contains("const x=1")
                || out.text.contains("const x = 1"),
            "code after template literal went missing in {mode} mode:\n{}",
            out.text
        );
    }

    // Template with escaped backtick and `${` literal text.
    let escaped = "const t = `escaped \\` backtick and \\${not_expr} ok`;\nconst y = 2;";
    let min = run_ok(
        "code-format",
        escaped,
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(
        min.text
            .contains("`escaped \\` backtick and \\${not_expr} ok`"),
        "escaped template sequence was corrupted:\n{}",
        min.text
    );
    assert!(min.text.contains("const y=2") || min.text.contains("const y = 2"));
}

#[test]
fn js_minifier_preserves_asi_line_breaks() {
    let src = "let a = 1\nlet b = 2\na = b\n(1 + 2)\nfunction f() {\n  return\n  x\n}\nconst y = a\n++b\n";
    let min = run_ok(
        "code-format",
        src,
        &[("language", "js"), ("mode", "minify")],
    );
    let text = min.text.as_str();
    assert!(
        text.contains("let a=1\nlet b=2"),
        "newline between two statements must be preserved:\n{text}"
    );
    assert!(
        text.contains("a=b(1+2)") || text.contains("a = b(1 + 2)"),
        "continuation `(` may join the previous expression:\n{text}"
    );
    assert!(
        text.contains("return\nx"),
        "ASI after `return` must be preserved:\n{text}"
    );
    assert!(
        text.contains("a\n++b"),
        "newline before prefix `++` must be preserved:\n{text}"
    );

    // A multi-line block comment counts as a line terminator for ASI.
    let commented = "function g() {\n  return /*\n*/ value\n}\n";
    let min2 = run_ok(
        "code-format",
        commented,
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(
        min2.text.contains("return\nvalue"),
        "multi-line block comment must keep ASI newline:\n{}",
        min2.text
    );
}

#[test]
fn js_formatter_ignores_structure_inside_comments_and_hashbang() {
    let src = "#!/usr/bin/env node\n// { not a brace ; nor a semicolon\nconst re = /[\"'`{}//]+/g; // trailing }\n/* block { comment ; */\nfunction f(a, b) {\n  return a + b;\n}\n";
    let min = run_ok(
        "code-format",
        src,
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(min.text.starts_with("#!/usr/bin/env node\n"));
    assert!(min.text.contains("/[\"'`{}//]+/g"));
    assert!(min.text.contains("function f(a,b){return a+b;}"));
    assert!(
        !min.text.contains("not a brace"),
        "line comments should be stripped:\n{}",
        min.text
    );
    assert!(
        !min.text.contains("block { comment"),
        "block comments should be stripped:\n{}",
        min.text
    );

    let pretty = run_ok(
        "code-format",
        src,
        &[("language", "js"), ("mode", "pretty")],
    );
    assert!(pretty.text.starts_with("#!/usr/bin/env node\n"));
    assert!(pretty.text.contains("// { not a brace ; nor a semicolon"));
    assert!(pretty.text.contains("/* block { comment ; */"));
    assert!(pretty.text.contains("  return a + b;"));
    assert!(
        pretty.text.ends_with('}'),
        "unexpected trailing content:\n{}",
        pretty.text
    );
}

#[test]
fn js_formatter_and_minifier_never_panic_on_malformed_input() {
    let samples = [
        "",
        "   ",
        "`unterminated template ${",
        "`${`${",
        "const s = 'unterminated",
        "const r = /unterminated",
        "/* unterminated block comment",
        "const a = b /",
        "a ? .5 : 1",
        "x = obj?.5:1",
        "\\u{1F600} = 1",
        "const 你好 = `世界`;",
        "}{)(][;",
        "0x1F + 1_000n + .5e-3",
    ];
    for sample in samples {
        for mode in ["pretty", "minify"] {
            let out = run_text("code-format", sample, &[("language", "js"), ("mode", mode)]);
            assert!(
                out.is_ok(),
                "code-format panicked/errored on {sample:?} ({mode})"
            );
        }
    }
    // Ternary followed by `.5` must not be treated as optional chaining.
    let ternary = run_ok(
        "code-format",
        "const x = a ? .5 : 1;",
        &[("language", "js"), ("mode", "minify")],
    );
    assert_eq!(ternary.text, "const x=a? .5:1;");
    assert!(
        !ternary.text.contains("a?."),
        "ternary `? .5` must not become optional chaining: {}",
        ternary.text
    );
}

// ---------------------------------------------------------------------------
// llm-token
// ---------------------------------------------------------------------------

#[test]
fn llm_token_reports_tokenizer_and_exact_counts() {
    let out = run_ok("llm-token", "hello world", &[("mode", "estimate")]);
    let v = out.structured.as_ref().expect("structured output");
    assert!(out.text.contains("Estimated Tokens"));
    if cfg!(feature = "tiktoken") {
        assert_eq!(v["tokenizer"], "o200k_base");
        assert_eq!(v["exact"], Value::Bool(true));
        // `hello` and ` world` are single tokens in o200k_base.
        assert_eq!(v["estimated_tokens"], Value::from(2));
    } else {
        assert_eq!(v["tokenizer"], "heuristic");
        assert_eq!(v["exact"], Value::Bool(false));
    }
    assert!(v["heuristic_tokens"].as_u64().is_some_and(|n| n >= 1));
    assert!(v["models"].as_array().is_some_and(|m| m.len() == 5));

    let heuristic = run_ok(
        "llm-token",
        "hello world",
        &[("mode", "estimate"), ("tokenizer", "heuristic")],
    );
    let hv = heuristic.structured.as_ref().expect("structured output");
    assert_eq!(hv["tokenizer"], "heuristic");
    assert_eq!(hv["exact"], Value::Bool(false));
    assert_eq!(hv["estimated_tokens"], hv["heuristic_tokens"]);
    assert!(heuristic.text.contains("BPE heuristic"));
}

#[cfg(feature = "tiktoken")]
#[test]
fn llm_token_exact_bpe_tokenizers_agree_on_known_text() {
    let o200k = run_ok(
        "llm-token",
        "hello world",
        &[("mode", "estimate"), ("tokenizer", "o200k_base")],
    );
    let cl100k = run_ok(
        "llm-token",
        "hello world",
        &[("mode", "estimate"), ("tokenizer", "cl100k_base")],
    );
    let ov = o200k.structured.as_ref().expect("structured");
    let cv = cl100k.structured.as_ref().expect("structured");
    assert_eq!(ov["tokenizer"], "o200k_base");
    assert_eq!(cv["tokenizer"], "cl100k_base");
    assert_eq!(ov["estimated_tokens"], Value::from(2));
    assert_eq!(cv["estimated_tokens"], Value::from(2));
    assert!(o200k.text.contains("exact o200k_base BPE via tiktoken"));
    assert!(cl100k.text.contains("exact cl100k_base BPE via tiktoken"));
}

#[test]
fn llm_token_custom_pricing_options() {
    let out = run_ok(
        "llm-token",
        "hello world",
        &[
            ("mode", "estimate"),
            ("tokenizer", "heuristic"),
            ("custom_price_per_m", "1.5"),
            ("custom_context_window", "1024"),
        ],
    );
    let v = out.structured.as_ref().expect("structured");
    let models = v["models"].as_array().expect("models array");
    assert_eq!(models.len(), 6, "custom row should be appended");
    let custom = models
        .iter()
        .find(|m| m["context_window"] == 1024)
        .expect("custom model row");
    let tokens = v["estimated_tokens"].as_u64().expect("token count") as f64;
    let expected_cost = ((tokens / 1_000_000.0) * 1.5 * 1_000_000.0).round() / 1_000_000.0;
    let actual_cost = custom["estimated_input_usd"].as_f64().expect("cost");
    assert!(
        (actual_cost - expected_cost).abs() < 1e-9,
        "custom cost mismatch: {actual_cost} vs {expected_cost}"
    );
    assert!(out.text.contains("Custom (1K)"));

    // Invalid prices are rejected cleanly.
    for bad in ["not-a-number", "-1", "inf", "NaN"] {
        let err = run_text(
            "llm-token",
            "hello world",
            &[("mode", "estimate"), ("custom_price_per_m", bad)],
        )
        .expect_err("invalid price should be rejected");
        assert!(
            format!("{err}").contains("custom_price_per_m"),
            "unexpected error for {bad:?}: {err}"
        );
    }
}

#[test]
fn llm_token_chunk_mode_reports_tokenizer_and_splits() {
    let text = "FerKit offline developer tool paragraph. ".repeat(30);
    for tokenizer in ["auto", "heuristic"] {
        let out = run_ok(
            "llm-token",
            &text,
            &[
                ("mode", "chunk"),
                ("max_tokens", "40"),
                ("overlap", "5"),
                ("tokenizer", tokenizer),
            ],
        );
        let v = out.structured.as_ref().expect("structured");
        assert!(out.text.contains("Chunk 1"));
        assert!(out.text.contains("Chunk 2"));
        assert!(v["chunk_count"].as_u64().is_some_and(|n| n >= 2));
        let label = v["tokenizer"].as_str().expect("tokenizer label");
        if tokenizer == "heuristic" || !cfg!(feature = "tiktoken") {
            assert_eq!(label, "heuristic");
        } else {
            assert_eq!(label, "o200k_base");
        }
        // Concatenated chunks (trimmed) must preserve all source words.
        let chunks = v["chunks"].as_array().expect("chunks");
        let joined: String = chunks
            .iter()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("FerKit"));
        assert!(joined.contains("paragraph."));
    }
}

// ---------------------------------------------------------------------------
// cjk-text phrase-level conversion
// ---------------------------------------------------------------------------

#[test]
fn cjk_text_sc_to_tc_resolves_one_to_many_ambiguities() {
    let cases = [
        ("头发", "頭髮"),
        ("理发店", "理髮店"),
        ("干净", "乾淨"),
        ("干部", "幹部"),
        ("干涉", "干涉"),
        ("恢复", "恢復"),
        ("复杂", "複雜"),
        ("系统", "系統"),
        ("联系", "聯繫"),
        ("关系", "關係"),
        ("手表", "手錶"),
        ("日历", "日曆"),
        ("台风", "颱風"),
        ("平台", "平臺"),
        ("一只", "一隻"),
        ("采用", "採用"),
        ("采访", "採訪"),
        ("斗争", "鬥爭"),
        ("尽量", "儘量"),
        ("尽管", "儘管"),
        ("批准", "批准"),
        ("不准", "不准"),
        ("制度", "制度"),
        ("制造", "製造"),
        ("合并", "合併"),
        ("并且", "並且"),
        ("长征", "長征"),
        ("象征", "象徵"),
        ("了解", "了解"),
        ("后来", "後來"),
        ("皇后", "皇后"),
        ("公里", "公里"),
        ("里面", "裡面"),
        ("面包", "麵包"),
        ("见面", "見面"),
        ("时钟", "時鐘"),
        ("钟情", "鍾情"),
        ("轻松", "輕鬆"),
        ("松树", "松樹"),
        ("卷发", "捲髮"),
        ("宿舍", "宿舍"),
        ("取舍", "取捨"),
        ("谷物", "穀物"),
        ("山谷", "山谷"),
        ("细致", "細緻"),
        ("导致", "導致"),
        ("丑陋", "醜陋"),
        ("呼吁", "呼籲"),
    ];
    for (sc, tc) in cases {
        let out = run_ok("cjk-text", sc, &[("mode", "sc-to-tc")]);
        assert_eq!(out.text, tc, "sc-to-tc mismatch for {sc:?}");
    }

    // Existing multi-word expectation remains intact.
    let dev = run_ok("cjk-text", "软件开发与网络数据", &[("mode", "sc-to-tc")]);
    assert!(dev.text.contains("軟件開發"), "got {}", dev.text);
}

#[test]
fn cjk_text_tc_to_sc_reverses_phrases_and_inline_text() {
    let cases = [
        ("頭髮", "头发"),
        ("頭髮絲", "头发丝"),
        ("乾淨利落", "干净利落"),
        ("幹部", "干部"),
        ("恢復", "恢复"),
        ("複雜", "复杂"),
        ("系統", "系统"),
        ("聯繫", "联系"),
        ("關係", "关系"),
        ("手錶", "手表"),
        ("日曆", "日历"),
        ("颱風", "台风"),
        ("平臺", "平台"),
        ("一隻", "一只"),
        ("採用", "采用"),
        ("鬥爭", "斗争"),
        ("儘量", "尽量"),
        ("批准", "批准"),
        ("制度", "制度"),
        ("製造", "制造"),
        ("合併", "合并"),
        ("長征", "长征"),
        ("象徵", "象征"),
        ("後來", "后来"),
        ("皇后", "皇后"),
        ("公里", "公里"),
        ("裡面", "里面"),
        ("麵包", "面包"),
        ("見面", "见面"),
        ("時鐘", "时钟"),
        ("鍾情", "钟情"),
        ("輕鬆", "轻松"),
        ("捲髮", "卷发"),
        ("取捨", "取舍"),
        ("穀物", "谷物"),
        ("細緻", "细致"),
        ("導致", "导致"),
        ("醜陋", "丑陋"),
        ("呼籲", "呼吁"),
        ("軟件開發", "软件开发"),
    ];
    for (tc, sc) in cases {
        let out = run_ok("cjk-text", tc, &[("mode", "tc-to-sc")]);
        assert_eq!(out.text, sc, "tc-to-sc mismatch for {tc:?}");
    }

    // Phrases embedded in a larger sentence are still matched (longest forward match).
    let sentence = run_ok(
        "cjk-text",
        "我们要尽快恢复系统并合并头发相关的代码",
        &[("mode", "sc-to-tc")],
    );
    assert!(sentence.text.contains("儘快"), "got {}", sentence.text);
    assert!(sentence.text.contains("恢復"), "got {}", sentence.text);
    assert!(sentence.text.contains("系統"), "got {}", sentence.text);
    assert!(sentence.text.contains("合併"), "got {}", sentence.text);
    assert!(sentence.text.contains("頭髮"), "got {}", sentence.text);
    assert!(sentence.text.contains("代碼"), "got {}", sentence.text);
}
