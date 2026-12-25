//! Comprehensive integration & regression tests for all 14 Security, Crypto & Network tools:
//! - Auth, Hashing & Certs (8): `x509-decode`, `jwt-decode`, `jwt-sign`, `hash`, `password-hash`,
//!   `aes-gcm`, `totp`, `webhook-verify`
//! - Network, URL & HTTP (6): `curl-parse`, `url-parse`, `ip-cidr`, `http-status`,
//!   `http-headers`, `user-agent`

use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

const TEST_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIDPDCCAiSgAwIBAgIUSWq2h2areh6978cTSQLYgBWXEcYwDQYJKoZIhvcNAQEL\n\
BQAwPjEaMBgGA1UEAwwRZGVtby5mZXJraXQubG9jYWwxEzARBgNVBAoMCkZlcktp\n\
dCBEZXYxCzAJBgNVBAYTAlVTMB4XDTI2MTIxNzEwMzg0NloXDTM2MTIxNDEwMzg0\n\
NlowPjEaMBgGA1UEAwwRZGVtby5mZXJraXQubG9jYWwxEzARBgNVBAoMCkZlcktp\n\
dCBEZXYxCzAJBgNVBAYTAlVTMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKC\n\
AQEAzVYAXTg/8sZPrterhrycd/iTtcaSJLUlZyEsNQjKnUfbOgoNoXNYaDy+8+em\n\
XxVwyNRm9M2N1KNUN+mPiq9/+d7TaCp+pmiJHd6pg0btUjPe+3CbzhmBHfSMdgIz\n\
1YgRssaVL0g25sEVZpNOTNBAvYuqJj830ADhjS1ghuJDbzPeedPgXH8zM0TDJecQ\n\
JmSxvT2G+xbfe1jYgdGCZ++Q1R4AqieCaOAY/z7lYEsFAtKqyTmmU2CZII+51yOV\n\
GDle8e3EPe4bKq86p6Dgr/1LsT9kruy4Za6uf9CUW+EIPjTchgFZ9biC343QB2Ku\n\
uWweMOd5Skgj58Gx+9BWH0KzewIDAQABozIwMDAdBgNVHQ4EFgQU3vfLAmiyWdNb\n\
NB1K1vtuH6NgDjwwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0BAQsFAAOCAQEA\n\
J5Za+jLIXuq94fxDhjQnhQhGxQn1L8k0WfD5pw2emD+QhNQXlOE4j7zHVtYXdOkZ\n\
KfJ1G/kgj+Jyd8CVxgQ6VK2SBc2Zqi8cyn4ZcSUaypzeon0r2dK9/Lexicu10uC8\n\
SK14+Jl6DK4cPgXThMe+EMgDzZYQazVbzkDh7c/OPI9DdMcbOcixrDiCcmBRJ6hZ\n\
dN+nsuNKWykvFMiIRR5TnaWHhuEqDNW9XagQ1qyI4n7mJ8A9QPvaombBMUna+DNo\n\
AmruuauOcMqIwaRo5U54yomPlWeQV6zvAuKX4/CrC2WpKsDLQ07qmiifHpwoBsgh\n\
i41T14/7jgj5dcBm0jvZAQ==\n\
-----END CERTIFICATE-----";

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
fn x509_decode_parses_single_pem_chain_and_base64_der() {
    let reg = ToolRegistry::with_builtin_tools();

    let single = run(&reg, "x509-decode", TEST_CERT_PEM, &[]).expect("x509 single");
    let v: serde_json::Value = serde_json::from_str(&single.text).unwrap();
    assert_eq!(v["chain_length"], 1);
    assert!(v["subject"].as_str().unwrap().contains("demo.ferkit.local"));
    assert_eq!(v["signature_algorithm"], "sha256WithRSAEncryption");

    // Multi-cert PEM chain
    let chain = format!("{TEST_CERT_PEM}\n{TEST_CERT_PEM}");
    let multi = run(&reg, "x509-decode", &chain, &[]).expect("x509 chain");
    let mv: serde_json::Value = serde_json::from_str(&multi.text).unwrap();
    assert_eq!(mv["chain_length"], 2);
    assert_eq!(mv["chain"].as_array().unwrap().len(), 2);

    // Base64 DER without PEM headers
    let b64_only: String = TEST_CERT_PEM
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();
    let der_out = run(&reg, "x509-decode", &b64_only, &[]).expect("x509 base64 DER");
    assert!(der_out.text.contains("demo.ferkit.local"));
}

