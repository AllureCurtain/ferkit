//! Integration tests for the Reversible Privacy Airlock (`ferkit_core::airlock`).

#![cfg(feature = "crypto-auth")]

use ferkit_core::airlock::{AirlockOptions, AirlockVault};
use ferkit_core::CancellationToken;

fn synthetic_stripe_key() -> String {
    ["sk_", "live_", "9876543210abcdefghij"].concat()
}

fn synthetic_db_uri() -> String {
    [
        "post",
        "gres://admin:",
        "S3cr3tPass99@db.internal:5432/prod",
    ]
    .concat()
}

fn synthetic_pem_private_key() -> String {
    [
        "-----BEGIN ",
        "PRIVATE KEY-----\n",
        "MIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7AgEAAkEA0SyntheticDemoKey\n",
        "LineTwoOfSyntheticPemBlockForAirlockRoundTripTest1234567890abcd\n",
        "-----END ",
        "PRIVATE KEY-----",
    ]
    .concat()
}

#[test]
fn deterministic_token_reuse_across_dotenv_and_har_snippets() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let stripe = synthetic_stripe_key();
    let db_uri = synthetic_db_uri();

    let dotenv = format!("STRIPE_KEY={stripe}\nDATABASE_URL={db_uri}\n");
    let first = vault
        .seal_text(&dotenv, &AirlockOptions::default(), &cancel)
        .expect("seal dotenv");

    assert_eq!(first.total_replacements, 2);
    assert_eq!(first.unique_secrets, 2);
    assert!(!first.sealed_text.contains(&stripe));
    assert!(!first.sealed_text.contains(&db_uri));
    assert!(first.sealed_text.contains("__FK_STRIPE_01__"));
    assert!(first.sealed_text.contains("__FK_DB_URI_01__"));

    // Second call with the same secrets inside a HAR/log snippet MUST reuse exact tokens.
    let har_snippet = format!(
        r#"{{"headers":[{{"name":"Authorization","value":"Bearer {stripe}"}}],"dsn":"{db_uri}"}}"#
    );
    let second = vault
        .seal_text(&har_snippet, &AirlockOptions::default(), &cancel)
        .expect("seal har");

    assert_eq!(second.total_replacements, 2);
    assert_eq!(vault.len(), 2);
    assert!(second.sealed_text.contains("__FK_STRIPE_01__"));
    assert!(second.sealed_text.contains("__FK_DB_URI_01__"));
    assert!(!second.sealed_text.contains("__FK_STRIPE_02__"));

    let unsealed_dotenv = vault.unseal_text(&first.sealed_text);
    assert_eq!(unsealed_dotenv.unsealed_text, dotenv);
    assert_eq!(unsealed_dotenv.restored_count, 2);
    assert!(unsealed_dotenv.unresolved_tokens.is_empty());

    let unsealed_har = vault.unseal_text(&second.sealed_text);
    assert_eq!(unsealed_har.unsealed_text, har_snippet);
    assert_eq!(unsealed_har.restored_count, 2);
    assert!(unsealed_har.unresolved_tokens.is_empty());
}

#[test]
fn multiline_pem_private_key_seals_as_one_token_and_roundtrips_verbatim() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let pem = synthetic_pem_private_key();
    let input = format!("before\n{pem}\nafter\n");

    let sealed = vault
        .seal_text(&input, &AirlockOptions::default(), &cancel)
        .expect("seal pem");
    assert_eq!(sealed.total_replacements, 1);
    assert_eq!(sealed.unique_secrets, 1);
    assert_eq!(sealed.sealed_text, "before\n__FK_PRIVKEY_01__\nafter\n");
    assert!(!sealed.sealed_text.contains("BEGIN PRIVATE KEY"));
    assert!(!sealed.sealed_text.contains("END PRIVATE KEY"));

    let unsealed = vault.unseal_text(&sealed.sealed_text);
    assert_eq!(unsealed.unsealed_text, input);
    assert_eq!(unsealed.restored_count, 1);
    assert!(unsealed.unresolved_tokens.is_empty());
}

#[test]
fn preserves_json_and_dotenv_quotes_and_commas() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let db_uri = synthetic_db_uri();

    let json_input = format!(r#"{{"database_url":"{db_uri}","service":"billing"}}"#);
    let sealed_json = vault
        .seal_text(&json_input, &AirlockOptions::default(), &cancel)
        .expect("seal json");
    let parsed: serde_json::Value =
        serde_json::from_str(&sealed_json.sealed_text).expect("sealed JSON must stay valid");
    assert_eq!(parsed["database_url"], "__FK_DB_URI_01__");
    assert_eq!(parsed["service"], "billing");
    assert_eq!(
        vault.unseal_text(&sealed_json.sealed_text).unsealed_text,
        json_input
    );

    let dotenv_input = "APP_SECRET=\"my_quoted_secret_val\"\nSINGLE_TOKEN='single_quoted_val'\n";
    let opts = AirlockOptions {
        include_pii: false,
        include_dotenv_keys: true,
    };
    let sealed_env = vault
        .seal_text(dotenv_input, &opts, &cancel)
        .expect("seal dotenv quotes");
    assert!(sealed_env.sealed_text.contains("APP_SECRET=\"__FK_"));
    assert!(sealed_env.sealed_text.contains("SINGLE_TOKEN='__FK_"));
    assert_eq!(
        vault.unseal_text(&sealed_env.sealed_text).unsealed_text,
        dotenv_input
    );
}

