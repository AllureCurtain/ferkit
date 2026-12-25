use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ferkit_core::pipeline::{
    discover_project_recipes, evaluate_assertions, parse_inline_assertion, Pipeline,
    RecipeAssertion,
};
use ferkit_core::{CancellationToken, ToolError, ToolInput, ToolOutput, ToolRegistry};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ferkit-recipe-gates-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(dir.join(".ferkit/recipes")).expect("create temp recipes dir");
    dir
}

#[test]
fn discovers_all_nine_v2_project_recipes_with_rich_metadata() {
    let registry = ToolRegistry::with_builtin_tools();
    let recipes = discover_project_recipes(&repo_root(), &registry);
    assert_eq!(
        recipes.len(),
        9,
        "expected 9 bundled .ferkit/recipes/*.json"
    );

    for recipe in &recipes {
        assert!(
            recipe
                .description
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            "recipe `{}` missing description",
            recipe.name
        );
        assert!(
            recipe
                .when_to_use
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            "recipe `{}` missing when_to_use",
            recipe.name
        );
        let inputs = recipe
            .inputs
            .as_ref()
            .unwrap_or_else(|| panic!("recipe `{}` missing inputs", recipe.name));
        assert!(
            !inputs.kind.trim().is_empty(),
            "recipe `{}` missing inputs.kind",
            recipe.name
        );
    }

    let openapi = recipes
        .iter()
        .find(|r| r.name == "openapi-breaking-gate")
        .expect("openapi-breaking-gate");
    assert_eq!(openapi.assertions.len(), 1);
    assert_eq!(openapi.assertions[0].name, "no-breaking-changes");
    assert_eq!(
        openapi.inputs.as_ref().map(|i| i.kind.as_str()),
        Some("two-pane")
    );

    let secret_gate = recipes
        .iter()
        .find(|r| r.name == "secret-leak-gate")
        .expect("secret-leak-gate");
    assert_eq!(secret_gate.assertions.len(), 1);
    assert_eq!(secret_gate.assertions[0].name, "no-secrets-leaked");

    let env_audit = recipes
        .iter()
        .find(|r| r.name == "env-security-audit")
        .expect("env-security-audit");
    assert_eq!(env_audit.assertions.len(), 1);
    assert_eq!(env_audit.assertions[0].name, "valid-redacted-object");
}

#[test]
fn openapi_breaking_gate_passes_on_additive_and_fails_on_breaking_change() {
    let registry = ToolRegistry::with_builtin_tools();
    let recipes = discover_project_recipes(&repo_root(), &registry);
    let recipe = recipes
        .iter()
        .find(|r| r.name == "openapi-breaking-gate")
        .expect("openapi-breaking-gate");
    let pipeline = Pipeline::parse(&recipe.recipe_expr).expect("parse openapi recipe");
    let cancel = CancellationToken::new();

    let baseline = r#"openapi: 3.0.3
info:
  title: Demo
  version: "1.0.0"
paths:
  /users:
    get:
      responses:
        "200":
          description: ok
"#;

    let additive = r#"openapi: 3.0.3
info:
  title: Demo
  version: "1.1.0"
paths:
  /users:
    get:
      responses:
        "200":
          description: ok
  /health:
    get:
      responses:
        "200":
          description: healthy
"#;

    let breaking = r#"openapi: 3.0.3
info:
  title: Demo
  version: "2.0.0"
paths:
  /health:
    get:
      responses:
        "200":
          description: healthy
"#;

    let pass_report = pipeline
        .execute(
            &registry,
            &ToolInput::from_pair(baseline, additive),
            &cancel,
        )
        .expect("execute additive diff");
    let pass_gate = evaluate_assertions(&pass_report.final_output, &recipe.assertions)
        .expect("evaluate pass gate");
    assert!(
        pass_gate.passed,
        "expected additive change to pass: {pass_gate:?}"
    );
    assert_eq!(pass_gate.results.len(), 1);
    assert!(pass_gate.results[0].passed);

    let fail_report = pipeline
        .execute(
            &registry,
            &ToolInput::from_pair(baseline, breaking),
            &cancel,
        )
        .expect("execute breaking diff");
    let fail_gate = evaluate_assertions(&fail_report.final_output, &recipe.assertions)
        .expect("evaluate fail gate");
    assert!(!fail_gate.passed, "expected endpoint removal to fail gate");
    assert_eq!(fail_gate.results.len(), 1);
    assert!(!fail_gate.results[0].passed);
    assert_eq!(
        fail_gate.results[0].message.as_deref(),
        Some("OpenAPI spec introduced breaking changes")
    );
}