#[test]
fn jwt_sign_and_decode_verify_pinning_alg_none_nbf_and_confusion_defense() {
    let reg = ToolRegistry::with_builtin_tools();

    let signed = run(
        &reg,
        "jwt-sign",
        r#"{"sub":"alice","role":"admin"}"#,
        &[
            ("algorithm", "HS256"),
            ("secret", "super-secret-key"),
            ("expires_in_secs", "3600"),
        ],
    )
    .expect("jwt-sign");
    let token = signed.text.trim();

    // Case-insensitive Bearer prefix + algorithm pinning match
    let verified = run(
        &reg,
        "jwt-decode",
        &format!("bearer {token}"),
        &[("secret", "super-secret-key"), ("algorithm", "HS256")],
    )
    .expect("jwt-decode verified");
    let v: serde_json::Value = serde_json::from_str(&verified.text).unwrap();
    assert_eq!(v["signature_verified"], true);
    assert_eq!(v["payload"]["sub"], "alice");

    // Algorithm pinning mismatch must be rejected
    let mismatch = run(
        &reg,
        "jwt-decode",
        token,
        &[("secret", "super-secret-key"), ("algorithm", "HS384")],
    );
    assert!(
        mismatch.is_err()
            || serde_json::from_str::<serde_json::Value>(&mismatch.unwrap().text).unwrap()
                ["signature_verified"]
                == false
    );

    // Regression: alg: none must be rejected when verifying
    let alg_none = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJhdHRhY2tlciJ9.";
    assert!(run(&reg, "jwt-decode", alg_none, &[("secret", "any")]).is_err());

    // Regression: PEM public key / cert passed as HMAC secret must be blocked (algorithm confusion defense)
    let confused_err = run(&reg, "jwt-decode", token, &[("secret", TEST_CERT_PEM)])
        .expect_err("PEM passed as HMAC secret must be rejected");
    assert!(confused_err.to_string().contains("PEM"));

    // Regression: nbf in the future reports not_yet_valid = true
    let future_nbf = run(
        &reg,
        "jwt-sign",
        r#"{"sub":"future","nbf":4102444800}"#,
        &[("secret", "k"), ("expires_in_secs", "0")],
    )
    .unwrap();
    let dec_future = run(&reg, "jwt-decode", future_nbf.text.trim(), &[]).unwrap();
    let fv: serde_json::Value = serde_json::from_str(&dec_future.text).unwrap();
    assert_eq!(fv["not_yet_valid"], true);
}

#[test]
fn hash_covers_all_algorithms_hmac_blake3_keyed_and_file_streaming() {
    let reg = ToolRegistry::with_builtin_tools();

    // Known SHA-256 of "FerKit"
    let sha = run(&reg, "hash", "FerKit", &[("algorithm", "sha256")]).unwrap();
    assert_eq!(sha.text.len(), 64);

    for algo in ["sha256", "sha512", "sha1", "blake3", "md5", "crc32", "all"] {
        let out = run(&reg, "hash", "hello", &[("algorithm", algo)]).unwrap();
        assert!(!out.text.is_empty());
    }

    // HMAC-SHA256 & BLAKE3 keyed MAC (arbitrary key vs 64-hex direct 32-byte key)
    let hmac_out = run(
        &reg,
        "hash",
        "payload",
        &[("algorithm", "sha256"), ("hmac_key", "secret")],
    )
    .unwrap();
    assert_eq!(hmac_out.text.len(), 64);

    let b3_derived = run(
        &reg,
        "hash",
        "payload",
        &[("algorithm", "blake3"), ("hmac_key", "secret")],
    )
    .unwrap();
    let b3_direct = run(
        &reg,
        "hash",
        "payload",
        &[("algorithm", "blake3"), ("hmac_key", &"aa".repeat(32))],
    )
    .unwrap();
    assert_eq!(b3_derived.text.len(), 64);
    assert_eq!(b3_direct.text.len(), 64);
    assert_ne!(b3_derived.text, b3_direct.text);

    // Streaming ToolInput::from_file
    let tmp = std::env::temp_dir().join(format!("ferkit-hash-file-{}.bin", std::process::id()));
    std::fs::write(&tmp, b"FerKit").unwrap();
    let tool = reg.get("hash").unwrap();
    let opts = ToolOptions::from_defaults(&tool.options_schema());
    let file_hash = tool
        .execute(
            &ToolInput::from_file(&tmp),
            &opts,
            &CancellationToken::new(),
        )
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(file_hash.text, sha.text);
}

