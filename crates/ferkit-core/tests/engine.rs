//! Integration tests for `ferkit-core` engine primitives:
//! `ToolRegistry`, `ToolOptions` strict JSON validation, `SmartDetector`, `Pipeline`, and `CancellationToken`.

use std::collections::HashSet;
use std::fs;

use ferkit_core::{
    discover_project_recipes, CancellationToken, OptionSpec, Pipeline, SmartDetector, StepCapture,
    ToolCategory, ToolInput, ToolOptions, ToolRegistry,
};
use serde_json::json;

#[test]
fn registry_contains_unique_tools_across_all_categories() {
    let reg = ToolRegistry::with_builtin_tools();
    assert_eq!(reg.list().len(), ferkit_core::FULL_TOOL_COUNT);

    let mut ids = HashSet::new();
    let mut alias_set = HashSet::new();
    for tool in reg.list() {
        assert!(
            ids.insert(tool.id()),
            "duplicate canonical tool id: {}",
            tool.id()
        );
        assert!(reg.get(tool.id()).is_some());
        for &alias in tool.aliases() {
            assert!(
                !ids.contains(alias),
                "alias `{alias}` collides with canonical id"
            );
            assert!(
                alias_set.insert(alias),
                "duplicate alias `{alias}` on tool `{}`",
                tool.id()
            );
            assert_eq!(reg.get(alias).map(|t| t.id()), Some(tool.id()));
        }
        if let Some(inv) = tool.inverse_tool_id() {
            let inv_tool = reg
                .get(inv)
                .unwrap_or_else(|| panic!("inverse tool `{inv}` of `{}` not found", tool.id()));
            assert_eq!(
                inv_tool.inverse_tool_id(),
                Some(tool.id()),
                "inverse_tool_id must be symmetric between `{}` and `{inv}`",
                tool.id()
            );
        }
    }

    // Two-pane tools must be accurately declared.
    let two_pane: HashSet<&str> = reg
        .list()
        .iter()
        .filter(|t| t.is_two_pane())
        .map(|t| t.id())
        .collect();
    assert_eq!(
        two_pane,
        HashSet::from([
            "text-diff",
            "json-diff",
            "json-patch-apply",
            "list-compare",
            "json-schema-validate",
            "text-similarity",
            "text-template",
            "yaml-diff",
            "code-diff",
            "openapi-diff",
            "csv-diff",
            "image-diff",
            "image-watermark",
            "directory-diff",
            "package-diff",
            "csv-join",
            "file-compare",
            "sql-bind",
            "env-diff",
        ])
    );

    // All categories in ToolCategory::ALL must be populated and round-trip via from_slug.
    let grouped = reg.by_category();
    assert_eq!(grouped.len(), ToolCategory::ALL.len());
    for cat in ToolCategory::ALL {
        assert_eq!(ToolCategory::from_slug(cat.slug()), Some(cat));
        assert!(
            grouped.get(&cat).is_some_and(|v| !v.is_empty()),
            "category {} should have at least one tool",
            cat.slug()
        );
    }
    assert_eq!(ToolCategory::from_slug("nonexistent"), None);
}

#[test]
fn registry_try_register_rejects_collisions_and_register_replaces_in_place() {
    let mut reg = ToolRegistry::new();
    reg.try_register(ferkit_core::tools::json_data::JsonFormatTool)
        .expect("first registration succeeds");
    assert_eq!(reg.list().len(), 1);

    // Duplicate ID must fail with try_register
    let err = reg
        .try_register(ferkit_core::tools::json_data::JsonFormatTool)
        .expect_err("duplicate registration must fail");
    assert!(err.to_string().contains("duplicate"));

    // register() replaces in-place without adding a ghost duplicate
    reg.register(ferkit_core::tools::json_data::JsonFormatTool);
    assert_eq!(reg.list().len(), 1);
}

