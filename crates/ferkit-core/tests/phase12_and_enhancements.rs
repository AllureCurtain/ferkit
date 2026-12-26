use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use lopdf::{dictionary, Document, Object, Stream};
use serde_json::{json, Value};

fn run(id: &str, input: &ToolInput, options: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = ToolRegistry::with_builtin_tools()
        .get(id)
        .unwrap_or_else(|| panic!("missing builtin tool `{id}`"));
    let opts = ToolOptions::from_pairs(&tool.options_schema(), options.iter().copied())?;
    tool.execute(input, &opts, &CancellationToken::new())
}

fn synthetic_uri(scheme: &str, rest: &str) -> String {
    format!("{scheme}://{rest}")
}

fn sample_pdf(labels: &str) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let mut kids = Vec::<Object>::new();
    for label in labels.chars() {
        let contents = doc.add_object(Stream::new(
            dictionary! {},
            format!("0 0 1 rg 0 0 72 144 re f BT /F1 12 Tf 10 50 Td ({label}) Tj ET").into_bytes(),
        ));
        kids.push(
            doc.add_object(dictionary! {"Type"=>"Page","Parent"=>tree,"Contents"=>contents})
                .into(),
        );
    }
    doc.objects.insert(
        tree,
        dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => labels.len() as i64,
            "MediaBox" => vec![0.into(), 0.into(), 72.into(), 144.into()],
            "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
        }
        .into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>tree});
    doc.trailer.set("Root", root);
    let mut data = Vec::new();
    doc.save_to(&mut data).unwrap();
    data
}

// ---------------------------------------------------------------------------
// A. Phase 12 新增 8 个工具
// ---------------------------------------------------------------------------

#[test]
fn phone_format_uk_formats_extension_and_invalid() {
    let input = ToolInput::from_text("020 8366 1177 ext. 42");

    let intl = run(
        "phone-format",
        &input,
        &[("region", "GB"), ("format", "international")],
    )
    .unwrap();
    let data = intl.structured.unwrap();
    assert_eq!(data["valid"], true);
    assert_eq!(data["region"], "GB");
    assert_eq!(data["extension"], "42");
    assert_eq!(intl.text, data["international"].as_str().unwrap());
    assert!(intl.text.contains("+44") && intl.text.contains("42"));

    let national = run(
        "phone-format",
        &input,
        &[("region", "GB"), ("format", "national")],
    )
    .unwrap();
    assert_eq!(national.text, data["national"].as_str().unwrap());
    assert!(national.text.contains("020") && national.text.contains("42"));

    let e164 = run(
        "phone-format",
        &input,
        &[("region", "GB"), ("format", "e164")],
    )
    .unwrap();
    assert_eq!(e164.text, "+442083661177");

    let rfc = run(
        "phone-format",
        &input,
        &[("region", "GB"), ("format", "rfc3966")],
    )
    .unwrap();
    assert_eq!(rfc.text, data["rfc3966"].as_str().unwrap());
    assert!(rfc.text.starts_with("tel:+44") && rfc.text.contains(";ext=42"));

    let as_json = run(
        "phone-format",
        &input,
        &[("region", "GB"), ("format", "json")],
    )
    .unwrap();
    let parsed: Value = serde_json::from_str(&as_json.text).unwrap();
    assert_eq!(parsed["valid"], true);
    assert_eq!(parsed["extension"], "42");
    assert_eq!(parsed["e164"], "+442083661177");

    assert!(run(
        "phone-format",
        &ToolInput::from_text("not-a-phone"),
        &[("region", "GB")]
    )
    .is_err());
    assert!(run(
        "phone-format",
        &ToolInput::from_text(""),
        &[("region", "GB")]
    )
    .is_err());
}