#[test]
fn password_hash_preserves_whitespace_and_verifies_argon2_and_bcrypt() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: leading/trailing spaces in passwords must NOT be trimmed!
    let pw = "  my secret pw  ";
    let argon = run(&reg, "password-hash", pw, &[("algorithm", "argon2id")]).unwrap();
    let hash_str = argon.text.trim();
    assert!(hash_str.starts_with("$argon2"));

    let ok = run(
        &reg,
        "password-hash",
        pw,
        &[("mode", "verify"), ("verify_against", hash_str)],
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&ok.text).unwrap()["verified"],
        true
    );

    let trimmed_fail = run(
        &reg,
        "password-hash",
        pw.trim(),
        &[("mode", "verify"), ("verify_against", hash_str)],
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&trimmed_fail.text).unwrap()["verified"],
        false
    );

    // Bcrypt roundtrip (cost 4 for fast unit tests)
    let bc = run(
        &reg,
        "password-hash",
        "test-bcrypt",
        &[("algorithm", "bcrypt"), ("bcrypt_cost", "4")],
    )
    .unwrap();
    let bc_ok = run(
        &reg,
        "password-hash",
        "test-bcrypt",
        &[("mode", "verify"), ("verify_against", bc.text.trim())],
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&bc_ok.text).unwrap()["verified"],
        true
    );
}

#[test]
fn aes_gcm_v2_salted_kdf_roundtrips_with_aad_and_random_salts() {
    let reg = ToolRegistry::with_builtin_tools();

    let c1 = run(
        &reg,
        "aes-gcm",
        "top-secret payload",
        &[
            ("mode", "encrypt"),
            ("key", "my-passphrase"),
            ("aad", "ctx-1"),
            ("encoding", "base64"),
        ],
    )
    .unwrap();
    let c2 = run(
        &reg,
        "aes-gcm",
        "top-secret payload",
        &[
            ("mode", "encrypt"),
            ("key", "my-passphrase"),
            ("aad", "ctx-1"),
            ("encoding", "base64"),
        ],
    )
    .unwrap();
    // Random 16-byte salt + 12-byte nonce ensures non-deterministic ciphertext
    assert_ne!(c1.text, c2.text);

    let dec = run(
        &reg,
        "aes-gcm",
        &c1.text,
        &[
            ("mode", "decrypt"),
            ("key", "my-passphrase"),
            ("aad", "ctx-1"),
            ("encoding", "base64"),
        ],
    )
    .unwrap();
    assert_eq!(dec.text, "top-secret payload");

    // Wrong AAD must fail authentication
    assert!(run(
        &reg,
        "aes-gcm",
        &c1.text,
        &[
            ("mode", "decrypt"),
            ("key", "my-passphrase"),
            ("aad", "wrong"),
            ("encoding", "base64")
        ],
    )
    .is_err());

    // Direct 32-byte hex key + hex output roundtrip
    let hex_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let chex = run(
        &reg,
        "aes-gcm",
        "hex-mode-test",
        &[("mode", "encrypt"), ("key", hex_key), ("encoding", "hex")],
    )
    .unwrap();
    let phex = run(
        &reg,
        "aes-gcm",
        &chex.text,
        &[("mode", "decrypt"), ("key", hex_key), ("encoding", "hex")],
    )
    .unwrap();
    assert_eq!(phex.text, "hex-mode-test");

    // Security hardening (I-04): missing key must fail instead of falling back to hardcoded secret
    assert!(run(&reg, "aes-gcm", "sensitive", &[("mode", "encrypt")]).is_err());

    // Security hardening (I-04): SM4-CBC must reject non-empty AAD rather than silently ignoring it
    let sm4_aad_err = run(
        &reg,
        "aes-gcm",
        "sensitive",
        &[
            ("mode", "encrypt"),
            ("cipher", "sm4-cbc"),
            ("key", "0123456789abcdef0123456789abcdef"),
            ("aad", "must-fail"),
        ],
    );
    assert!(sm4_aad_err.is_err());

    // SM4-CBC structured output must explicitly declare `authenticated: false`
    let sm4_enc = run(
        &reg,
        "aes-gcm",
        "gm-plaintext",
        &[
            ("mode", "encrypt"),
            ("cipher", "sm4-cbc"),
            ("key", "0123456789abcdef0123456789abcdef"),
        ],
    )
    .unwrap();
    assert_eq!(sm4_enc.structured.as_ref().unwrap()["authenticated"], false);
    let sm4_dec = run(
        &reg,
        "aes-gcm",
        &sm4_enc.text,
        &[
            ("mode", "decrypt"),
            ("cipher", "sm4-cbc"),
            ("key", "0123456789abcdef0123456789abcdef"),
        ],
    )
    .unwrap();
    assert_eq!(sm4_dec.text, "gm-plaintext");

    // SM4-CBC decryption error must be uniform for wrong key / tampered ciphertext
    let bad_sm4 = run(
        &reg,
        "aes-gcm",
        &sm4_enc.text,
        &[
            ("mode", "decrypt"),
            ("cipher", "sm4-cbc"),
            ("key", "fedcba9876543210fedcba9876543210"),
        ],
    );
    assert!(bad_sm4.is_err());
    assert!(
        !bad_sm4.unwrap_err().to_string().contains("PKCS#7"),
        "SM4-CBC error must not expose padding oracle details"
    );
}