#[test]
fn schema_from_json_object_enforces_types_ranges_choices_and_unknown_keys() {
    let specs = vec![
        OptionSpec::bool_opt("pretty", "Pretty", "Pretty print", true),
        OptionSpec::int_opt("indent", "Indent", "Spaces", 2, Some(0), Some(8)),
        OptionSpec::select_opt("mode", "Mode", "Output mode", vec!["a", "b"], "a"),
        OptionSpec::text_opt("prefix", "Prefix", "Optional prefix", ""),
    ];

    // Valid object with defaults filled (reserved keys ignored)
    let ok = ToolOptions::from_json_object(
        &specs,
        json!({"input": "ignored", "indent": 4, "mode": "b"})
            .as_object()
            .unwrap(),
        &["input"],
    )
    .expect("valid JSON options");
    assert!(ok.get_bool("pretty", false));
    assert_eq!(ok.get_i64("indent", 0), 4);
    assert_eq!(ok.get_str("mode", ""), "b");

    // Out-of-range integer rejected
    assert!(
        ToolOptions::from_json_object(&specs, json!({"indent": 99}).as_object().unwrap(), &[])
            .is_err()
    );

    // Wrong JSON type rejected (string for bool, float for int)
    assert!(ToolOptions::from_json_object(
        &specs,
        json!({"pretty": "true"}).as_object().unwrap(),
        &[]
    )
    .is_err());
    assert!(ToolOptions::from_json_object(
        &specs,
        json!({"indent": 2.5}).as_object().unwrap(),
        &[]
    )
    .is_err());

    // Invalid choice rejected
    assert!(
        ToolOptions::from_json_object(&specs, json!({"mode": "z"}).as_object().unwrap(), &[])
            .is_err()
    );

    // Unknown key rejected
    assert!(
        ToolOptions::from_json_object(&specs, json!({"bogus": 1}).as_object().unwrap(), &[])
            .is_err()
    );
}

#[test]
fn smart_detector_recognizes_formats_without_false_positives() {
    let reg = ToolRegistry::with_builtin_tools();

    let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjMifQ.signature_here";
    assert_eq!(
        SmartDetector::detect_best(&reg, jwt).map(|m| m.tool_id),
        Some("jwt-decode")
    );

    let gzip_b64 =
        "H4sIAGO/I2sAA6tWSi1LzStRslJKzkhNzs4vLVHSUSpOyQYKpKUWZWeCuPlAXklRaWotANzOqIotAAAA";
    assert_eq!(
        SmartDetector::detect_best(&reg, gzip_b64).map(|m| m.tool_id),
        Some("gzip-decompress")
    );

    let curl = "curl -X POST https://api.example.com/v1 -H 'Accept: application/json'";
    assert_eq!(
        SmartDetector::detect_best(&reg, curl).map(|m| m.tool_id),
        Some("curl-parse")
    );

    let json_text = r#"{"hello":"world","count":42}"#;
    assert_eq!(
        SmartDetector::detect_best(&reg, json_text).map(|m| m.tool_id),
        Some("json-format")
    );

    // Plain prose with a colon should NOT trigger JSON or YAML false positives.
    let plain = "Note: remember to review the pull request tomorrow morning.";
    let best = SmartDetector::detect_best(&reg, plain);
    assert!(
        best.as_ref()
            .is_none_or(|m| m.tool_id != "json-format" && m.tool_id != "data-convert"),
        "unexpected false positive detection for plain prose: {best:?}"
    );
}

#[test]
fn pipeline_executes_roundtrips_traces_and_propagates_cancellation() {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    let recipe = "url-decode | base64-decode | json-format indent=2 sort_keys=true";
    let pipeline = Pipeline::parse(recipe).expect("parse pipeline");
    assert_eq!(pipeline.steps().len(), 3);
    assert!(pipeline.to_recipe_string().contains("sort_keys=true"));

    let input = ToolInput::from_text("eyJiIjoxLCJhIjoyfQ%3D%3D");
    let report = pipeline
        .execute_with_trace(&reg, &input, &cancel, StepCapture::Capture)
        .expect("pipeline succeeds");
    assert_eq!(report.steps.len(), 3);
    assert!(!report.steps[0].output_text.is_empty());
    assert!(report.final_output.text.contains("\"a\": 2"));
    assert!(
        report.final_output.text.find("\"a\"").unwrap()
            < report.final_output.text.find("\"b\"").unwrap()
    );

    // Without intermediate output capture, output_text in traces is omitted while output_bytes is recorded.
    let light = pipeline
        .execute_with_trace(&reg, &input, &cancel, StepCapture::Skip)
        .expect("light pipeline succeeds");
    assert!(light.steps[0].output_text.is_empty());
    assert!(light.steps[0].output_bytes > 0);

    // Existing library callers can still pass a boolean to both entry points.
    let traced = pipeline
        .execute_with_trace(&reg, &input, &cancel, true)
        .unwrap();
    assert_eq!(traced.steps[0].output_text, report.steps[0].output_text);
    let mut progress = Vec::new();
    let skipped = pipeline
        .execute_with_progress(&reg, &input, &cancel, false, |step| progress.push(step))
        .unwrap();
    assert_eq!(progress, [1, 2, 3]);
    assert!(skipped.steps.iter().all(|step| step.output_text.is_empty()));
    assert_eq!(skipped.final_output.text, report.final_output.text);

    // Pre-cancelled token propagates ToolError::Cancelled (is_cancelled() == true).
    cancel.cancel();
    let err = pipeline
        .execute(&reg, &input, &cancel)
        .expect_err("cancelled pipeline must fail");
    assert!(err.is_cancelled());
}

