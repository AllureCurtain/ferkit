//! End-to-end CLI v3 integration tests.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn ferkit_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferkit"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn run_with_stdin(args: &[&str], stdin_payload: &str) -> std::process::Output {
    let mut child = ferkit_bin()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn ferkit");
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_payload.as_bytes())
            .expect("write stdin payload");
    }
    child.wait_with_output().expect("wait for ferkit")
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

#[test]
fn cli_v3_airlock_seal_edit_unseal_inspect_purge_roundtrip() {
    let work_dir = tempfile::tempdir().expect("create work tempdir");
    let airlock_dir = tempfile::tempdir().expect("create airlock tempdir");

    let secret = concat!("ghp_", "1234567890abcdefghijklmnopqrstuvwxyz");
    let env_file = work_dir.path().join("app.env");
    fs::write(
        &env_file,
        format!("APP_NAME=ferkit-demo\nGITHUB_TOKEN={secret}\nPORT=8080\n"),
    )
    .expect("write app.env");

    // 1. Seal the file and confirm the raw secret is completely replaced by `__FK_*__`.
    let seal_out = ferkit_bin()
        .env("FERKIT_AIRLOCK_DIR", airlock_dir.path())
        .args([
            "airlock",
            "seal",
            "-f",
            env_file.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("run airlock seal");
    assert!(
        seal_out.status.success(),
        "airlock seal failed: {}",
        String::from_utf8_lossy(&seal_out.stderr)
    );
    let seal_raw = String::from_utf8_lossy(&seal_out.stdout);
    assert!(
        !seal_raw.contains(secret),
        "sealed output must never contain raw secret"
    );
    let seal_json: Value = serde_json::from_str(&seal_raw).expect("parse seal json");
    assert_eq!(seal_json["ok"], true);
    let session_id = seal_json["session_id"]
        .as_str()
        .expect("session_id string")
        .to_owned();
    let sealed_text = seal_json["sealed_text"]
        .as_str()
        .expect("sealed_text string");
    assert!(
        sealed_text.contains("__FK_"),
        "expected __FK_*__ token in sealed text: {sealed_text}"
    );
    assert!(!sealed_text.contains(secret));

    // 2. Simulate an AI editing a non-secret line and unseal back to the original secret.
    let edited_text = sealed_text.replace("PORT=8080", "PORT=9090");
    let edited_file = work_dir.path().join("app.edited.env");
    fs::write(&edited_file, &edited_text).expect("write edited file");

    let unseal_out = ferkit_bin()
        .env("FERKIT_AIRLOCK_DIR", airlock_dir.path())
        .args([
            "airlock",
            "unseal",
            "-f",
            edited_file.to_str().unwrap(),
            "--session",
            &session_id,
            "--output",
            "json",
        ])
        .output()
        .expect("run airlock unseal");
    assert!(
        unseal_out.status.success(),
        "airlock unseal failed: {}",
        String::from_utf8_lossy(&unseal_out.stderr)
    );
    let unseal_json: Value = serde_json::from_slice(&unseal_out.stdout).expect("parse unseal json");
    assert_eq!(unseal_json["ok"], true);
    assert_eq!(unseal_json["restored_count"], 1);
    assert_eq!(
        unseal_json["unresolved_tokens"].as_array().unwrap().len(),
        0
    );
    let unsealed_text = unseal_json["unsealed_text"]
        .as_str()
        .expect("unsealed_text string");
    assert!(unsealed_text.contains(&format!("GITHUB_TOKEN={secret}")));
    assert!(unsealed_text.contains("PORT=9090"));

    // 3. Inspect metadata and verify raw secret is never printed.
    let inspect_out = ferkit_bin()
        .env("FERKIT_AIRLOCK_DIR", airlock_dir.path())
        .args([
            "airlock",
            "inspect",
            "--session",
            &session_id,
            "--output",
            "json",
        ])
        .output()
        .expect("run airlock inspect");
    assert!(
        inspect_out.status.success(),
        "airlock inspect failed: {}",
        String::from_utf8_lossy(&inspect_out.stderr)
    );
    let inspect_raw = String::from_utf8_lossy(&inspect_out.stdout);
    assert!(
        !inspect_raw.contains(secret),
        "inspect output must never echo raw secret"
    );
    let inspect_json: Value = serde_json::from_str(&inspect_raw).expect("parse inspect json");
    assert_eq!(inspect_json["ok"], true);
    assert_eq!(inspect_json["unique_secrets"], 1);
    assert_eq!(inspect_json["tokens"].as_array().unwrap().len(), 1);

    // 4. Purge the session and verify it can no longer be inspected.
    let purge_out = ferkit_bin()
        .env("FERKIT_AIRLOCK_DIR", airlock_dir.path())
        .args([
            "airlock",
            "purge",
            "--session",
            &session_id,
            "--output",
            "json",
        ])
        .output()
        .expect("run airlock purge");
    assert!(
        purge_out.status.success(),
        "airlock purge failed: {}",
        String::from_utf8_lossy(&purge_out.stderr)
    );
    let purge_json: Value = serde_json::from_slice(&purge_out.stdout).expect("parse purge json");
    assert_eq!(purge_json["ok"], true);
    assert!(purge_json["removed_files"].as_u64().unwrap() >= 1);

    let after_purge = ferkit_bin()
        .env("FERKIT_AIRLOCK_DIR", airlock_dir.path())
        .args(["airlock", "inspect", "--session", &session_id])
        .output()
        .expect("inspect purged session");
    assert!(!after_purge.status.success());
}

#[test]
fn cli_v3_scan_sarif_exits_3_and_never_echoes_raw_secret() {
    let tmp = tempfile::tempdir().expect("create scan tempdir");
    let secret = concat!("ghp_", "1234567890abcdefghijklmnopqrstuvwxyz");
    fs::write(
        tmp.path().join("deploy.env"),
        format!("GITHUB_TOKEN={secret}\n"),
    )
    .expect("write deploy.env");

    let out = ferkit_bin()
        .args(["scan", tmp.path().to_str().unwrap(), "--format", "sarif"])
        .output()
        .expect("run ferkit scan --format sarif");
    assert_eq!(out.status.code(), Some(3));

    let raw = String::from_utf8_lossy(&out.stdout);
    assert!(
        !raw.contains(secret),
        "SARIF report must never contain raw secret"
    );

    let sarif: Value = serde_json::from_str(&raw).expect("valid SARIF JSON");
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "FerKit");
    let results = sarif["runs"][0]["results"]
        .as_array()
        .expect("SARIF results array");
    assert!(!results.is_empty());
    assert_eq!(results[0]["ruleId"], "github-token");
}

#[test]
fn cli_v3_hook_check_tool_use_check_prompt_and_install_dry_run() {
    // 1. PreToolUse denies direct access to `.env`.
    let tool_payload = json!({
        "tool_name": "Read",
        "tool_input": { "file_path": "/workspace/.env" }
    })
    .to_string();
    let tool_out = run_with_stdin(&["hook", "check-tool-use"], &tool_payload);
    assert_eq!(tool_out.status.code(), Some(0));
    let tool_json: Value = serde_json::from_slice(&tool_out.stdout).expect("parse hook output");
    assert_eq!(
        tool_json["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );

    // 2. UserPromptSubmit blocks synthetic secret without echoing it.
    let secret = concat!("AKIA", "IOSFODNN7EXAMPLE");
    let prompt_payload = json!({
        "prompt": format!("Can you inspect why {secret} fails auth?")
    })
    .to_string();
    let prompt_out = run_with_stdin(&["hook", "check-prompt"], &prompt_payload);
    assert_eq!(prompt_out.status.code(), Some(0));
    let prompt_raw = String::from_utf8_lossy(&prompt_out.stdout);
    assert!(
        !prompt_raw.contains(secret),
        "check-prompt must never echo raw secret"
    );
    let prompt_json: Value = serde_json::from_str(&prompt_raw).expect("parse prompt hook output");
    assert_eq!(prompt_json["decision"], "block");

    // 3. `hook install --dry-run` writes zero files.
    let tmp = tempfile::tempdir().expect("create hook tempdir");
    let install_out = ferkit_bin()
        .args([
            "hook",
            "install",
            "--client",
            "claude-code",
            "--dir",
            tmp.path().to_str().unwrap(),
            "--dry-run",
            "--output",
            "json",
        ])
        .output()
        .expect("run hook install --dry-run");
    assert!(
        install_out.status.success(),
        "hook install --dry-run failed: {}",
        String::from_utf8_lossy(&install_out.stderr)
    );
    let install_json: Value =
        serde_json::from_slice(&install_out.stdout).expect("parse install json");
    assert_eq!(install_json["ok"], true);
    assert_eq!(install_json["dry_run"], true);
    assert!(!tmp.path().join(".claude/settings.local.json").exists());
}
