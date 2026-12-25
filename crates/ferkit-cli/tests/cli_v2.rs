//! End-to-end CLI v2 integration tests covering multi-file/directory inputs,
//! binary-aware smart detection, two-pane pipelines, recipe option overrides,
//! descriptor metadata, and MCP v2 client config flags.

use std::fs;
use std::process::Command;

use base64::Engine as _;
use serde_json::{json, Value};

fn ferkit_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferkit"))
}

fn sample_pdf_bytes() -> Vec<u8> {
    let reg = ferkit_core::ToolRegistry::with_builtin_tools();
    let sample = reg
        .get("pdf-inspect")
        .expect("pdf-inspect tool registered")
        .sample_input()
        .expect("pdf-inspect provides sample PDF");
    let (_, b64) = sample
        .left
        .split_once("base64,")
        .expect("sample PDF is a base64 data URI");
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .expect("valid base64 PDF sample")
}

#[test]
fn cli_v2_run_pdf_merge_multi_file_and_rejects_invalid_combinations() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let pdf_bytes = sample_pdf_bytes();
    let pdf_a = dir.path().join("a.pdf");
    let pdf_b = dir.path().join("b.pdf");
    let merged = dir.path().join("merged.pdf");
    fs::write(&pdf_a, &pdf_bytes).expect("write a.pdf");
    fs::write(&pdf_b, &pdf_bytes).expect("write b.pdf");

    let merge_out = ferkit_bin()
        .args([
            "run",
            "pdf-merge",
            "-f",
            pdf_a.to_str().unwrap(),
            "-f",
            pdf_b.to_str().unwrap(),
            "-O",
            merged.to_str().unwrap(),
        ])
        .output()
        .expect("run pdf-merge");
    assert!(
        merge_out.status.success(),
        "pdf-merge failed: {}",
        String::from_utf8_lossy(&merge_out.stderr)
    );

    let merged_bytes = fs::read(&merged).expect("read merged.pdf");
    assert!(
        merged_bytes.starts_with(b"%PDF-"),
        "expected merged PDF magic header"
    );

    // Inspect the merged PDF to confirm both inputs were combined.
    let inspect_single = ferkit_bin()
        .args([
            "run",
            "pdf-inspect",
            "-f",
            pdf_a.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("inspect a.pdf");
    assert!(inspect_single.status.success());
    let single_json: Value = serde_json::from_slice(&inspect_single.stdout).unwrap();
    let single_pages = single_json["data"]["page_count"].as_u64().unwrap();

    let inspect_merged = ferkit_bin()
        .args([
            "run",
            "pdf-inspect",
            "-f",
            merged.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("inspect merged.pdf");
    assert!(inspect_merged.status.success());
    let merged_json: Value = serde_json::from_slice(&inspect_merged.stdout).unwrap();
    assert_eq!(
        merged_json["data"]["page_count"].as_u64().unwrap(),
        single_pages * 2
    );

    // Combining multiple `--file` flags with `--right` must fail cleanly.
    let bad_combo = ferkit_bin()
        .args([
            "run",
            "text-diff",
            "-f",
            pdf_a.to_str().unwrap(),
            "-f",
            pdf_b.to_str().unwrap(),
            "--right",
            "extra",
        ])
        .output()
        .expect("run conflicting multi-file + right");
    assert!(!bad_combo.status.success());
    assert!(String::from_utf8_lossy(&bad_combo.stderr)
        .contains("cannot combine multiple --file flags with --right/--right-file"));
}

#[test]
fn cli_v2_run_duplicate_files_directory_input() {
    let dir = tempfile::tempdir().expect("create tempdir");
    fs::write(dir.path().join("a.txt"), b"Hello FerKit").expect("write a.txt");
    fs::create_dir_all(dir.path().join("nested")).expect("create nested dir");
    fs::write(dir.path().join("nested/b.txt"), b"Hello FerKit").expect("write b.txt");
    fs::write(dir.path().join("unique.txt"), b"different").expect("write unique.txt");

    let out = ferkit_bin()
        .args([
            "run",
            "duplicate-files",
            "-f",
            dir.path().to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("run duplicate-files");
    assert!(
        out.status.success(),
        "duplicate-files failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["tool"], "duplicate-files");
    assert_eq!(payload["data"]["group_count"], 1);
    assert_eq!(payload["data"]["reclaimable_bytes"], 12);
}

#[test]
fn cli_v2_detect_binary_files_png_and_pdf_with_apply() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let png_path = dir.path().join("qr.png");
    let pdf_path = dir.path().join("sample.pdf");

    // Generate a real PNG via qr-generate.
    let qr = ferkit_bin()
        .args([
            "run",
            "qr-generate",
            "https://ferkit.dev",
            "-o",
            "render=png-data-uri",
            "-O",
            png_path.to_str().unwrap(),
        ])
        .output()
        .expect("generate qr.png");
    assert!(qr.status.success());

    // Detect PNG file without UTF-8 errors.
    let detect_png = ferkit_bin()
        .args([
            "detect",
            "--file",
            png_path.to_str().unwrap(),
            "--output",
            "json",
        ])
        .output()
        .expect("detect png");
    assert!(
        detect_png.status.success(),
        "detect png stderr: {}",
        String::from_utf8_lossy(&detect_png.stderr)
    );
    let png_json: Value = serde_json::from_slice(&detect_png.stdout).unwrap();
    assert_eq!(png_json["ok"], true);
    assert_eq!(png_json["data"][0]["tool_id"], "image-inspect");

    // Detect PDF file and run `--apply` directly on the binary file.
    fs::write(&pdf_path, sample_pdf_bytes()).expect("write sample.pdf");
    let apply_pdf = ferkit_bin()
        .args([
            "detect",
            "--file",
            pdf_path.to_str().unwrap(),
            "--apply",
            "--output",
            "json",
        ])
        .output()
        .expect("detect --apply pdf");
    assert!(
        apply_pdf.status.success(),
        "detect --apply pdf stderr: {}",
        String::from_utf8_lossy(&apply_pdf.stderr)
    );
    let pdf_json: Value = serde_json::from_slice(&apply_pdf.stdout).unwrap();
    assert_eq!(pdf_json["ok"], true);
    assert_eq!(pdf_json["tool"], "pdf-inspect");
    assert_eq!(pdf_json["meta"]["detected_type"], "pdf-inspect");
    assert!(pdf_json["data"]["page_count"].as_u64().unwrap() >= 1);
}

#[test]
fn cli_v2_recipes_run_supports_opt_and_opt_env_overrides() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let recipes_dir = dir.path().join(".ferkit").join("recipes");
    fs::create_dir_all(&recipes_dir).expect("create .ferkit/recipes");

    // Recipe 1: jwt-sign with step-indexed secret override (`-o 1.secret=...`)
    fs::write(
        recipes_dir.join("sign-token.json"),
        json!({
            "name": "sign-token",
            "steps": ["jwt-sign"],
            "step_args": ["algorithm=HS256 expires_in_secs=0"]
        })
        .to_string(),
    )
    .expect("write sign-token.json");

    let sign_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "sign-token",
            "--dir",
            dir.path().to_str().unwrap(),
            "-o",
            "1.secret=ferkit-cli-override-secret",
            r#"{"sub":"alice"}"#,
            "--output",
            "json",
        ])
        .output()
        .expect("run sign-token recipe");
    assert!(
        sign_out.status.success(),
        "sign-token stderr: {}",
        String::from_utf8_lossy(&sign_out.stderr)
    );
    let sign_json: Value = serde_json::from_slice(&sign_out.stdout).unwrap();
    assert_eq!(sign_json["ok"], true);
    assert_eq!(sign_json["data"]["algorithm"], "HS256");
    assert_eq!(sign_json["data"]["claims"]["sub"], "alice");

    // Recipe 2: hash HMAC with `--opt-env hmac_key=TEST_FERKIT_SECRET`
    fs::write(
        recipes_dir.join("hmac-sha256.json"),
        json!({
            "name": "hmac-sha256",
            "steps": ["hash"],
            "step_args": ["algorithm=sha256"]
        })
        .to_string(),
    )
    .expect("write hmac-sha256.json");

    let env_secret = "ferkit-env-secret-value";
    let hmac_out = ferkit_bin()
        .env("TEST_FERKIT_SECRET", env_secret)
        .args([
            "recipes",
            "run",
            "hmac-sha256",
            "--dir",
            dir.path().to_str().unwrap(),
            "--opt-env",
            "hmac_key=TEST_FERKIT_SECRET",
            "hello-world",
            "--output",
            "json",
        ])
        .output()
        .expect("run hmac-sha256 recipe");
    assert!(
        hmac_out.status.success(),
        "hmac-sha256 stderr: {}",
        String::from_utf8_lossy(&hmac_out.stderr)
    );
    let hmac_json: Value = serde_json::from_slice(&hmac_out.stdout).unwrap();
    assert_eq!(hmac_json["ok"], true);
    assert_eq!(hmac_json["data"]["mode"], "hmac");

    let direct_out = ferkit_bin()
        .args([
            "run",
            "hash",
            "hello-world",
            "-o",
            "algorithm=sha256",
            "-o",
            &format!("hmac_key={env_secret}"),
            "--output",
            "json",
        ])
        .output()
        .expect("run direct hash hmac");
    assert!(direct_out.status.success());
    let direct_json: Value = serde_json::from_slice(&direct_out.stdout).unwrap();
    assert_eq!(hmac_json["data"]["digest"], direct_json["data"]["digest"]);
}

#[test]
fn cli_v2_pipe_supports_two_pane_first_step_with_right() {
    let out = ferkit_bin()
        .args([
            "pipe",
            "json-diff format=json-patch | json-format",
            r#"{"a":1}"#,
            "--right",
            r#"{"a":2}"#,
            "--output",
            "json",
        ])
        .output()
        .expect("run two-pane pipe");
    assert!(
        out.status.success(),
        "two-pane pipe stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["meta"]["steps"].as_array().unwrap().len(), 2);
    let ops = payload["data"].as_array().unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["op"], "replace");
    assert_eq!(ops[0]["path"], "/a");
    assert_eq!(ops[0]["value"], 2);
}

#[test]
fn cli_v2_describe_includes_new_descriptor_capability_fields() {
    let out = ferkit_bin()
        .arg("--describe")
        .output()
        .expect("run --describe");
    assert!(out.status.success());

    let descriptors: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!descriptors.is_empty());

    for desc in &descriptors {
        assert!(
            desc["accepts_binary_input"].is_boolean(),
            "missing accepts_binary_input on {}",
            desc["id"]
        );
        assert!(
            desc["accepts_directory"].is_boolean(),
            "missing accepts_directory on {}",
            desc["id"]
        );
        assert!(
            desc["accepts_multi_file_manifest"].is_boolean(),
            "missing accepts_multi_file_manifest on {}",
            desc["id"]
        );
        assert!(
            desc["supports_streaming_stdin"].is_boolean(),
            "missing supports_streaming_stdin on {}",
            desc["id"]
        );
    }

    let hash_desc = descriptors
        .iter()
        .find(|d| d["id"] == "hash")
        .expect("hash descriptor");
    assert_eq!(hash_desc["accepts_binary_input"], true);
    assert_eq!(hash_desc["supports_streaming_stdin"], true);

    let merge_desc = descriptors
        .iter()
        .find(|d| d["id"] == "pdf-merge")
        .expect("pdf-merge descriptor");
    assert_eq!(merge_desc["accepts_multi_file_manifest"], true);

    let dup_desc = descriptors
        .iter()
        .find(|d| d["id"] == "duplicate-files")
        .expect("duplicate-files descriptor");
    assert_eq!(dup_desc["accepts_directory"], true);
}

#[test]
fn cli_v2_mcp_print_config_embeds_allow_dir_and_router_mode() {
    let out = ferkit_bin()
        .args([
            "mcp",
            "print-config",
            "--client",
            "cursor",
            "--allow-dir",
            "/tmp",
            "--mode",
            "router",
        ])
        .output()
        .expect("run mcp print-config");
    assert!(
        out.status.success(),
        "mcp print-config stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let cfg: Value = serde_json::from_slice(&out.stdout).unwrap();
    let args = cfg["mcpServers"]["ferkit"]["args"]
        .as_array()
        .expect("args array");
    let arg_strs: Vec<&str> = args.iter().filter_map(Value::as_str).collect();
    assert!(
        arg_strs.contains(&"--mode") && arg_strs.contains(&"router"),
        "expected --mode router in {arg_strs:?}"
    );
    assert!(
        arg_strs.contains(&"--allow-dir") && arg_strs.contains(&"/tmp"),
        "expected --allow-dir /tmp in {arg_strs:?}"
    );
}