#[test]
fn discover_project_recipes_parses_formats_strips_secrets_and_skips_invalid_files() {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let root = std::env::temp_dir().join(format!(
        "ferkit-project-recipes-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let recipes_dir = root.join(".ferkit").join("recipes");
    fs::create_dir_all(&recipes_dir).expect("create recipes dir");

    // Format A: steps + step_args (shorter step_args padded with "")
    fs::write(
        recipes_dir.join("01-format-a.json"),
        r#"{"name": "Decode & Pretty", "steps": ["url-decode", "json-format"], "step_args": ["", "indent=2 sort_keys=true"]}"#,
    )
    .expect("write format A recipe");

    // Format B: single-line pipe recipe without name (falls back to file stem)
    fs::write(
        recipes_dir.join("02-format-b.json"),
        r#"{"recipe": "url-decode | json-format indent=2"}"#,
    )
    .expect("write format B recipe");

    // Secret stripping: webhook-verify `secret` and aes-gcm `key` must be stripped
    fs::write(
        recipes_dir.join("03-secret-strip.json"),
        r#"{"name": "Webhook Check", "steps": ["webhook-verify", "aes-gcm"], "step_args": ["provider=stripe mode=sign secret=whsec_super_secret_123", "cipher=aes-256-gcm key=my-top-secret-passphrase encoding=base64"]}"#,
    )
    .expect("write secret recipe");

    // Unknown tool: skipped safely
    fs::write(
        recipes_dir.join("04-unknown-tool.json"),
        r#"{"name": "Bad Tool", "steps": ["url-decode", "no-such-tool"]}"#,
    )
    .expect("write unknown tool recipe");

    // Malformed JSON: skipped safely
    fs::write(recipes_dir.join("05-malformed.json"), "{not valid json")
        .expect("write malformed recipe");

    // Oversized file (> 256 KiB): skipped safely
    let padding = " ".repeat(256 * 1024 + 64);
    fs::write(
        recipes_dir.join("06-oversized.json"),
        format!(r#"{{"name": "Too Big", "recipe": "url-decode"{padding}}}"#),
    )
    .expect("write oversized recipe");

    // Non-JSON file: ignored
    fs::write(recipes_dir.join("README.txt"), "ignored").expect("write non-json file");

    let discovered = discover_project_recipes(&root, &reg);
    let _ = fs::remove_dir_all(&root);

    assert_eq!(discovered.len(), 3);

    // Verify Format A
    let r_a = &discovered[0];
    assert_eq!(r_a.name, "Decode & Pretty");
    assert_eq!(r_a.steps, vec!["url-decode", "json-format"]);
    assert_eq!(r_a.step_args, vec!["", "indent=2 sort_keys=true"]);
    assert_eq!(
        r_a.recipe_expr,
        "url-decode | json-format indent=2 sort_keys=true"
    );
    let pipe_a = Pipeline::parse(&r_a.recipe_expr).expect("parse format A recipe_expr");
    let out_a = pipe_a
        .execute(
            &reg,
            &ToolInput::from_text("%7B%22b%22%3A1%2C%22a%22%3A2%7D"),
            &cancel,
        )
        .expect("execute format A");
    assert!(out_a.final_output.text.contains("\"a\": 2"));

    // Verify Format B (fallback name = file stem)
    let r_b = &discovered[1];
    assert_eq!(r_b.name, "02-format-b");
    assert_eq!(r_b.steps, vec!["url-decode", "json-format"]);
    assert_eq!(r_b.step_args, vec!["", "indent=2"]);
    assert_eq!(r_b.recipe_expr, "url-decode | json-format indent=2");
    let pipe_b = Pipeline::parse(&r_b.recipe_expr).expect("parse format B recipe_expr");
    let out_b = pipe_b
        .execute(
            &reg,
            &ToolInput::from_text("%7B%22ok%22%3Atrue%7D"),
            &cancel,
        )
        .expect("execute format B");
    assert!(out_b.final_output.text.contains("\"ok\": true"));

    // Verify secret stripping
    let r_s = &discovered[2];
    assert_eq!(r_s.name, "Webhook Check");
    assert_eq!(r_s.steps, vec!["webhook-verify", "aes-gcm"]);
    assert_eq!(r_s.step_args[0], "provider=stripe mode=sign");
    assert_eq!(r_s.step_args[1], "cipher=aes-256-gcm encoding=base64");
    assert!(!r_s.recipe_expr.contains("whsec_super_secret_123"));
    assert!(!r_s.recipe_expr.contains("my-top-secret-passphrase"));
    assert!(!r_s.recipe_expr.contains("secret="));
    assert!(!r_s.recipe_expr.contains("key="));
    assert_eq!(
        r_s.recipe_expr,
        "webhook-verify provider=stripe mode=sign | aes-gcm cipher=aes-256-gcm encoding=base64"
    );
}