#[test]
fn seals_and_unseals_pii_and_dotenv_keys_and_tracks_unresolved_tokens() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let input = concat!(
        "CUSTOM_AUTH_KEY=internal-secret-9988\n",
        "contact=alice@example.com\n",
        "ip=10.42.8.19\n",
        "phone=+1 (415) 555-0199\n",
        "card=4532 0151 1283 0366\n",
    );
    let opts = AirlockOptions {
        include_pii: true,
        include_dotenv_keys: true,
    };
    let sealed = vault.seal_text(input, &opts, &cancel).expect("seal pii");

    assert!(!sealed.sealed_text.contains("internal-secret-9988"));
    assert!(!sealed.sealed_text.contains("alice@example.com"));
    assert!(!sealed.sealed_text.contains("10.42.8.19"));
    assert!(!sealed.sealed_text.contains("555-0199"));
    assert!(!sealed.sealed_text.contains("4532 0151 1283 0366"));
    assert!(sealed.sealed_text.contains("__FK_ENV_01__"));
    assert!(sealed.sealed_text.contains("__FK_EMAIL_01__"));
    assert!(sealed.sealed_text.contains("__FK_IPV4_01__"));
    assert!(sealed.sealed_text.contains("__FK_PHONE_01__"));
    assert!(sealed.sealed_text.contains("__FK_CARD_01__"));

    let with_unknown = format!("{}extra=__FK_MISSING_99__\n", sealed.sealed_text);
    let unsealed = vault.unseal_text(&with_unknown);
    assert_eq!(
        unsealed.unsealed_text,
        format!("{input}extra=__FK_MISSING_99__\n")
    );
    assert_eq!(unsealed.restored_count, 5);
    assert_eq!(unsealed.unresolved_tokens, vec!["__FK_MISSING_99__"]);
}

#[test]
fn aes_256_gcm_vault_roundtrip_and_wrong_key_rejection() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let stripe = synthetic_stripe_key();
    let input = format!("STRIPE_KEY={stripe}");
    let sealed = vault
        .seal_text(&input, &AirlockOptions::default(), &cancel)
        .expect("seal");

    let key = AirlockVault::generate_key();
    let encrypted = vault.to_encrypted_json(&key).expect("encrypt vault");
    assert!(!encrypted.contains(&stripe));

    let restored = AirlockVault::from_encrypted_json(&encrypted, &key).expect("decrypt vault");
    assert_eq!(restored.len(), 1);
    assert_eq!(
        restored.unseal_text(&sealed.sealed_text).unsealed_text,
        input
    );

    let wrong_key = AirlockVault::generate_key();
    assert!(AirlockVault::from_encrypted_json(&encrypted, &wrong_key).is_err());
}

#[test]
fn passphrase_vault_roundtrip_and_wrong_passphrase_rejection() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let db_uri = synthetic_db_uri();
    let input = format!("DATABASE_URL={db_uri}");
    let sealed = vault
        .seal_text(&input, &AirlockOptions::default(), &cancel)
        .expect("seal");

    let encrypted = vault
        .to_passphrase_encrypted_json("correct-horse-battery-staple")
        .expect("encrypt with passphrase");
    assert!(!encrypted.contains(&db_uri));

    let restored =
        AirlockVault::from_passphrase_encrypted_json(&encrypted, "correct-horse-battery-staple")
            .expect("decrypt with passphrase");
    assert_eq!(
        restored.unseal_text(&sealed.sealed_text).unsealed_text,
        input
    );

    assert!(AirlockVault::from_passphrase_encrypted_json(&encrypted, "wrong-passphrase").is_err());
}

#[test]
fn metadata_and_debug_never_expose_raw_secrets() {
    let cancel = CancellationToken::new();
    let mut vault = AirlockVault::new();
    let stripe = synthetic_stripe_key();
    let db_uri = synthetic_db_uri();
    let input = format!("STRIPE_KEY={stripe}\nDATABASE_URL={db_uri}\n");

    let report = vault
        .seal_text(&input, &AirlockOptions::default(), &cancel)
        .expect("seal");

    let debug_str = format!("{vault:?}");
    let meta_json = serde_json::to_string(&vault.metadata()).expect("serialize metadata");
    let report_json = serde_json::to_string(&report).expect("serialize report");

    for serialized in [&debug_str, &meta_json, &report_json] {
        assert!(
            !serialized.contains(&stripe),
            "leaked stripe key in {serialized}"
        );
        assert!(
            !serialized.contains(&db_uri),
            "leaked db uri in {serialized}"
        );
        assert!(
            !serialized.contains("S3cr3tPass99"),
            "leaked password in {serialized}"
        );
    }
}
