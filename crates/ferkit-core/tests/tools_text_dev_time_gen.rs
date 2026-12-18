//! Comprehensive integration & regression tests for all 17 Text, DevUtils, Time & Generator tools:
//! - Text, Regex & Diff (6): `text-diff`, `regex-test`, `case-convert`, `slugify`, `line-tools`, `text-stats`
//! - SQL, XML, Markdown, Color, Base & Chmod (6): `sql-format`, `xml-format`, `markdown-html`,
//!   `color-convert`, `number-base`, `chmod-calc`
//! - Time & Cron (2): `timestamp`, `cron-explain`
//! - IDs, QR & Generators (3): `id-gen`, `qr-generate`, `lorem-gen`

use chrono::{DateTime, Datelike, Weekday};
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
fn text_diff_and_regex_test_cover_pair_input_and_empty_string_replacement() {
    let reg = ToolRegistry::with_builtin_tools();

    let diff_tool = reg.get("text-diff").unwrap();
    let opts = ToolOptions::from_defaults(&diff_tool.options_schema());
    let diff = diff_tool
        .execute(
            &ToolInput::from_pair("a\nb\nc\n", "a\nB\nc\nd\n"),
            &opts,
            &CancellationToken::new(),
        )
        .unwrap();
    let stats = diff.structured.unwrap();
    assert_eq!(stats["additions"], 2);
    assert_eq!(stats["removals"], 1);

    // Regression: regex-test replace_mode=true with empty replace_with="" must delete matches!
    let stripped = run(
        &reg,
        "regex-test",
        "foo123bar456baz",
        &[
            ("pattern", r"\d+"),
            ("replace_mode", "true"),
            ("replace_with", ""),
        ],
    )
    .unwrap();
    assert_eq!(stripped.text, "foobarbaz");

    let matches = run(&reg, "regex-test", "a1 b2 c3", &[("pattern", r"\w\d")]).unwrap();
    let mv: serde_json::Value = serde_json::from_str(&matches.text).unwrap();
    assert_eq!(mv["match_count"], 3);
    assert_eq!(mv["truncated"], false);
}

#[test]
fn case_convert_slugify_line_tools_and_text_stats() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: HTTP2Server digit-to-upper boundary & SCREAMING_SNAKE_CASE
    let snake = run(&reg, "case-convert", "HTTP2Server", &[("to", "snake_case")]).unwrap();
    assert_eq!(snake.text, "http2_server");
    let screaming = run(
        &reg,
        "case-convert",
        "ferKitApp",
        &[("to", "SCREAMING_SNAKE_CASE")],
    )
    .unwrap();
    assert_eq!(screaming.text, "FER_KIT_APP");

    // Slugify
    let slug = run(&reg, "slugify", "Hello, FerKit 2.0! 🚀", &[]).unwrap();
    assert_eq!(slug.text, "hello-ferkit-2-0");

    // Regression: line-tools `reverse=true` actually reverses lines!
    let rev = run(
        &reg,
        "line-tools",
        "first\nsecond\nthird",
        &[("unique", "false"), ("reverse", "true")],
    )
    .unwrap();
    assert_eq!(rev.text, "third\nsecond\nfirst");

    let dedup_sort = run(
        &reg,
        "line-tools",
        "b\na\nb\n\nc",
        &[
            ("sort", "asc"),
            ("unique", "true"),
            ("remove_empty", "true"),
            ("number_lines", "true"),
        ],
    )
    .unwrap();
    assert_eq!(dedup_sort.text, "   1. a\n   2. b\n   3. c");

    // Text stats
    let stats = run(&reg, "text-stats", "hello world\n你好", &[]).unwrap();
    let sv: serde_json::Value = serde_json::from_str(&stats.text).unwrap();
    assert_eq!(sv["lines"], 2);
    assert_eq!(sv["words"], 3);
}