#[test]
fn totp_and_webhook_verify_cover_rfc_vectors_and_all_providers() {
    let reg = ToolRegistry::with_builtin_tools();

    // RFC 6238 SHA1 test vector: secret "12345678901234567890" (Base32 GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ), t=59 -> 94287082 (8 digits)
    let rfc = run(
        &reg,
        "totp",
        "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
        &[("digits", "8"), ("period", "30"), ("timestamp", "59")],
    )
    .unwrap();
    let tv: serde_json::Value = serde_json::from_str(&rfc.text).unwrap();
    assert_eq!(tv["code"], "94287082");

    // HOTP (`otpauth://hotp/...`) URIs are now supported (RFC 4226 counter-based tokens)
    let hotp = run(
        &reg,
        "totp",
        "otpauth://hotp/Test?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&counter=1&digits=6",
        &[],
    )
    .unwrap();
    let hv: serde_json::Value = serde_json::from_str(&hotp.text).unwrap();
    assert_eq!(hv["code"], "287082");
    assert_eq!(hv["type"], "hotp");

    // Webhook sign + constant-time verify across all 4 providers (including uppercase hex normalization)
    let body = r#"{"event":"paid","amount":1999}"#;
    for provider in ["stripe", "github", "slack", "standard-webhooks"] {
        let gen = run(
            &reg,
            "webhook-verify",
            body,
            &[
                ("mode", "sign"),
                ("provider", provider),
                ("secret", "whsec_dGVzdF9zZWNyZXQ="),
                ("timestamp", "1700000000"),
            ],
        )
        .unwrap();
        let gv: serde_json::Value = serde_json::from_str(&gen.text).unwrap();
        let sig = gv["header_value"].as_str().unwrap();

        let ver = run(
            &reg,
            "webhook-verify",
            body,
            &[
                ("mode", "verify"),
                ("provider", provider),
                ("secret", "whsec_dGVzdF9zZWNyZXQ="),
                ("timestamp", "1700000000"),
                ("signature_header", sig),
            ],
        )
        .unwrap();
        let vv: serde_json::Value = serde_json::from_str(&ver.text).unwrap();
        assert_eq!(vv["verified"], true, "webhook verify failed for {provider}");

        // Tampered body must fail
        let bad = run(
            &reg,
            "webhook-verify",
            r#"{"event":"tampered"}"#,
            &[
                ("mode", "verify"),
                ("provider", provider),
                ("secret", "whsec_dGVzdF9zZWNyZXQ="),
                ("timestamp", "1700000000"),
                ("signature_header", sig),
            ],
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&bad.text).unwrap()["verified"],
            false
        );
    }
}