#[test]
fn secret_leak_gate_passes_on_clean_text_and_fails_on_synthetic_credential() {
    let registry = ToolRegistry::with_builtin_tools();
    let recipes = discover_project_recipes(&repo_root(), &registry);
    let recipe = recipes
        .iter()
        .find(|r| r.name == "secret-leak-gate")
        .expect("secret-leak-gate");
    let pipeline = Pipeline::parse(&recipe.recipe_expr).expect("parse secret-leak-gate");
    let cancel = CancellationToken::new();

    let clean_report = pipeline
        .execute(
            &registry,
            &ToolInput::Text("APP_ENV=production\nLOG_LEVEL=info\n".to_owned()),
            &cancel,
        )
        .expect("execute clean scan");
    let clean_gate = evaluate_assertions(&clean_report.final_output, &recipe.assertions)
        .expect("evaluate clean gate");
    assert!(clean_gate.passed, "clean config must pass: {clean_gate:?}");

    // Synthesize a credential pattern via concat! so static secret scanners do not flag this test.
    let synthetic_secret = concat!("AWS_ACCESS_KEY_ID=", "AKIA", "IOSFODNN7EXAMPLE", "\n");
    let dirty_report = pipeline
        .execute(
            &registry,
            &ToolInput::Text(synthetic_secret.to_owned()),
            &cancel,
        )
        .expect("execute dirty scan");
    let dirty_gate = evaluate_assertions(&dirty_report.final_output, &recipe.assertions)
        .expect("evaluate dirty gate");
    assert!(
        !dirty_gate.passed,
        "synthetic credential must fail secret-leak-gate: {dirty_gate:?}"
    );
    assert_eq!(
        dirty_gate.results[0].message.as_deref(),
        Some("Hardcoded secrets or credentials detected")
    );
}

#[test]
fn v1_recipe_without_v2_metadata_still_loads_backwards_compatibly() {
    let dir = temp_test_dir("v1-compat");
    let v1_json = r#"{
  "name": "legacy-v1",
  "steps": ["url-decode", "base64-decode"],
  "step_args": ["", "output_format=utf8"]
}
"#;
    fs::write(dir.join(".ferkit/recipes/legacy-v1.json"), v1_json).expect("write v1 recipe");

    // Also verify a recipe with an empty assertion expr is rejected cleanly.
    let bad_assert_json = r#"{
  "name": "bad-assert",
  "steps": ["url-decode"],
  "assert": [{ "name": "broken", "expr": "   " }]
}
"#;
    fs::write(dir.join(".ferkit/recipes/bad-assert.json"), bad_assert_json)
        .expect("write bad-assert recipe");

    let registry = ToolRegistry::with_builtin_tools();
    let recipes = discover_project_recipes(&dir, &registry);
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(recipes.len(), 1, "only valid v1 recipe should load");
    let r = &recipes[0];
    assert_eq!(r.name, "legacy-v1");
    assert!(r.description.is_none());
    assert!(r.when_to_use.is_none());
    assert!(r.inputs.is_none());
    assert!(r.assertions.is_empty());
}

#[test]
fn invalid_jaq_assertion_expression_returns_clear_error() {
    let out = ToolOutput::text(r#"{"breaking_count": 0}"#.to_owned());
    let bad = RecipeAssertion {
        name: "syntax-error".to_owned(),
        expr: ".breaking_count ===".to_owned(),
        message: None,
    };
    let err = evaluate_assertions(&out, &[bad]).expect_err("expected syntax error");
    match err {
        ToolError::InvalidInput(msg) => {
            assert!(
                msg.contains("syntax-error"),
                "error should mention assertion name: {msg}"
            );
        }
        other => panic!("expected InvalidInput, got {other:?}"),
    }
}

#[test]
fn parse_inline_assertion_supports_named_and_bare_expressions() {
    let named = parse_inline_assertion("no-breaking:.breaking_count == 0").expect("named");
    assert_eq!(named.name, "no-breaking");
    assert_eq!(named.expr, ".breaking_count == 0");

    let bare = parse_inline_assertion(".clean == true").expect("bare");
    assert_eq!(bare.name, ".clean == true");
    assert_eq!(bare.expr, ".clean == true");

    // jq object literal contains ':' but lhs is not a slug identifier, so keep as bare expr.
    let obj_expr = parse_inline_assertion("{ok: .clean} | .ok == true").expect("obj");
    assert_eq!(obj_expr.expr, "{ok: .clean} | .ok == true");

    assert!(parse_inline_assertion("   ").is_err());
}
