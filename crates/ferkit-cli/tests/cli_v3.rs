//! End-to-end CLI v3 integration tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn ferkit_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferkit"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

#[test]
fn cli_v3_recipes_run_openapi_breaking_gate_exit_codes_and_no_assert() {
    let tmp = tempfile::tempdir().expect("create tempdir");
    let root = repo_root();

    let base_yaml = tmp.path().join("base.yaml");
    let additive_yaml = tmp.path().join("additive.yaml");
    let breaking_yaml = tmp.path().join("breaking.yaml");

    fs::write(
        &base_yaml,
        "openapi: 3.0.3\ninfo:\n  title: Demo\n  version: '1.0.0'\npaths:\n  /users:\n    get:\n      responses:\n        '200':\n          description: OK\n",
    )
    .expect("write base.yaml");
    fs::write(
        &additive_yaml,
        "openapi: 3.0.3\ninfo:\n  title: Demo\n  version: '1.1.0'\npaths:\n  /users:\n    get:\n      responses:\n        '200':\n          description: OK\n  /health:\n    get:\n      responses:\n        '200':\n          description: OK\n",
    )
    .expect("write additive.yaml");
    fs::write(
        &breaking_yaml,
        "openapi: 3.0.3\ninfo:\n  title: Demo\n  version: '2.0.0'\npaths:\n  /health:\n    get:\n      responses:\n        '200':\n          description: OK\n",
    )
    .expect("write breaking.yaml");

    // Additive change passes with exit code 0.
    let pass_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "openapi-breaking-gate",
            "--dir",
            root.to_str().unwrap(),
            "-f",
            base_yaml.to_str().unwrap(),
            "--right-file",
            additive_yaml.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("run additive openapi-breaking-gate");
    assert_eq!(
        pass_out.status.code(),
        Some(0),
        "expected exit 0 on additive change, stderr: {}",
        String::from_utf8_lossy(&pass_out.stderr)
    );
    let pass_json: Value = serde_json::from_slice(&pass_out.stdout).expect("parse pass json");
    assert_eq!(pass_json["ok"], true);
    assert_eq!(pass_json["gate"]["passed"], true);

    // Breaking change fails in text mode with exit code 3 and stderr summary.
    let fail_text = ferkit_bin()
        .args([
            "recipes",
            "run",
            "openapi-breaking-gate",
            "--dir",
            root.to_str().unwrap(),
            "-f",
            base_yaml.to_str().unwrap(),
            "--right-file",
            breaking_yaml.to_str().unwrap(),
        ])
        .output()
        .expect("run breaking openapi-breaking-gate text");
    assert_eq!(fail_text.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&fail_text.stderr).contains("gate failed:"));

    // Breaking change fails in JSON mode with exit code 3 and `gate.passed == false`.
    let fail_json_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "openapi-breaking-gate",
            "--dir",
            root.to_str().unwrap(),
            "-f",
            base_yaml.to_str().unwrap(),
            "--right-file",
            breaking_yaml.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("run breaking openapi-breaking-gate json");
    assert_eq!(fail_json_out.status.code(), Some(3));
    let fail_json: Value = serde_json::from_slice(&fail_json_out.stdout).expect("parse fail json");
    assert_eq!(fail_json["ok"], false);
    assert_eq!(fail_json["gate"]["passed"], false);

    // `--no-assert` bypasses built-in gate assertions and returns exit code 0.
    let bypass_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "openapi-breaking-gate",
            "--dir",
            root.to_str().unwrap(),
            "-f",
            base_yaml.to_str().unwrap(),
            "--right-file",
            breaking_yaml.to_str().unwrap(),
            "--no-assert",
            "--output",
            "json",
        ])
        .output()
        .expect("run openapi-breaking-gate --no-assert");
    assert_eq!(bypass_out.status.code(), Some(0));
    let bypass_json: Value = serde_json::from_slice(&bypass_out.stdout).expect("parse bypass json");
    assert_eq!(bypass_json["ok"], true);
    assert!(bypass_json.get("gate").is_none());
}

#[test]
fn cli_v3_recipes_run_secret_leak_gate_and_pipe_inline_assert() {
    let root = repo_root();

    // Clean input passes secret-leak-gate with exit code 0.
    let clean_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "secret-leak-gate",
            "--dir",
            root.to_str().unwrap(),
            "--output",
            "json",
            "APP_ENV=development\nPORT=3000\n",
        ])
        .output()
        .expect("run secret-leak-gate clean");
    assert_eq!(
        clean_out.status.code(),
        Some(0),
        "clean stderr: {}",
        String::from_utf8_lossy(&clean_out.stderr)
    );
    let clean_json: Value = serde_json::from_slice(&clean_out.stdout).expect("parse clean json");
    assert_eq!(clean_json["ok"], true);
    assert_eq!(clean_json["gate"]["passed"], true);

    // Synthetic AWS key fails secret-leak-gate with exit code 3.
    let secret = concat!("AKIA", "IOSFODNN7EXAMPLE");
    let leak_input = format!("AWS_ACCESS_KEY_ID={secret}\n");
    let leak_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "secret-leak-gate",
            "--dir",
            root.to_str().unwrap(),
            "--output",
            "json",
            &leak_input,
        ])
        .output()
        .expect("run secret-leak-gate leaked");
    assert_eq!(leak_out.status.code(), Some(3));
    let leak_json: Value = serde_json::from_slice(&leak_out.stdout).expect("parse leak json");
    assert_eq!(leak_json["ok"], false);
    assert_eq!(leak_json["gate"]["passed"], false);

    // `ferkit pipe --assert` returns exit code 3 on failing assertion.
    let pipe_fail = ferkit_bin()
        .args([
            "pipe",
            "json-format",
            r#"{"errors":2}"#,
            "--assert",
            "no-errors:.errors == 0",
            "--output",
            "json",
        ])
        .output()
        .expect("run pipe --assert");
    assert_eq!(pipe_fail.status.code(), Some(3));
    let pipe_json: Value = serde_json::from_slice(&pipe_fail.stdout).expect("parse pipe json");
    assert_eq!(pipe_json["ok"], false);
    assert_eq!(pipe_json["gate"]["passed"], false);
}

#[test]
fn cli_v3_open_dry_run_outputs_planned_gui_args_json() {
    let tmp = tempfile::tempdir().expect("create open tempdir");
    let file_a = tmp.path().join("a.yaml");
    let file_b = tmp.path().join("b.yaml");
    fs::write(&file_a, "openapi: 3.0.3\n").expect("write a.yaml");
    fs::write(&file_b, "openapi: 3.0.3\n").expect("write b.yaml");

    let out = ferkit_bin()
        .args([
            "open",
            "openapi-diff",
            "-f",
            file_a.to_str().unwrap(),
            "--right-file",
            file_b.to_str().unwrap(),
            "--dry-run",
            "--output",
            "json",
        ])
        .output()
        .expect("run ferkit open --dry-run");
    assert!(
        out.status.success(),
        "ferkit open --dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let payload: Value = serde_json::from_slice(&out.stdout).expect("parse open json");
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["dry_run"], true);
    let args: Vec<&str> = payload["args"]
        .as_array()
        .expect("args array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(args.contains(&"--tool"));
    assert!(args.contains(&"openapi-diff"));
    assert!(args.contains(&"-f"));
    assert!(args.contains(&file_a.to_str().unwrap()));
    assert!(args.contains(&"--right-file"));
    assert!(args.contains(&file_b.to_str().unwrap()));
}