#[test]
fn sql_xml_and_markdown_handle_real_syntax_and_security_guards() {
    let reg = ToolRegistry::with_builtin_tools();

    let sql = run(
        &reg,
        "sql-format",
        "select id,name from users where active=1",
        &[],
    )
    .unwrap();
    assert!(sql.text.contains("SELECT"));
    assert!(sql.text.contains("FROM"));

    // Regression: quick-xml handles `>` inside attribute values, CDATA, comments, and rejects malformed XML!
    let tricky_xml = r#"<?xml version="1.0"?><root expr="a > b"><!-- note --><msg><![CDATA[<raw>]]></msg></root>"#;
    let formatted_xml = run(&reg, "xml-format", tricky_xml, &[("indent", "2")]).unwrap();
    assert!(
        formatted_xml.text.contains("expr=\"a &gt; b\"")
            || formatted_xml.text.contains("expr=\"a > b\"")
    );
    assert!(formatted_xml.text.contains("<![CDATA[<raw>]]>"));
    assert!(run(&reg, "xml-format", "<root><unclosed></root>", &[]).is_err());

    // Regression: GFM tables, ordered lists, HR, strikethrough, balanced URL parens, AND XSS protocol blocking!
    let md = "\
# Title

| Name | Score |
| :--- | ---: |
| FerKit | 100 |

1. First
2. Second

---

~~old~~ _italic_ __bold__ [wiki](https://en.wikipedia.org/wiki/Rust_(programming_language))
[xss1](javascript:alert(1))
[xss2](data:text/html,<script>alert(1)</script>)
[xss3](java&#x09;script:alert(1))";

    let html = run(&reg, "markdown-html", md, &[("mode", "html")]).unwrap();
    assert!(html.text.contains("<table>"));
    assert!(html.text.contains("style=\"text-align:right\""));
    assert!(html.text.contains("<ol>"));
    assert!(html.text.contains("<hr>"));
    assert!(html.text.contains("<del>old</del>"));
    assert!(html.text.contains("<em>italic</em>"));
    assert!(html.text.contains("<strong>bold</strong>"));
    assert!(html.text.contains("Rust_(programming_language)"));
    assert!(!html.text.contains("javascript:"));
    assert!(!html.text.contains("data:text/html"));

    let toc = run(
        &reg,
        "markdown-html",
        "# H1\n## Sub Section",
        &[("mode", "toc")],
    )
    .unwrap();
    assert!(toc.text.contains("- [H1](#h1)"));
    assert!(toc.text.contains("  - [Sub Section](#sub-section)"));
}

#[test]
fn color_number_base_and_chmod_regressions() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: hsla() with % alpha and WCAG contrast
    let hsla = run(&reg, "color-convert", "hsla(217, 91%, 60%, 50%)", &[]).unwrap();
    let cv: serde_json::Value = serde_json::from_str(&hsla.text).unwrap();
    assert!(cv["hex"].as_str().unwrap().starts_with('#'));
    assert!(cv["wcag"]["contrast_vs_white"].as_f64().unwrap() > 1.0);

    // Regression: `0b12` in base 16 must parse as hex 0x0b12 = 2834 (NOT strip `0b`!)
    let hex_0b12 = run(&reg, "number-base", "0b12", &[("from_base", "16")]).unwrap();
    let nv: serde_json::Value = serde_json::from_str(&hex_0b12.text).unwrap();
    assert_eq!(nv["decimal"], "2834");

    // Regression: chmod special bits (setuid 4755, sticky 1777, symbolic drwxrwxrwt)
    let suid = run(&reg, "chmod-calc", "4755", &[]).unwrap();
    let sv: serde_json::Value = serde_json::from_str(&suid.text).unwrap();
    assert_eq!(sv["octal_full"], "4755");
    assert_eq!(sv["symbolic"], "rwsr-xr-x");
    assert_eq!(sv["special"]["setuid"], true);

    let sticky = run(&reg, "chmod-calc", "drwxrwxrwt", &[]).unwrap();
    let stv: serde_json::Value = serde_json::from_str(&sticky.text).unwrap();
    assert_eq!(stv["octal_full"], "1777");
    assert_eq!(stv["special"]["sticky"], true);
}

#[test]
fn timestamp_cron_and_generators_cover_all_options() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: negative Unix epoch & tz_offset_hours/minutes & empty input
    let neg = run(
        &reg,
        "timestamp",
        "-86400",
        &[("tz_offset_hours", "8"), ("tz_offset_minutes", "0")],
    )
    .unwrap();
    let tv: serde_json::Value = serde_json::from_str(&neg.text).unwrap();
    assert_eq!(tv["iso8601_utc"], "1969-12-31T00:00:00+00:00");
    assert!(tv["iso8601_offset"].as_str().unwrap().contains("+08:00"));
    assert!(run(&reg, "timestamp", "", &[]).is_ok());

    // Regression: standard 5-field Unix crontab weekday translation!
    // `0 9 * * 1-5` MUST fire ONLY on Monday–Friday (never Saturday/Sunday).
    let weekdays = run(&reg, "cron-explain", "0 9 * * 1-5", &[("count", "7")]).unwrap();
    let wv: serde_json::Value = serde_json::from_str(&weekdays.text).unwrap();
    for ts in wv["upcoming_utc"].as_array().unwrap() {
        let dt = DateTime::parse_from_rfc3339(ts.as_str().unwrap()).unwrap();
        assert!(
            !matches!(dt.weekday(), Weekday::Sat | Weekday::Sun),
            "1-5 weekday cron must never fire on weekend: {dt}"
        );
    }

    // `0 12 * * 0` (Unix 0 = Sunday) MUST fire ONLY on Sunday!
    let sundays = run(&reg, "cron-explain", "0 12 * * 0", &[("count", "3")]).unwrap();
    let sunv: serde_json::Value = serde_json::from_str(&sundays.text).unwrap();
    for ts in sunv["upcoming_utc"].as_array().unwrap() {
        let dt = DateTime::parse_from_rfc3339(ts.as_str().unwrap()).unwrap();
        assert_eq!(
            dt.weekday(),
            Weekday::Sun,
            "0 cron must fire on Sunday: {dt}"
        );
    }

    // `0 12 * * 5-0` (wrap-around Fri, Sat, Sun) MUST fire only on Fri/Sat/Sun!
    let wrap = run(&reg, "cron-explain", "0 12 * * 5-0", &[("count", "6")]).unwrap();
    let wrapv: serde_json::Value = serde_json::from_str(&wrap.text).unwrap();
    for ts in wrapv["upcoming_utc"].as_array().unwrap() {
        let dt = DateTime::parse_from_rfc3339(ts.as_str().unwrap()).unwrap();
        assert!(
            matches!(dt.weekday(), Weekday::Fri | Weekday::Sat | Weekday::Sun),
            "5-0 cron must fire on Fri/Sat/Sun: {dt}"
        );
    }

    // Generators: id-gen, qr-generate, lorem-gen
    let ids = run(&reg, "id-gen", "", &[("kind", "uuid-v7"), ("count", "3")]).unwrap();
    assert_eq!(ids.text.lines().count(), 3);
    let ulid = run(&reg, "id-gen", "", &[("kind", "ulid"), ("count", "1")]).unwrap();
    assert_eq!(ulid.text.len(), 26);

    let qr_svg = run(
        &reg,
        "qr-generate",
        "https://ferkit.dev",
        &[("render", "svg")],
    )
    .unwrap();
    assert!(qr_svg.text.contains("<svg"));
    let qr_wifi = run(
        &reg,
        "qr-generate",
        "pass1234",
        &[
            ("wifi_ssid", "FerKitNet"),
            ("wifi_auth", "WPA"),
            ("render", "unicode"),
        ],
    )
    .unwrap();
    assert!(!qr_wifi.text.is_empty());

    let mock_users = run(
        &reg,
        "lorem-gen",
        "",
        &[("mode", "mock-users-json"), ("count", "2")],
    )
    .unwrap();
    let mu: serde_json::Value = serde_json::from_str(&mock_users.text).unwrap();
    assert_eq!(mu.as_array().unwrap().len(), 2);
}