type Rfc6238VectorCase = (&'static str, &'static str, [(u64, &'static str); 6]);

#[test]
fn totp_and_hotp_cover_rfc_4226_and_6238_vectors() {
    let reg = ToolRegistry::with_builtin_tools();
    const SHA1_SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    // RFC 4226 Appendix D HOTP test vectors (secret "12345678901234567890", 6 digits).
    let hotp_vectors = [
        (0u64, "755224"),
        (1, "287082"),
        (2, "359152"),
        (3, "969429"),
        (4, "338314"),
        (5, "254676"),
        (6, "287922"),
        (7, "162583"),
        (8, "399871"),
        (9, "520489"),
    ];
    for (counter, expected) in hotp_vectors {
        let counter_str = counter.to_string();
        // Explicit HOTP mode with bare Base32 secret (including counter 0).
        let bare = run(
            &reg,
            "totp",
            SHA1_SECRET,
            &[
                ("digits", "6"),
                ("mode", "hotp"),
                ("counter", counter_str.as_str()),
            ],
        )
        .unwrap();
        let bare_json: serde_json::Value = serde_json::from_str(&bare.text).unwrap();
        assert_eq!(bare_json["code"], expected, "HOTP counter {counter}");
        assert_eq!(bare_json["type"], "hotp");
        assert_eq!(bare_json["counter"], counter);

        // otpauth://hotp/ URI parsing and emitted URI round-trip shape.
        let uri = format!(
            "otpauth://hotp/FerKit:rfc4226?secret={SHA1_SECRET}&counter={counter}&digits=6"
        );
        let from_uri = run(&reg, "totp", &uri, &[]).unwrap();
        let uri_json: serde_json::Value = serde_json::from_str(&from_uri.text).unwrap();
        assert_eq!(uri_json["code"], expected, "otpauth HOTP counter {counter}");
        assert_eq!(uri_json["type"], "hotp");
        let emitted = uri_json["uri"].as_str().unwrap();
        assert!(emitted.starts_with("otpauth://hotp/"));
        assert!(emitted.contains(&format!("counter={counter}")));
    }

    // Supplying `counter` (including `0`) switches a bare Base32 secret to HOTP in auto mode.
    for (counter, expected) in [(0u64, "755224"), (1, "287082"), (9, "520489")] {
        let counter_str = counter.to_string();
        let auto_hotp = run(
            &reg,
            "totp",
            SHA1_SECRET,
            &[("digits", "6"), ("counter", counter_str.as_str())],
        )
        .unwrap();
        let auto_json: serde_json::Value = serde_json::from_str(&auto_hotp.text).unwrap();
        assert_eq!(auto_json["type"], "hotp");
        assert_eq!(auto_json["counter"], counter);
        assert_eq!(auto_json["code"], expected);
    }

    let typed_hotp = run(
        &reg,
        "totp",
        SHA1_SECRET,
        &[("digits", "6"), ("type", "hotp")],
    )
    .unwrap();
    let typed_json: serde_json::Value = serde_json::from_str(&typed_hotp.text).unwrap();
    assert_eq!(typed_json["type"], "hotp");
    assert_eq!(typed_json["code"], "755224");

    // RFC 6238 Appendix B TOTP test vectors (8 digits, 30s period).
    let totp_vectors: [Rfc6238VectorCase; 3] = [
        (
            "SHA1",
            SHA1_SECRET,
            [
                (59, "94287082"),
                (1111111109, "07081804"),
                (1111111111, "14050471"),
                (1234567890, "89005924"),
                (2000000000, "69279037"),
                (20000000000, "65353130"),
            ],
        ),
        (
            "SHA256",
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA",
            [
                (59, "46119246"),
                (1111111109, "68084774"),
                (1111111111, "67062674"),
                (1234567890, "91819424"),
                (2000000000, "90698825"),
                (20000000000, "77737706"),
            ],
        ),
        (
            "SHA512",
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA",
            [
                (59, "90693936"),
                (1111111109, "25091201"),
                (1111111111, "99943326"),
                (1234567890, "93441116"),
                (2000000000, "38618901"),
                (20000000000, "47863826"),
            ],
        ),
    ];
    for (algorithm, secret, vectors) in totp_vectors {
        for (timestamp, expected) in vectors {
            let ts = timestamp.to_string();
            let output = run(
                &reg,
                "totp",
                secret,
                &[
                    ("digits", "8"),
                    ("period", "30"),
                    ("algorithm", algorithm),
                    ("timestamp", ts.as_str()),
                ],
            )
            .unwrap();
            let value: serde_json::Value = serde_json::from_str(&output.text).unwrap();
            assert_eq!(
                value["code"], expected,
                "RFC 6238 {algorithm} vector at t={timestamp}"
            );
            assert_eq!(value["type"], "totp");
            assert!(value["uri"]
                .as_str()
                .is_some_and(|u| u.starts_with("otpauth://totp/")));
        }
    }
}

#[test]
fn network_tools_cover_curl_posix_flags_url_cidr_status_headers_and_ua() {
    let reg = ToolRegistry::with_builtin_tools();

    // Regression: cURL with -sSL, -o output.json (value must NOT be captured as URL!),
    // -G appending -d params to query string, duplicate headers, and all 4 targets
    let cmd = "curl -sSL -o /tmp/out.json -G -H 'X-Tag: a' -H 'X-Tag: b' -d 'q=rust' -d 'page=2' 'https://api.ferkit.dev/search'";
    let parsed = run(&reg, "curl-parse", cmd, &[("target", "json")]).unwrap();
    let cv: serde_json::Value = serde_json::from_str(&parsed.text).unwrap();
    assert_eq!(cv["method"], "GET");
    assert_eq!(cv["url"], "https://api.ferkit.dev/search?q=rust&page=2");
    assert_eq!(cv["headers"]["X-Tag"].as_array().unwrap().len(), 2);

    let fetch_code = run(&reg, "curl-parse", cmd, &[("target", "fetch")]).unwrap();
    assert!(fetch_code.text.contains("https://api.ferkit.dev/search"));

    // URL Parse
    let u = run(
        &reg,
        "url-parse",
        "https://user@api.ferkit.dev:8443/v1?a=1&b=2#sec",
        &[],
    )
    .unwrap();
    let uv: serde_json::Value = serde_json::from_str(&u.text).unwrap();
    assert_eq!(uv["host"], "api.ferkit.dev");
    assert_eq!(uv["port"], 8443);

    // IPv4 & IPv6 CIDR
    let cidr4 = run(&reg, "ip-cidr", "10.0.1.5/24", &[]).unwrap();
    let c4: serde_json::Value = serde_json::from_str(&cidr4.text).unwrap();
    assert_eq!(c4["network_address"], "10.0.1.0");
    assert_eq!(c4["usable_hosts"], 254);

    let cidr6 = run(&reg, "ip-cidr", "2001:db8::1/64", &[]).unwrap();
    assert!(cidr6.text.contains("2001:db8::"));

    // HTTP Status (exact, search, and empty catalog)
    assert!(run(&reg, "http-status", "410", &[])
        .unwrap()
        .text
        .contains("Gone"));
    assert!(run(&reg, "http-status", "103", &[])
        .unwrap()
        .text
        .contains("Early Hints"));
    assert!(run(&reg, "http-status", "", &[])
        .unwrap()
        .text
        .contains("200"));

    // Regression: HTTP Headers with CJK cookie values (must not panic on char boundary!) + duplicate Set-Cookie + security audit
    let raw_headers = "HTTP/2 200\n\
        content-type: text/html\n\
        access-control-allow-origin: *\n\
        set-cookie: prefs=这是一个非常长的中文Cookie值用于测试边界切片; Path=/\n\
        set-cookie: sid=abc123; Path=/; Secure; HttpOnly; SameSite=Strict\n";
    let hdr = run(&reg, "http-headers", raw_headers, &[]).unwrap();
    let hv: serde_json::Value = serde_json::from_str(&hdr.text).unwrap();
    assert_eq!(hv["cookies"].as_array().unwrap().len(), 2);
    assert!(!hv["security_audit"].as_array().unwrap().is_empty());

    // User-Agent
    let ua = run(
        &reg,
        "user-agent",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
        &[],
    )
    .unwrap();
    let uav: serde_json::Value = serde_json::from_str(&ua.text).unwrap();
    assert_eq!(uav["browser"], "Chrome");
    assert_eq!(uav["os"], "macOS");
}

#[test]
fn secret_scan_redact_preserves_json_quotes_and_commas_for_db_uri() {
    let reg = ToolRegistry::with_builtin_tools();
    let input = r#"{"database_url":"postgres://user:s3cr3t_pw@host/db","service":"api"}"#;
    let out = run(&reg, "secret-scan", input, &[("mode", "redact")]).unwrap();

    assert!(
        !out.text.contains("s3cr3t_pw"),
        "database password must be redacted"
    );
    assert!(
        out.text.contains(r#""[REDACTED:db-uri-password]","#),
        "redaction must preserve closing quote and comma: {}",
        out.text
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&out.text).expect("redacted JSON must remain valid JSON");
    assert_eq!(parsed["database_url"], "[REDACTED:db-uri-password]");
    assert_eq!(parsed["service"], "api");
    assert_eq!(out.structured.unwrap()["total_findings"], 1);
}