#[test]
fn keycode_info_events_modifiers_special_keys_and_errors() {
    let down = run(
        "keycode-info",
        &ToolInput::from_text(
            r#"{"kind":"down","key":"k","modifiers":["shift","cmd","ctrl","alt","control","option","super"],"repeat":true}"#,
        ),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(down["kind"], "down");
    assert_eq!(down["key"], "K");
    assert_eq!(down["repeat"], true);
    assert_eq!(down["modifiers"], json!(["Ctrl", "Alt", "Shift", "Meta"]));
    assert_eq!(down["shortcut"], "Ctrl+Alt+Shift+Meta+K");

    let up = run(
        "keycode-info",
        &ToolInput::from_text(r#"{"kind":"up","key":"a"}"#),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(up["kind"], "up");
    assert_eq!(up["repeat"], false);
    assert_eq!(up["modifiers"], json!([]));
    assert_eq!(up["shortcut"], "A");

    for (raw_key, expected) in [
        ("space", "Space"),
        (" ", "Space"),
        ("esc", "Escape"),
        ("escape", "Escape"),
        ("enter", "Enter"),
        ("return", "Enter"),
    ] {
        let payload = json!({"kind": "down", "key": raw_key}).to_string();
        let out = run("keycode-info", &ToolInput::from_text(payload), &[])
            .unwrap()
            .structured
            .unwrap();
        assert_eq!(out["key"], expected, "key={raw_key}");
    }

    assert!(run(
        "keycode-info",
        &ToolInput::from_text(r#"{"kind":"press","key":"k"}"#),
        &[]
    )
    .is_err());
    assert!(run(
        "keycode-info",
        &ToolInput::from_text(r#"{"kind":"down","key":""}"#),
        &[]
    )
    .is_err());
    assert!(run(
        "keycode-info",
        &ToolInput::from_text(r#"{"kind":"down","key":"k","modifiers":["hyper"]}"#),
        &[]
    )
    .is_err());
}

#[test]
fn benchmark_statistics_mixed_units_baseline_scientific_and_zero_baseline() {
    let seq: Vec<u32> = (1..=100).collect();
    let stats = run(
        "benchmark",
        &ToolInput::from_text(serde_json::to_string(&seq).unwrap()),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    let samples = &stats["groups"]["samples"];
    assert_eq!(samples["count"], 100);
    assert!((samples["mean"].as_f64().unwrap() - 50.5).abs() < 1e-9);
    assert!((samples["median"].as_f64().unwrap() - 50.5).abs() < 1e-9);
    assert!((samples["p95"].as_f64().unwrap() - 95.0).abs() < 1e-9);
    assert!((samples["p99"].as_f64().unwrap() - 99.0).abs() < 1e-9);

    let compared = run(
        "benchmark",
        &ToolInput::from_text(r#"{"before":["1000µs","2ms",3],"after":[0.8,1,1.2]}"#),
        &[("unit", "ms"), ("baseline", "before")],
    )
    .unwrap()
    .structured
    .unwrap();
    let before = &compared["groups"]["before"];
    let after = &compared["groups"]["after"];
    assert!((before["mean"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    assert!((before["change_percent"].as_f64().unwrap() - 0.0).abs() < 1e-9);
    assert!((after["mean"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert!((after["change_percent"].as_f64().unwrap() - (-50.0)).abs() < 1e-9);

    // Regression: uppercase scientific notation `1.5E3ms` must parse as 1500ms (1.5s).
    let sci = run(
        "benchmark",
        &ToolInput::from_text(r#"["1.5E3ms","500ms"]"#),
        &[("unit", "ms")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert!((sci["groups"]["samples"]["mean"].as_f64().unwrap() - 1000.0).abs() < 1e-9);

    let sci_sec = run(
        "benchmark",
        &ToolInput::from_text(r#"["1.5E3ms"]"#),
        &[("unit", "s")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert!((sci_sec["groups"]["samples"]["mean"].as_f64().unwrap() - 1.5).abs() < 1e-9);

    // Zero baseline must fail.
    assert!(run(
        "benchmark",
        &ToolInput::from_text(r#"{"zero":[0,0],"after":[1,2]}"#),
        &[("baseline", "zero")]
    )
    .is_err());
    assert!(run(
        "benchmark",
        &ToolInput::from_text(r#"{"a":[1,2]}"#),
        &[("baseline", "missing")]
    )
    .is_err());
}

#[test]
fn git_log_format_conventional_grouping_version_and_full_log() {
    let raw = "\
abcd123 feat(ui): add split tabs
1122abc fix: restore editor focus
feat(api)!: rename execute method
BREAKING CHANGE: drop legacy v1 handler";

    let by_type = run(
        "git-log-format",
        &ToolInput::from_text(raw),
        &[("group_by", "type"), ("version", "v1.2.0")],
    )
    .unwrap();
    assert!(by_type.text.starts_with("# v1.2.0\n\n"));
    assert!(by_type.text.contains("## feat"));
    assert!(by_type.text.contains("## fix"));
    assert!(by_type.text.contains("**BREAKING**"));
    assert!(by_type
        .text
        .contains("BREAKING CHANGE: drop legacy v1 handler"));
    let data = by_type.structured.unwrap();
    assert_eq!(data["version"], "v1.2.0");
    assert_eq!(data["count"], 3);
    assert_eq!(data["commits"][0]["type"], "feat");
    assert_eq!(data["commits"][0]["scope"], "ui");
    assert_eq!(data["commits"][1]["type"], "fix");
    assert_eq!(data["commits"][2]["breaking"], true);

    let by_scope = run(
        "git-log-format",
        &ToolInput::from_text(raw),
        &[("group_by", "scope")],
    )
    .unwrap();
    assert!(by_scope.text.contains("## ui"));
    assert!(by_scope.text.contains("## api"));
    assert!(by_scope.text.contains("## other"));

    let ungrouped = run(
        "git-log-format",
        &ToolInput::from_text(raw),
        &[("group_by", "none")],
    )
    .unwrap();
    assert!(!ungrouped.text.contains("## "));
    assert!(ungrouped.text.contains("add split tabs"));
    assert!(ungrouped.text.contains("restore editor focus"));

    let full_log = "\
commit 0123456789abcdef1234567890abcdef12345678
Author: Ada Lovelace <ada@example.org>
Date:   Mon Dec 23 09:00:00 2026 +0000

    feat(core): support full git log parsing

    BREAKING CHANGE: remove deprecated flag

commit deadbeef1234567890abcdef1234567890abcdef
Author: Bob <bob@example.org>
Date:   Mon Dec 23 10:00:00 2026 +0000

    fix(cli): exit non-zero on error
";
    let parsed_full = run("git-log-format", &ToolInput::from_text(full_log), &[])
        .unwrap()
        .structured
        .unwrap();
    assert_eq!(parsed_full["count"], 2);
    assert_eq!(
        parsed_full["commits"][0]["hash"],
        "0123456789abcdef1234567890abcdef12345678"
    );
    assert_eq!(parsed_full["commits"][0]["type"], "feat");
    assert_eq!(parsed_full["commits"][0]["scope"], "core");
    assert_eq!(parsed_full["commits"][0]["breaking"], true);
    assert_eq!(
        parsed_full["commits"][1]["hash"],
        "deadbeef1234567890abcdef1234567890abcdef"
    );
    assert_eq!(parsed_full["commits"][1]["type"], "fix");
    assert_eq!(parsed_full["commits"][1]["scope"], "cli");
}

#[test]
fn git_branch_name_options_commit_output_and_utf8_truncation() {
    let title = ToolInput::from_text("Fix OAuth callback timeout!");
    let branch_out = run(
        "git-branch-name",
        &title,
        &[
            ("prefix", "fix"),
            ("issue", "PROJ-42"),
            ("scope", "auth"),
            ("output", "branch"),
        ],
    )
    .unwrap();
    assert_eq!(branch_out.text, "fix/proj-42-fix-oauth-callback-timeout");
    let data = branch_out.structured.unwrap();
    assert_eq!(data["branch"], "fix/proj-42-fix-oauth-callback-timeout");
    assert_eq!(
        data["commit"],
        "fix(auth): Fix OAuth callback timeout! (#proj-42)"
    );

    let commit_out = run(
        "git-branch-name",
        &title,
        &[
            ("prefix", "fix"),
            ("issue", "PROJ-42"),
            ("scope", "auth"),
            ("output", "commit"),
        ],
    )
    .unwrap();
    assert_eq!(
        commit_out.text,
        "fix(auth): Fix OAuth callback timeout! (#proj-42)"
    );

    // Chinese + special symbols + overlong title must truncate safely at a UTF-8 char boundary.
    let long_cjk = "修复 支付回调 100% 超时问题！".repeat(30);
    let truncated = run(
        "git-branch-name",
        &ToolInput::from_text(long_cjk),
        &[("prefix", "feat"), ("output", "branch")],
    )
    .unwrap();
    let (prefix, tail) = truncated.text.split_once('/').unwrap();
    assert_eq!(prefix, "feat");
    assert!(!tail.is_empty());
    assert!(tail.len() <= 240, "tail exceeded 240 bytes: {}", tail.len());
    assert!(tail.contains("修复"));

    assert!(run("git-branch-name", &ToolInput::from_text("!!!"), &[]).is_err());
}

#[test]
fn package_diff_cargo_npm_lockfiles_and_multi_version_regression() {
    let git_url = synthetic_uri("https", "example.org/lib.git");
    let cargo_left = r#"
[dependencies]
serde = "1.0.0"
log = "0.4.22"
old_crate = "0.1.0"
local_lib = { path = "../old" }
"#;
    let cargo_right = format!(
        r#"
[dependencies]
serde = "1.0.1"
log = "0.4.20"
anyhow = "1.0.95"
local_lib = {{ git = "{git_url}", tag = "v1.0.0" }}
"#
    );
    let cargo_diff = run(
        "package-diff",
        &ToolInput::from_pair(cargo_left, cargo_right),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(cargo_diff["change_count"], 5);
    let by_path = |data: &Value, path: &str| {
        data["changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == path)
            .unwrap_or_else(|| panic!("missing change for {path}: {data}"))
            .clone()
    };
    assert_eq!(
        by_path(&cargo_diff, "dependencies/serde")["change"],
        "upgrade"
    );
    assert_eq!(
        by_path(&cargo_diff, "dependencies/log")["change"],
        "downgrade"
    );
    assert_eq!(
        by_path(&cargo_diff, "dependencies/anyhow")["change"],
        "added"
    );
    assert_eq!(
        by_path(&cargo_diff, "dependencies/old_crate")["change"],
        "removed"
    );
    assert_eq!(
        by_path(&cargo_diff, "dependencies/local_lib")["change"],
        "source"
    );

    let pkg_json_diff = run(
        "package-diff",
        &ToolInput::from_pair(
            r#"{"dependencies":{"react":"^18.2.0"}}"#,
            r#"{"dependencies":{"react":"^19.0.0"}}"#,
        ),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(pkg_json_diff["change_count"], 1);
    assert_eq!(pkg_json_diff["changes"][0]["change"], "constraint");

    let tgz_old = synthetic_uri("https", "example.org/lodash-4.17.20.tgz");
    let tgz_new = synthetic_uri("https", "example.org/lodash-4.17.21.tgz");
    let npm_lock_left = json!({
        "lockfileVersion": 3,
        "packages": {
            "": { "name": "app", "version": "1.0.0" },
            "node_modules/lodash": { "version": "4.17.20", "resolved": tgz_old }
        }
    })
    .to_string();
    let npm_lock_right = json!({
        "lockfileVersion": 3,
        "packages": {
            "": { "name": "app", "version": "1.0.0" },
            "node_modules/lodash": { "version": "4.17.21", "resolved": tgz_new }
        }
    })
    .to_string();
    let npm_lock_diff = run(
        "package-diff",
        &ToolInput::from_pair(npm_lock_left, npm_lock_right),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(npm_lock_diff["change_count"], 1);
    assert_eq!(npm_lock_diff["changes"][0]["path"], "node_modules/lodash");

    // Regression: Cargo.lock with duplicate package `foo` (1.0.0 & 2.0.0) on left and only 2.0.0 on right
    // must report exactly 1 change: `foo` 1.0.0 removed (NOT upgraded to 2.0.0).
    let lock_left = r#"
version = 3

[[package]]
name = "foo"
version = "1.0.0"

[[package]]
name = "foo"
version = "2.0.0"
"#;
    let lock_right = r#"
version = 3

[[package]]
name = "foo"
version = "2.0.0"
"#;
    let lock_diff = run(
        "package-diff",
        &ToolInput::from_pair(lock_left, lock_right),
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(lock_diff["change_count"], 1, "{lock_diff}");
    let only = &lock_diff["changes"][0];
    assert_eq!(only["change"], "removed", "{lock_diff}");
    assert!(
        only["path"].as_str().unwrap_or_default().starts_with("foo"),
        "{lock_diff}"
    );
    assert_eq!(only["before"]["version"], "1.0.0", "{lock_diff}");
    assert!(only["after"].is_null(), "{lock_diff}");
}

#[test]
fn path_convert_windows_unc_unix_file_uri_roundtrip_and_errors() {
    let win = r"C:\文档\FerKit 100%.txt";
    let uri = run(
        "path-convert",
        &ToolInput::from_text(win),
        &[("to", "file-uri")],
    )
    .unwrap()
    .text;
    assert_eq!(
        uri,
        synthetic_uri("file", "/C:/%E6%96%87%E6%A1%A3/FerKit%20100%25.txt")
    );

    let unix = run(
        "path-convert",
        &ToolInput::from_text(&uri),
        &[("to", "unix")],
    )
    .unwrap()
    .text;
    assert_eq!(unix, "C:/文档/FerKit 100%.txt");

    let back_win = run(
        "path-convert",
        &ToolInput::from_text(&unix),
        &[("to", "windows")],
    )
    .unwrap()
    .text;
    assert_eq!(back_win, win);

    let unc = r"\\server\share\a b.txt";
    let unc_uri = run(
        "path-convert",
        &ToolInput::from_text(unc),
        &[("to", "file-uri")],
    )
    .unwrap()
    .text;
    assert_eq!(unc_uri, synthetic_uri("file", "server/share/a%20b.txt"));

    let back_unc = run(
        "path-convert",
        &ToolInput::from_text(&unc_uri),
        &[("to", "unc")],
    )
    .unwrap()
    .text;
    assert_eq!(back_unc, unc);

    let localhost_uri = synthetic_uri("file", "localhost/tmp/a%20b.txt");
    let localhost = run(
        "path-convert",
        &ToolInput::from_text(localhost_uri),
        &[("to", "unix")],
    )
    .unwrap()
    .text;
    assert_eq!(localhost, "/tmp/a b.txt");

    assert!(run(
        "path-convert",
        &ToolInput::from_text("relative/path.txt"),
        &[("to", "file-uri")]
    )
    .is_err());
    assert!(run(
        "path-convert",
        &ToolInput::from_text("/tmp/local.txt"),
        &[("to", "unc")]
    )
    .is_err());
    assert!(run(
        "path-convert",
        &ToolInput::from_text(r"C:\local.txt"),
        &[("to", "unc")]
    )
    .is_err());
}

#[test]
fn human_readable_all_quantities_roundtrip_scientific_and_zero() {
    // Bytes (IEC & SI, format & parse)
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1572864"),
            &[("kind", "bytes"), ("system", "iec"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "1.50 MiB"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1.50 MiB"),
            &[("kind", "bytes"), ("system", "iec"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        1572864.0
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1500000"),
            &[("kind", "bytes"), ("system", "si"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "1.50 MB"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1.50 MB"),
            &[("kind", "bytes"), ("system", "si"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        1500000.0
    );

    // Duration, length, mass, number, precision
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("90"),
            &[("kind", "duration"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "1.50 min"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1.5h"),
            &[("kind", "duration"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        5400.0
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1500"),
            &[("kind", "length"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "1.50 km"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("25cm"),
            &[("kind", "length"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        0.25
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("2500"),
            &[("kind", "mass"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "2.50 kg"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("500mg"),
            &[("kind", "mass"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        0.5
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1250000"),
            &[("kind", "number"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "1.25 M"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("2.5K"),
            &[("kind", "number"), ("mode", "parse")],
        )
        .unwrap()
        .structured
        .unwrap()["value"],
        2500.0
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("1572864"),
            &[("kind", "bytes"), ("precision", "4")],
        )
        .unwrap()
        .text,
        "1.5000 MiB"
    );

    // Regression: uppercase scientific notation `1.5E3ms` parses to 1.5 seconds.
    let sci = run(
        "human-readable",
        &ToolInput::from_text("1.5E3ms"),
        &[("kind", "duration"), ("mode", "parse")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert!((sci["value"].as_f64().unwrap() - 1.5).abs() < 1e-9);

    // Regression: zero quantities format in base units (`0.00 s`, `0.00 m`, `0.00 B`).
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("0"),
            &[("kind", "duration"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "0.00 s"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("0"),
            &[("kind", "length"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "0.00 m"
    );
    assert_eq!(
        run(
            "human-readable",
            &ToolInput::from_text("0"),
            &[("kind", "bytes"), ("mode", "format")],
        )
        .unwrap()
        .text,
        "0.00 B"
    );
}

// ---------------------------------------------------------------------------
// B. 7 项 Phase 12 已有工具增强
// ---------------------------------------------------------------------------

#[test]
fn curl_parse_six_new_targets_headers_json_dollar_and_multipart() {
    let items_url = synthetic_uri("https", "example.org/v1/items?page=2&sort=asc");
    let upload_url = synthetic_uri("https", "example.org/v1/upload");
    let json_cmd = format!(
        r#"curl -X POST '{items_url}' -H 'X-Tag: alpha' -H 'X-Tag: beta' -H 'Content-Type: application/json' -d '{{"price":"$99","ok":true}}'"#
    );
    let form_cmd = format!(r#"curl -X POST '{upload_url}' -F 'name=ferkit' -F 'mode=offline'"#);
    let secret_file_cmd = format!(r#"curl -X POST '{upload_url}' -F 'file=@secret'"#);

    for target in ["java-okhttp", "kotlin", "swift", "axios", "php", "csharp"] {
        let out = run(
            "curl-parse",
            &ToolInput::from_text(&json_cmd),
            &[("target", target)],
        )
        .unwrap();
        assert!(out.text.contains(&items_url), "{target}: {}", out.text);
        assert!(
            out.text.contains("alpha") && out.text.contains("beta"),
            "{target}: {}",
            out.text
        );
        if matches!(target, "php" | "kotlin") {
            assert!(
                out.text.contains(r"\$99"),
                "{target} should escape `$`: {}",
                out.text
            );
        } else {
            assert!(out.text.contains("$99"), "{target}: {}", out.text);
        }

        let form_out = run(
            "curl-parse",
            &ToolInput::from_text(&form_cmd),
            &[("target", target)],
        )
        .unwrap();
        assert!(
            form_out.text.contains("multipart/form-data; boundary=")
                && form_out.text.contains("ferkit")
                && form_out.text.contains("offline"),
            "{target}: {}",
            form_out.text
        );

        assert!(
            run(
                "curl-parse",
                &ToolInput::from_text(&secret_file_cmd),
                &[("target", target)],
            )
            .is_err(),
            "{target} must reject `-F file=@secret`"
        );
    }
}

#[test]
fn regex_test_csv_jsonl_and_replace_precedence() {
    let pattern = r"(?P<pkg>[a-z]+)-(?P<ver>\d+\.\d+)(?:-(?P<tag>[a-z]+))?";
    let input = ToolInput::from_text("alpha-1.0-rc\nbeta-2.3\n");

    let csv_out = run(
        "regex-test",
        &input,
        &[("pattern", pattern), ("output", "csv")],
    )
    .unwrap();
    let structured = csv_out.structured.unwrap();
    assert_eq!(structured["format"], "csv");
    let mut rdr = csv::Reader::from_reader(csv_out.text.as_bytes());
    let headers: Vec<String> = rdr.headers().unwrap().iter().map(str::to_owned).collect();
    assert_eq!(headers, vec!["start", "end", "match", "pkg", "ver", "tag"]);
    let rows: Vec<Vec<String>> = rdr
        .records()
        .map(|r| r.unwrap().iter().map(str::to_owned).collect())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(&rows[0][2..], &["alpha-1.0-rc", "alpha", "1.0", "rc"]);
    assert_eq!(&rows[1][2..], &["beta-2.3", "beta", "2.3", ""]);

    let jsonl_out = run(
        "regex-test",
        &input,
        &[("pattern", pattern), ("output", "jsonl")],
    )
    .unwrap();
    let lines: Vec<&str> = jsonl_out.text.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: Value = serde_json::from_str(lines[0]).unwrap();
    let second: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(first["match"], "alpha-1.0-rc");
    assert_eq!(second["match"], "beta-2.3");

    // `replace_with` takes precedence over `output=csv`.
    let replaced = run(
        "regex-test",
        &input,
        &[
            ("pattern", pattern),
            ("output", "csv"),
            ("replace_with", "$pkg@$ver"),
        ],
    )
    .unwrap();
    assert_eq!(replaced.text, "alpha@1.0\nbeta@2.3\n");
}

#[test]
fn cron_explain_reproducible_base_time_and_invalid_base_time() {
    let run_cron = || {
        run(
            "cron-explain",
            &ToolInput::from_text("*/15 * * * *"),
            &[("base_time", "2026-01-01T00:00:00Z"), ("count", "3")],
        )
        .unwrap()
        .structured
        .unwrap()
    };
    let first = run_cron();
    let second = run_cron();
    assert_eq!(first, second);
    assert_eq!(
        first["upcoming_utc"],
        json!([
            "2026-01-01T00:15:00+00:00",
            "2026-01-01T00:30:00+00:00",
            "2026-01-01T00:45:00+00:00"
        ])
    );

    assert!(run(
        "cron-explain",
        &ToolInput::from_text("*/15 * * * *"),
        &[("base_time", "not-an-rfc3339-time")],
    )
    .is_err());
}

#[test]
fn timestamp_batch_error_lines_and_difference_precision() {
    let batch = run(
        "timestamp",
        &ToolInput::from_text("1700000000\n\n2023-11-14T22:13:21Z\n"),
        &[("mode", "batch")],
    )
    .unwrap()
    .structured
    .unwrap();
    let items = batch.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["unix_seconds"], 1_700_000_000);
    assert_eq!(items[1]["unix_seconds"], 1_700_000_001);

    let err = run(
        "timestamp",
        &ToolInput::from_text("1700000000\n\ninvalid-ts\n"),
        &[("mode", "batch")],
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("Line 3"), "unexpected error: {err}");

    let diff = run(
        "timestamp",
        &ToolInput::from_text("1700000000000000000\n1700000001250000500"),
        &[("mode", "difference")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert!((diff["difference_seconds"].as_f64().unwrap() - 1.25).abs() < 1e-9);
    assert_eq!(diff["difference_micros"], "1250000");
    assert_eq!(diff["difference_nanos"], "1250000500");

    assert!(run(
        "timestamp",
        &ToolInput::from_text("1700000000"),
        &[("mode", "difference")],
    )
    .is_err());
    assert!(run(
        "timestamp",
        &ToolInput::from_text("1700000000\n1700000001\n1700000002"),
        &[("mode", "difference")],
    )
    .is_err());
}

#[test]
fn code_format_ts_tsx_jsx_comments_and_scss() {
    let ts_src =
        "// keep leading ts comment\nconst answer:number=42;export function add(a:number,b:number):number{return a+b;}";
    for lang in ["typescript", "ts"] {
        let pretty = run(
            "code-format",
            &ToolInput::from_text(ts_src),
            &[("language", lang), ("mode", "pretty")],
        )
        .unwrap();
        assert!(
            pretty.text.contains("keep leading ts comment"),
            "{lang}: {}",
            pretty.text
        );
        assert!(pretty.text.contains('\n'), "{lang}: {}", pretty.text);

        let minified = run(
            "code-format",
            &ToolInput::from_text(ts_src),
            &[("language", lang), ("mode", "minify")],
        )
        .unwrap();
        assert!(minified.text.len() < pretty.text.len(), "{lang}");
        assert!(minified.text.contains("add("), "{lang}: {}", minified.text);
    }

    let tsx_src =
        "// keep tsx comment\nexport const App=({name}:{name:string})=><main><span>{name}</span></main>;";
    let tsx_pretty = run(
        "code-format",
        &ToolInput::from_text(tsx_src),
        &[("language", "tsx"), ("mode", "pretty")],
    )
    .unwrap();
    assert!(tsx_pretty.text.contains("keep tsx comment"));
    let tsx_min = run(
        "code-format",
        &ToolInput::from_text(tsx_src),
        &[("language", "tsx"), ("mode", "minify")],
    )
    .unwrap();
    assert!(tsx_min.text.len() < tsx_pretty.text.len());

    let jsx_src =
        "// keep jsx comment\nexport const Badge=({label})=><span className=\"tag\">{label}</span>;";
    let jsx_pretty = run(
        "code-format",
        &ToolInput::from_text(jsx_src),
        &[("language", "jsx"), ("mode", "pretty")],
    )
    .unwrap();
    assert!(jsx_pretty.text.contains("keep jsx comment"));
    let jsx_min = run(
        "code-format",
        &ToolInput::from_text(jsx_src),
        &[("language", "jsx"), ("mode", "minify")],
    )
    .unwrap();
    assert!(jsx_min.text.len() < jsx_pretty.text.len());

    let scss_src = "$accent:#2563eb;\n// brand comment\n.card{color:$accent;&:hover{opacity:0.9;}}";
    let scss_pretty = run(
        "code-format",
        &ToolInput::from_text(scss_src),
        &[("language", "scss"), ("mode", "pretty")],
    )
    .unwrap();
    assert!(scss_pretty.text.contains("$accent") && scss_pretty.text.contains("&:hover"));
    let scss_min = run(
        "code-format",
        &ToolInput::from_text(scss_src),
        &[("language", "scss"), ("mode", "minify")],
    )
    .unwrap();
    assert!(!scss_min.text.contains("// brand comment"));
    assert!(scss_min.text.contains("$accent:#2563eb;"));
    assert!(scss_min.text.contains("&:hover"));
    assert!(scss_min.text.len() < scss_pretty.text.len());
}

#[test]
fn line_tools_seeded_shuffle_column_numeric_sort_and_affixes() {
    let lines = ToolInput::from_text("one\ntwo\nthree\nfour\nfive\nsix");
    let shuffle_a = run(
        "line-tools",
        &lines,
        &[("sort", "shuffle"), ("seed", "12345")],
    )
    .unwrap()
    .text;
    let shuffle_b = run(
        "line-tools",
        &lines,
        &[("sort", "shuffle"), ("seed", "12345")],
    )
    .unwrap()
    .text;
    assert_eq!(shuffle_a, shuffle_b);
    let mut sorted_items: Vec<&str> = shuffle_a.lines().collect();
    sorted_items.sort_unstable();
    assert_eq!(
        sorted_items,
        vec!["five", "four", "one", "six", "three", "two"]
    );

    let col_sorted = run(
        "line-tools",
        &ToolInput::from_text("b,10\na,2\nc,100\nd,1.5"),
        &[
            ("sort", "numeric"),
            ("sort_column", "2"),
            ("separator", ","),
            ("prefix", "["),
            ("suffix", "]"),
        ],
    )
    .unwrap()
    .text;
    assert_eq!(col_sorted, "[d,1.5]\n[a,2]\n[b,10]\n[c,100]");
}

#[test]
fn table_convert_excel_clipboard_and_latex_escaping_alignment() {
    let clipboard = "\u{feff}col1\tcol2\r\n\"  spaced  \"\t\"say \"\"hi\"\"\"";
    let parsed_json = run(
        "table-convert",
        &ToolInput::from_text(clipboard),
        &[("from", "excel-clipboard"), ("to", "json")],
    )
    .unwrap()
    .text;
    let rows: Value = serde_json::from_str(&parsed_json).unwrap();
    assert_eq!(rows[0]["col1"], "  spaced  ");
    assert_eq!(rows[0]["col2"], "say \"hi\"");

    let back_clip = run(
        "table-convert",
        &ToolInput::from_text(&parsed_json),
        &[("from", "json"), ("to", "excel-clipboard")],
    )
    .unwrap()
    .text;
    assert!(back_clip.contains("\r\n"));
    assert!(back_clip.contains('\t'));
    assert!(back_clip.contains("\"say \"\"hi\"\"\""));

    let special_json = r#"[{"k":"a_b$c%d&e","v":"x\\y^z~w"}]"#;
    for (align, spec) in [("left", "{ll}"), ("center", "{cc}"), ("right", "{rr}")] {
        let tex = run(
            "table-convert",
            &ToolInput::from_text(special_json),
            &[("from", "json"), ("to", "latex"), ("align", align)],
        )
        .unwrap()
        .text;
        assert!(tex.contains(&format!("\\begin{{tabular}}{spec}")), "{tex}");
        assert!(tex.contains(r"a\_b\$c\%d\&e"), "{tex}");
        assert!(
            tex.contains(r"x\textbackslash{}y\textasciicircum{}z\textasciitilde{}w"),
            "{tex}"
        );
        assert!(tex.ends_with(r"\end{tabular}"));
    }
}

// ---------------------------------------------------------------------------
// C. 其余 Bug 回归用例
// ---------------------------------------------------------------------------

#[test]
fn code_diff_js_keyword_boundary_and_rust_comment_blank_lines() {
    let js_diff = run(
        "code-diff",
        &ToolInput::from_pair("let a = 1;", "const a = 1;"),
        &[("language", "javascript")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(js_diff["total_changes"], 1, "{js_diff}");
    assert_eq!(js_diff["changes"][0]["left"]["text"], "let", "{js_diff}");
    assert_eq!(js_diff["changes"][0]["right"]["text"], "const", "{js_diff}");

    let rust_diff = run(
        "code-diff",
        &ToolInput::from_pair("// a\n// b\nfn f() {}", "// a\n\n// b\nfn f() {}"),
        &[("language", "rust"), ("ignore_comments", "false")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(rust_diff["total_changes"], 0, "{rust_diff}");
    assert_eq!(rust_diff["equal"], true, "{rust_diff}");
}

#[test]
fn pdf_to_image_trimmed_single_page_returns_png() {
    let out = run(
        "pdf-to-image",
        &ToolInput::Bytes(sample_pdf("AB")),
        &[("pages", " 1 ")],
    )
    .unwrap();
    let bin = out.binary.unwrap();
    assert_eq!(bin.mime, "image/png");
    assert!(
        bin.bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected PNG header, got {:?}",
        &bin.bytes[..bin.bytes.len().min(8)]
    );
    assert_eq!(out.structured.unwrap()["page"], 1);
}

#[test]
fn excel_convert_roundtrip_merged_dates_formulas_and_sheet_selection() {
    let csv = "id,name\n001,Alice\n002,张三";
    let xlsx_out = run(
        "excel-convert",
        &ToolInput::from_text(csv),
        &[("sheet", "Users"), ("to", "xlsx")],
    )
    .unwrap();
    let roundtrip = run(
        "excel-convert",
        &ToolInput::Bytes(xlsx_out.binary.unwrap().bytes),
        &[("sheet", "Users"), ("to", "csv")],
    )
    .unwrap();
    assert_eq!(roundtrip.text, csv);

    // Merged date cell + formula + worksheet selection by name and 1-based index.
    let mut book = rust_xlsxwriter::Workbook::new();
    book.add_worksheet()
        .set_name("Intro")
        .unwrap()
        .write_string(0, 0, "cover")
        .unwrap();
    let sheet = book.add_worksheet();
    sheet.set_name("Data").unwrap();
    sheet
        .write_string(0, 0, "date")
        .unwrap()
        .write_string(0, 1, "note")
        .unwrap();
    let date_fmt = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
    sheet.merge_range(1, 0, 2, 0, "", &date_fmt).unwrap();
    sheet
        .write_number_with_format(1, 0, 45292.0, &date_fmt)
        .unwrap();
    sheet.write_formula(1, 1, "=1+1").unwrap();
    sheet.write_string(2, 1, "ok").unwrap();
    let bytes = book.save_to_buffer().unwrap();

    let by_name = run(
        "excel-convert",
        &ToolInput::Bytes(bytes.clone()),
        &[("sheet", "Data"), ("range", "A1:B3"), ("formulas", "true")],
    )
    .unwrap();
    assert_eq!(
        by_name.text,
        "date,note\n2024-01-01 00:00:00,=1+1\n2024-01-01 00:00:00,ok"
    );

    let by_index = run(
        "excel-convert",
        &ToolInput::Bytes(bytes.clone()),
        &[("sheet", "2"), ("range", "A1:B3"), ("formulas", "true")],
    )
    .unwrap();
    assert_eq!(by_index.text, by_name.text);

    assert!(run(
        "excel-convert",
        &ToolInput::Bytes(bytes),
        &[("sheet", "Missing")],
    )
    .is_err());
}
