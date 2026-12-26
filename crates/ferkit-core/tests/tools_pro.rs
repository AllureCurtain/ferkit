//! Comprehensive integration tests for the 34 newly added tools and 4 deeply upgraded tools
//! expanding FerKit from 78 -> 112 offline tools across all 8 categories.

use std::collections::HashSet;

use ferkit_core::{
    CancellationToken, OptionValue, SmartDetector, ToolCategory, ToolInput, ToolOptions,
    ToolRegistry,
};
use serde_json::Value;

fn run_tool(
    reg: &ToolRegistry,
    id: &str,
    input: &ToolInput,
    opts: &[(&str, OptionValue)],
) -> ferkit_core::ToolOutput {
    let tool = reg
        .get(id)
        .unwrap_or_else(|| panic!("tool `{id}` must exist in registry"));
    let mut options = ToolOptions::from_defaults(&tool.options_schema());
    for (k, v) in opts {
        options.insert(*k, v.clone());
    }
    tool.execute(input, &options, &CancellationToken::new())
        .unwrap_or_else(|e| panic!("tool `{id}` failed: {e}"))
}

fn opt_s(v: &str) -> OptionValue {
    OptionValue::Text(v.to_owned())
}

fn opt_i(v: i64) -> OptionValue {
    OptionValue::Int(v)
}

fn opt_b(v: bool) -> OptionValue {
    OptionValue::Bool(v)
}

#[test]
fn registry_unique_ids_aliases_and_category_counts() {
    let reg = ToolRegistry::with_builtin_tools();
    let list = reg.list();
    assert_eq!(list.len(), ferkit_core::FULL_TOOL_COUNT);

    let mut seen_names = HashSet::new();
    for tool in list {
        assert!(
            seen_names.insert(tool.id()),
            "duplicate tool id: {}",
            tool.id()
        );
    }
    for tool in list {
        for alias in tool.aliases() {
            assert!(
                seen_names.insert(*alias),
                "alias collision: `{alias}` on tool `{}`",
                tool.id()
            );
        }
    }

    let count_cat = |cat: ToolCategory| list.iter().filter(|t| t.category() == cat).count();
    assert_eq!(count_cat(ToolCategory::JsonData), 19);
    assert_eq!(count_cat(ToolCategory::CryptoAuth), 17);
    assert_eq!(count_cat(ToolCategory::Codec), 21);
    assert_eq!(count_cat(ToolCategory::NetworkWeb), 15);
    assert_eq!(count_cat(ToolCategory::TextDiff), 18);
    assert_eq!(count_cat(ToolCategory::FormatDev), 24);
    assert_eq!(count_cat(ToolCategory::TimeSchedule), 5);
    assert_eq!(count_cat(ToolCategory::Generator), 12);
    assert_eq!(count_cat(ToolCategory::TableData), 10);
    assert_eq!(count_cat(ToolCategory::ImageDesign), 10);
    assert_eq!(count_cat(ToolCategory::FileDocs), 11);

    // Expected two-pane tools
    let two_pane_ids: Vec<&str> = list
        .iter()
        .filter(|t| t.is_two_pane())
        .map(|t| t.id())
        .collect();
    assert_eq!(two_pane_ids.len(), 19);
    for expected in [
        "text-diff",
        "json-diff",
        "json-patch-apply",
        "json-schema-validate",
        "list-compare",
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
    ] {
        assert!(
            two_pane_ids.contains(&expected),
            "missing two-pane tool: {expected}"
        );
    }
}

#[test]
fn data_pro_tools_cover_json_path_repair_flatten_patch_php_and_i18n() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. json-path: evaluate filter expression & list-paths
    let doc = r#"{"store":{"books":[{"title":"Rust","price":35},{"title":"Go","price":20}]}}"#;
    let queried = run_tool(
        &reg,
        "json-path",
        &ToolInput::from_text(doc),
        &[
            ("mode", opt_s("evaluate")),
            ("expression", opt_s("$.store.books[?(@.price < 30)].title")),
        ],
    );
    let parsed: Value = serde_json::from_str(&queried.text).unwrap();
    assert_eq!(parsed, serde_json::json!(["Go"]));

    let paths = run_tool(
        &reg,
        "json-path",
        &ToolInput::from_text(doc),
        &[("mode", opt_s("list-paths"))],
    );
    assert!(paths.text.contains("$.store.books[0].title"));

    // 2. json-repair: Python literals, single quotes, comments, trailing commas, unquoted keys
    let broken = "```json\n{\n  // comment\n  service: 'ferkit',\n  enabled: True,\n  empty: None,\n  items: [1, 2,],\n}\n```";
    let repaired = run_tool(&reg, "json-repair", &ToolInput::from_text(broken), &[]);
    let repaired_val: Value = serde_json::from_str(&repaired.text).unwrap();
    assert_eq!(repaired_val["service"], "ferkit");
    assert_eq!(repaired_val["enabled"], true);
    assert!(repaired_val["empty"].is_null());
    assert_eq!(repaired_val["items"], serde_json::json!([1, 2]));

    // 3. json-flatten: flatten -> unflatten roundtrip + size-analyze
    let nested = r#"{"app":{"name":"ferkit","ports":[80,443]},"debug":false}"#;
    let flat = run_tool(
        &reg,
        "json-flatten",
        &ToolInput::from_text(nested),
        &[("mode", opt_s("flatten")), ("flatten_arrays", opt_b(true))],
    );
    assert!(flat.text.contains("app.ports.1"));
    let unflat = run_tool(
        &reg,
        "json-flatten",
        &ToolInput::from_text(&flat.text),
        &[("mode", opt_s("unflatten"))],
    );
    let unflat_val: Value = serde_json::from_str(&unflat.text).unwrap();
    assert_eq!(unflat_val["app"]["name"], "ferkit");

    let size_report = run_tool(
        &reg,
        "json-flatten",
        &ToolInput::from_text(nested),
        &[("mode", opt_s("size-analyze"))],
    );
    assert!(size_report.text.contains("app"));

    // 4. json-patch-apply: RFC 6902 and RFC 7396 Merge Patch
    let patched = run_tool(
        &reg,
        "json-patch-apply",
        &ToolInput::from_pair(
            r#"{"name":"ferkit","version":"0.1.0","tags":["cli"]}"#,
            r#"[{"op":"replace","path":"/version","value":"1.0.0"},{"op":"add","path":"/tags/-","value":"mcp"}]"#,
        ),
        &[("mode", opt_s("rfc6902"))],
    );
    let patched_val: Value = serde_json::from_str(&patched.text).unwrap();
    assert_eq!(patched_val["version"], "1.0.0");
    assert_eq!(patched_val["tags"], serde_json::json!(["cli", "mcp"]));

    let merged = run_tool(
        &reg,
        "json-patch-apply",
        &ToolInput::from_pair(
            r#"{"a":1,"b":{"c":2,"d":3}}"#,
            r#"{"b":{"c":20,"d":null},"e":true}"#,
        ),
        &[("mode", opt_s("merge-patch"))],
    );
    let merged_val: Value = serde_json::from_str(&merged.text).unwrap();
    assert_eq!(merged_val["b"]["c"], 20);
    assert!(merged_val["b"].get("d").is_none());
    assert_eq!(merged_val["e"], true);

    // 5. php-serialize: JSON -> PHP serialize -> JSON roundtrip & PHP array
    let src_json = r#"{"user":"alice","roles":["admin","dev"],"active":true,"score":42}"#;
    let php_ser = run_tool(
        &reg,
        "php-serialize",
        &ToolInput::from_text(src_json),
        &[("mode", opt_s("json-to-serialize"))],
    );
    assert!(php_ser.text.starts_with("a:4:{"));
    let back_json = run_tool(
        &reg,
        "php-serialize",
        &ToolInput::from_text(&php_ser.text),
        &[("mode", opt_s("unserialize-to-json"))],
    );
    let back_val: Value = serde_json::from_str(&back_json.text).unwrap();
    assert_eq!(back_val["user"], "alice");
    assert_eq!(back_val["score"], 42);

    let php_arr = run_tool(
        &reg,
        "php-serialize",
        &ToolInput::from_text(src_json),
        &[("mode", opt_s("json-to-php-array"))],
    );
    assert!(php_arr.text.contains("'user' => 'alice'"));

    // 6. i18n-convert: Android XML -> iOS .strings -> Gettext .po -> JSON
    let android_xml = r#"<resources>
  <string name="app_name">FerKit</string>
  <string name="greeting">Hello, %1$s!</string>
</resources>"#;
    let ios = run_tool(
        &reg,
        "i18n-convert",
        &ToolInput::from_text(android_xml),
        &[("from", opt_s("android-xml")), ("to", opt_s("ios-strings"))],
    );
    assert!(ios.text.contains("\"app_name\" = \"FerKit\";"));

    let po = run_tool(
        &reg,
        "i18n-convert",
        &ToolInput::from_text(&ios.text),
        &[("from", opt_s("ios-strings")), ("to", opt_s("po"))],
    );
    assert!(po.text.contains("msgid \"app_name\""));
    assert!(po.text.contains("msgstr \"FerKit\""));

    let roundtrip = run_tool(
        &reg,
        "i18n-convert",
        &ToolInput::from_text(&po.text),
        &[("from", opt_s("po")), ("to", opt_s("json"))],
    );
    let rt_val: Value = serde_json::from_str(&roundtrip.text).unwrap();
    assert_eq!(rt_val["app_name"], "FerKit");
}

#[test]
fn crypto_pro_tools_cover_asn1_ssh_saml_pkce_and_secret_scan() {
    let reg = ToolRegistry::with_builtin_tools();

    // 7. asn1-decode: decode a real DER SEQUENCE with INTEGER, OBJECT IDENTIFIER (rsaEncryption), UTF8String
    let der_hex = "30 1d 02 01 07 06 09 2a 86 48 86 f7 0d 01 01 01 0c 0d 48 65 6c 6c 6f 20 46 65 72 4b 69 74 21";
    let asn1 = run_tool(&reg, "asn1-decode", &ToolInput::from_text(der_hex), &[]);
    assert!(asn1.text.contains("SEQUENCE"));
    assert!(asn1.text.contains("1.2.840.113549.1.1.1"));
    assert!(asn1.text.contains("Hello FerKit!"));

    // 8. ssh-key: generate an Ed25519 key via keygen, then inspect its OpenSSH public key & convert to RFC 4716
    let kg = run_tool(
        &reg,
        "keygen",
        &ToolInput::Empty,
        &[
            ("algorithm", opt_s("ed25519")),
            ("comment", opt_s("ci@ferkit")),
        ],
    );
    let ssh_pub = kg
        .text
        .lines()
        .find(|l| l.starts_with("ssh-ed25519 "))
        .expect("keygen must emit ssh-ed25519 line");
    let inspected = run_tool(
        &reg,
        "ssh-key",
        &ToolInput::from_text(ssh_pub),
        &[("mode", opt_s("inspect"))],
    );
    assert!(inspected.text.contains("SHA256:"));
    assert!(inspected.text.contains("+--[ED25519"));
    assert!(inspected.text.contains("ci@ferkit"));

    let rfc4716 = run_tool(
        &reg,
        "ssh-key",
        &ToolInput::from_text(ssh_pub),
        &[("mode", opt_s("rfc4716"))],
    );
    assert!(rfc4716.text.contains("---- BEGIN SSH2 PUBLIC KEY ----"));

    // 9. saml-decode: URL-encoded Base64 + raw DEFLATE SAMLResponse XML
    let saml_xml = r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_resp123" IssueInstant="2026-01-01T00:00:00Z"><saml:Issuer>https://idp.example.com</saml:Issuer><saml:Assertion><saml:Subject><saml:NameID>alice@example.com</saml:NameID></saml:Subject></saml:Assertion></samlp:Response>"#;
    let deflated = run_tool(
        &reg,
        "gzip-compress",
        &ToolInput::from_text(saml_xml),
        &[("format", opt_s("deflate")), ("encoding", opt_s("base64"))],
    );
    let saml = run_tool(
        &reg,
        "saml-decode",
        &ToolInput::from_text(format!("SAMLResponse={}", deflated.text.trim())),
        &[("output", opt_s("summary-and-xml"))],
    );
    assert!(saml.text.contains("https://idp.example.com"));
    assert!(saml.text.contains("alice@example.com"));

    // 10. oauth-pkce: generate, then derive-from-input and verify match
    let pkce_gen = run_tool(
        &reg,
        "oauth-pkce",
        &ToolInput::Empty,
        &[
            ("mode", opt_s("generate")),
            ("length", opt_i(64)),
            ("auth_url", opt_s("https://auth.example.com/authorize")),
            ("client_id", opt_s("ferkit-cli")),
        ],
    );
    let structured = pkce_gen
        .structured
        .as_ref()
        .expect("structured pkce output");
    let verifier = structured["code_verifier"].as_str().unwrap();
    let challenge = structured["code_challenge"].as_str().unwrap();
    assert_eq!(verifier.len(), 64);
    assert!(pkce_gen.text.contains("code_challenge_method=S256"));

    let pkce_verify = run_tool(
        &reg,
        "oauth-pkce",
        &ToolInput::from_text(verifier),
        &[("mode", opt_s("verify")), ("challenge", opt_s(challenge))],
    );
    let verify_val: Value = serde_json::from_str(&pkce_verify.text).unwrap();
    assert_eq!(verify_val["valid"], true);

    // 11. secret-scan: detect & redact AWS key, GitHub PAT, and private key header (fake test fixtures)
    let fake_aws = format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE");
    let fake_gh = format!("{}{}", "ghp_", "1234567890abcdef1234567890abcdef1234");
    let leak_sample = format!("AWS_KEY={fake_aws}\nGITHUB_TOKEN={fake_gh}\nSAFE=hello");
    let scan_report = run_tool(
        &reg,
        "secret-scan",
        &ToolInput::from_text(&leak_sample),
        &[("mode", opt_s("report"))],
    );
    assert!(scan_report.text.contains("AWS"));
    assert!(scan_report.text.contains("GitHub"));

    let redacted = run_tool(
        &reg,
        "secret-scan",
        &ToolInput::from_text(&leak_sample),
        &[("mode", opt_s("redact"))],
    );
    assert!(!redacted.text.contains(&fake_aws));
    assert!(!redacted.text.contains(&fake_gh));
    assert!(redacted.text.contains("SAFE=hello"));
}

#[test]
fn codec_pro_tools_cover_byte_codec_email_inspect_and_cookie_parse() {
    let reg = ToolRegistry::with_builtin_tools();

    // 12. byte-codec: Varint roundtrip (single & multi-line), Base45 roundtrip, Rust bytes -> text, Data URI inspect
    let enc_varint = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("300"),
        &[("mode", opt_s("varint-encode"))],
    );
    assert!(enc_varint.text.contains("AC02"));
    let enc_multi = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("300\n-42\n150000"),
        &[("mode", opt_s("varint-encode"))],
    );
    assert!(enc_multi.text.contains("AC02"));
    assert!(enc_multi.text.contains("-42"));
    let dec_varint = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("ac 02"),
        &[("mode", opt_s("varint-decode"))],
    );
    assert!(dec_varint.text.contains("300"));

    let b45_enc = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("AB"),
        &[("mode", opt_s("base45-encode"))],
    );
    assert_eq!(b45_enc.text.trim(), "BB8");
    let b45_dec = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("BB8"),
        &[("mode", opt_s("base45-decode"))],
    );
    assert_eq!(b45_dec.text, "AB");

    let rust_bytes = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("FerKit"),
        &[("mode", opt_s("to-rust-bytes"))],
    );
    assert!(rust_bytes.text.contains("0x46"));
    let back_text = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text(&rust_bytes.text),
        &[("mode", opt_s("bytes-to-text"))],
    );
    assert!(back_text.text.contains("FerKit"));

    let data_uri = run_tool(
        &reg,
        "byte-codec",
        &ToolInput::from_text("data:text/plain;base64,RmVyS2l0"),
        &[("mode", opt_s("data-uri-inspect"))],
    );
    assert!(data_uri.text.contains("text/plain"));
    assert!(data_uri.text.contains("FerKit"));

    // 13. email-inspect: parse raw .eml and normalize Gmail alias
    let eml = "From: Alice <alice@example.com>\r\nTo: Bob <bob@example.com>\r\nSubject: =?UTF-8?B?RmVyS2l0IOa1i+ivlQ==?=\r\nAuthentication-Results: mx.example.com; spf=pass; dkim=pass; dmarc=pass\r\n\r\nHello from raw EML!";
    let eml_out = run_tool(
        &reg,
        "email-inspect",
        &ToolInput::from_text(eml),
        &[("mode", opt_s("parse-eml"))],
    );
    assert!(eml_out.text.contains("FerKit 测试"));
    assert!(eml_out.text.contains("spf=pass"));

    let norm = run_tool(
        &reg,
        "email-inspect",
        &ToolInput::from_text("Alice.Smith+newsletter@GoogleMail.COM"),
        &[("mode", opt_s("normalize-email"))],
    );
    assert!(norm.text.contains("alicesmith@gmail.com"));

    // 14. cookie-parse: audit Set-Cookie and build Cookie header
    let set_cookie = "Set-Cookie: session_id=abc123; Path=/; HttpOnly; SameSite=None";
    let cookie_audit = run_tool(
        &reg,
        "cookie-parse",
        &ToolInput::from_text(set_cookie),
        &[("mode", opt_s("parse-set-cookie"))],
    );
    assert!(cookie_audit.text.contains("session_id"));
    // SameSite=None without Secure should trigger a warning
    assert!(cookie_audit.text.to_lowercase().contains("secure"));

    let built = run_tool(
        &reg,
        "cookie-parse",
        &ToolInput::from_text(r#"{"theme":"dark","lang":"zh-CN"}"#),
        &[("mode", opt_s("build-cookie"))],
    );
    assert!(built.text.contains("theme=dark"));
    assert!(built.text.contains("lang=zh-CN"));
}

#[test]
fn net_pro_tools_cover_har_db_conn_dns_url_build_and_subnet_split() {
    let reg = ToolRegistry::with_builtin_tools();

    // 15. har-sanitize: strip Authorization & Cookie headers + analyze mode
    let har = r#"{"log":{"version":"1.2","entries":[{"time":142.5,"request":{"method":"GET","url":"https://api.example.com/v1/users?token=secret123","headers":[{"name":"Authorization","value":"Bearer super-secret-jwt"},{"name":"Accept","value":"application/json"}],"cookies":[{"name":"sid","value":"cookie-secret"}]},"response":{"status":200,"headers":[{"name":"Set-Cookie","value":"sid=new-secret"}],"content":{"size":128,"mimeType":"application/json","text":"{\"ok\":true}"}}}]}}"#;
    let sanitized = run_tool(
        &reg,
        "har-sanitize",
        &ToolInput::from_text(har),
        &[("mode", opt_s("sanitize")), ("strip_bodies", opt_b(true))],
    );
    assert!(!sanitized.text.contains("super-secret-jwt"));
    assert!(!sanitized.text.contains("cookie-secret"));
    assert!(!sanitized.text.contains("secret123"));

    let analyzed = run_tool(
        &reg,
        "har-sanitize",
        &ToolInput::from_text(har),
        &[("mode", opt_s("analyze"))],
    );
    assert!(analyzed.text.contains("api.example.com"));

    // 16. db-conn-str: parse Postgres URI with password masking + build from JSON
    let parsed_db = run_tool(
        &reg,
        "db-conn-str",
        &ToolInput::from_text("postgresql://admin:s3cr3t@db.internal:5432/prod?sslmode=require"),
        &[("mode", opt_s("parse")), ("mask_password", opt_b(true))],
    );
    assert!(!parsed_db.text.contains("s3cr3t"));
    assert!(parsed_db.text.contains("db.internal"));
    assert!(parsed_db.text.contains("prod"));

    let built_db = run_tool(
        &reg,
        "db-conn-str",
        &ToolInput::from_text(
            r#"{"scheme":"redis","username":"default","password":"pw","host":"127.0.0.1","port":6379,"database":"0"}"#,
        ),
        &[("mode", opt_s("build"))],
    );
    assert!(built_db.text.starts_with("redis://"));
    assert!(built_db.text.contains("127.0.0.1:6379"));

    // 17. dns-records: parse SPF, IP->PTR, generate DMARC
    let spf = run_tool(
        &reg,
        "dns-records",
        &ToolInput::from_text("v=spf1 ip4:203.0.113.0/24 include:_spf.google.com -all"),
        &[("mode", opt_s("parse-record"))],
    );
    assert!(spf.text.contains("SPF"));
    assert!(spf.text.contains("_spf.google.com"));

    let ptr = run_tool(
        &reg,
        "dns-records",
        &ToolInput::from_text("8.8.4.4"),
        &[("mode", opt_s("ip-to-ptr"))],
    );
    assert!(ptr.text.contains("4.4.8.8.in-addr.arpa"));

    let dmarc = run_tool(
        &reg,
        "dns-records",
        &ToolInput::from_text("domain=example.com\npolicy=reject\nrua=mailto:dmarc@example.com"),
        &[("mode", opt_s("generate-dmarc"))],
    );
    assert!(dmarc.text.contains("v=DMARC1"));
    assert!(dmarc.text.contains("p=reject"));

    // 18. url-build: sort keys, drop empty, encode special characters
    let built_url = run_tool(
        &reg,
        "url-build",
        &ToolInput::from_text("b=hello world\na=1\nempty="),
        &[
            ("base_url", opt_s("https://ferkit.dev/search")),
            ("sort_keys", opt_b(true)),
            ("drop_empty", opt_b(true)),
        ],
    );
    assert_eq!(
        built_url.text.trim(),
        "https://ferkit.dev/search?a=1&b=hello+world"
    );

    // 19. ip-subnet-split: split /24 into /26 (4 subnets), detect overlaps, check contains
    let split = run_tool(
        &reg,
        "ip-subnet-split",
        &ToolInput::from_text("10.0.0.0/24"),
        &[("mode", opt_s("split")), ("new_prefix", opt_i(26))],
    );
    assert!(split.text.contains("10.0.0.0/26"));
    assert!(split.text.contains("10.0.0.192/26"));

    let overlap = run_tool(
        &reg,
        "ip-subnet-split",
        &ToolInput::from_text("10.0.0.0/24\n10.0.0.128/25\n192.168.1.0/24"),
        &[("mode", opt_s("check-overlaps"))],
    );
    assert!(overlap.text.contains("10.0.0.0/24"));
    assert!(overlap.text.contains("10.0.0.128/25"));

    let contains = run_tool(
        &reg,
        "ip-subnet-split",
        &ToolInput::from_text("10.0.0.42\n172.16.0.1"),
        &[
            ("mode", opt_s("contains")),
            ("parent_cidr", opt_s("10.0.0.0/24")),
        ],
    );
    assert!(contains.text.contains("10.0.0.42"));
    assert!(contains.text.contains("IN"));
    assert!(contains.text.contains("OUT"));
}

#[test]
fn text_pro_tools_cover_similarity_glob_log_parse_cjk_and_llm_token() {
    let reg = ToolRegistry::with_builtin_tools();

    // 20. text-similarity: exact & partial similarity
    let sim = run_tool(
        &reg,
        "text-similarity",
        &ToolInput::from_pair("FerKit offline Rust toolbox", "FerKit offline Rust toolkit"),
        &[],
    );
    assert!(sim.text.contains("Levenshtein"));
    assert!(sim.text.contains("Cosine"));

    // 21. glob-test: ** wildcard and negation rules
    let glob = run_tool(
        &reg,
        "glob-test",
        &ToolInput::from_text("src/main.rs\nsrc/tools/mod.rs\ntarget/debug/ferkit\nREADME.md"),
        &[
            ("pattern", opt_s("src/**/*.rs")),
            ("only_matched", opt_b(true)),
        ],
    );
    assert!(glob.text.contains("src/main.rs"));
    assert!(glob.text.contains("src/tools/mod.rs"));
    assert!(!glob.text.contains("README.md"));

    // 22. log-parse: Nginx access log summary + logfmt JSON rows
    let nginx_logs = "127.0.0.1 - - [18/Dec/2026:10:00:00 +0000] \"GET /api/users HTTP/1.1\" 200 512 \"-\" \"curl/8.0\"\n127.0.0.1 - - [18/Dec/2026:10:00:01 +0000] \"POST /api/login HTTP/1.1\" 500 64 \"-\" \"curl/8.0\"";
    let log_sum = run_tool(
        &reg,
        "log-parse",
        &ToolInput::from_text(nginx_logs),
        &[("format", opt_s("nginx")), ("output", opt_s("summary"))],
    );
    assert!(log_sum.text.contains("200"));
    assert!(log_sum.text.contains("500"));

    let logfmt_rows = run_tool(
        &reg,
        "log-parse",
        &ToolInput::from_text("level=error service=auth msg=\"token expired\" latency_ms=42"),
        &[("format", opt_s("logfmt")), ("output", opt_s("json-rows"))],
    );
    let rows_val: Value = serde_json::from_str(&logfmt_rows.text).unwrap();
    assert_eq!(rows_val[0]["service"], "auth");
    assert_eq!(rows_val[0]["msg"], "token expired");

    // 23. cjk-text: Pangu spacing, fullwidth<->halfwidth, RMB uppercase, SC<->TC
    let pangu = run_tool(
        &reg,
        "cjk-text",
        &ToolInput::from_text("使用Rust开发112个离线工具"),
        &[("mode", opt_s("pangu-spacing"))],
    );
    assert_eq!(pangu.text, "使用 Rust 开发 112 个离线工具");

    let rmb = run_tool(
        &reg,
        "cjk-text",
        &ToolInput::from_text("12345.67"),
        &[("mode", opt_s("rmb-uppercase"))],
    );
    assert_eq!(rmb.text.trim(), "壹万贰仟叁佰肆拾伍元陆角柒分");

    let half = run_tool(
        &reg,
        "cjk-text",
        &ToolInput::from_text("ＡＢＣ１２３　测试"),
        &[("mode", opt_s("to-halfwidth"))],
    );
    assert_eq!(half.text, "ABC123 测试");

    let tc = run_tool(
        &reg,
        "cjk-text",
        &ToolInput::from_text("软件开发与网络数据"),
        &[("mode", opt_s("sc-to-tc"))],
    );
    assert!(tc.text.contains("軟件開發"));

    // 24. llm-token: estimate mixed CJK/code & chunking
    let tok = run_tool(
        &reg,
        "llm-token",
        &ToolInput::from_text(
            "Hello world! 这是 FerKit 的离线 Token 估算器: fn main() { println!(\"ok\"); }",
        ),
        &[("mode", opt_s("estimate"))],
    );
    assert!(tok.text.contains("Estimated Tokens"));

    let chunked = run_tool(
        &reg,
        "llm-token",
        &ToolInput::from_text("FerKit offline developer tool paragraph. ".repeat(30)),
        &[
            ("mode", opt_s("chunk")),
            ("max_tokens", opt_i(40)),
            ("overlap", opt_i(5)),
        ],
    );
    assert!(chunked.text.contains("Chunk 1"));
    assert!(chunked.text.contains("Chunk 2"));
}

#[test]
fn dev_time_and_gen_pro_tools_cover_remaining_10_tools() {
    let reg = ToolRegistry::with_builtin_tools();

    // 25. sql-bind: MyBatis typed parameters + Postgres $1
    let bound = run_tool(
        &reg,
        "sql-bind",
        &ToolInput::from_pair(
            "SELECT * FROM orders WHERE user_id = ? AND status = ? AND deleted = ?",
            "42(Long), paid(String), false(Boolean)",
        ),
        &[("format_sql", opt_b(false))],
    );
    assert!(bound.text.contains("42"));
    assert!(bound.text.contains("'paid'"));
    assert!(bound.text.contains("FALSE"));

    // 26. semver-tool: inspect/bump, sort, range match
    let bumped = run_tool(
        &reg,
        "semver-tool",
        &ToolInput::from_text("v1.4.2-beta.1+build.9"),
        &[("mode", opt_s("inspect-and-bump"))],
    );
    assert!(bumped.text.contains("2.0.0"));
    assert!(bumped.text.contains("1.5.0"));

    let matched = run_tool(
        &reg,
        "semver-tool",
        &ToolInput::from_text("1.2.0\n1.9.3\n2.0.0\n0.9.5"),
        &[("mode", opt_s("match-range")), ("range", opt_s("^1.2.0"))],
    );
    assert!(matched.text.contains("1.2.0"));
    assert!(matched.text.contains("1.9.3"));

    // 27. svg-jsx: HTML/SVG -> JSX, React TSX component, CSS data URI
    let svg = r#"<svg class="icon" viewBox="0 0 24 24" stroke-width="2"><path d="M4 12h16" stroke-linecap="round"/></svg>"#;
    let jsx = run_tool(
        &reg,
        "svg-jsx",
        &ToolInput::from_text(svg),
        &[("mode", opt_s("to-jsx"))],
    );
    assert!(jsx.text.contains("className=\"icon\""));
    assert!(jsx.text.contains("strokeWidth=\"2\""));
    assert!(jsx.text.contains("strokeLinecap=\"round\""));

    let tsx = run_tool(
        &reg,
        "svg-jsx",
        &ToolInput::from_text(svg),
        &[
            ("mode", opt_s("to-react-component")),
            ("component_name", opt_s("CheckIcon")),
        ],
    );
    assert!(tsx.text.contains("export function CheckIcon"));

    let css_uri = run_tool(
        &reg,
        "svg-jsx",
        &ToolInput::from_text(svg),
        &[("mode", opt_s("svg-to-css"))],
    );
    assert!(css_uri.text.contains("url(\"data:image/svg+xml,"));

    // 28. env-diff: compare two .env files with secret masking
    let env_report = run_tool(
        &reg,
        "env-diff",
        &ToolInput::from_pair(
            "APP_ENV=staging\nAPI_SECRET=old-secret-999\nONLY_LEFT=1",
            "APP_ENV=production\nAPI_SECRET=new-secret-888\nONLY_RIGHT=2",
        ),
        &[("output", opt_s("report")), ("mask_secrets", opt_b(true))],
    );
    assert!(env_report.text.contains("APP_ENV"));
    assert!(env_report.text.contains("ONLY_LEFT"));
    assert!(env_report.text.contains("ONLY_RIGHT"));
    assert!(!env_report.text.contains("old-secret-999"));
    assert!(!env_report.text.contains("new-secret-888"));

    // 29. timezone-convert: IANA conversion with DST check
    let tz = run_tool(
        &reg,
        "timezone-convert",
        &ToolInput::from_text("2026-07-01T12:00:00Z"),
        &[(
            "target_zones",
            opt_s("UTC, Asia/Shanghai, America/New_York, Asia/Tokyo"),
        )],
    );
    assert!(tz.text.contains("Asia/Shanghai"));
    assert!(tz.text.contains("20:00:00"));
    assert!(tz.text.contains("America/New_York"));
    assert!(tz.text.contains("08:00:00")); // EDT (-04:00) in July

    // 30. duration-sla: ISO-8601 duration, SLA downtime budget, bandwidth ETA
    let dur = run_tool(
        &reg,
        "duration-sla",
        &ToolInput::from_text("PT1H30M"),
        &[("mode", opt_s("duration"))],
    );
    assert!(dur.text.contains("5400"));

    let sla = run_tool(
        &reg,
        "duration-sla",
        &ToolInput::from_text("99.99%"),
        &[("mode", opt_s("sla-budget"))],
    );
    assert!(sla.text.contains("52m") || sla.text.contains("Yearly"));

    let eta = run_tool(
        &reg,
        "duration-sla",
        &ToolInput::from_text("10GB @ 100Mbps"),
        &[("mode", opt_s("bandwidth-eta"))],
    );
    assert!(eta.text.contains("eta_seconds"));
    assert!(eta.text.contains("eta_formatted"));

    // 31. ical-tool: generate .ics, parse .ics, expand RRULE
    let gen_ics = run_tool(
        &reg,
        "ical-tool",
        &ToolInput::from_text(
            "SUMMARY=FerKit Release\nDTSTART=2026-12-20 09:00\nDURATION=1h\nLOCATION=Online",
        ),
        &[("mode", opt_s("generate-ics"))],
    );
    assert!(gen_ics.text.contains("BEGIN:VCALENDAR"));
    assert!(gen_ics.text.contains("SUMMARY:FerKit Release"));

    let parsed_ics = run_tool(
        &reg,
        "ical-tool",
        &ToolInput::from_text(&gen_ics.text),
        &[("mode", opt_s("parse-ics"))],
    );
    assert!(parsed_ics.text.contains("FerKit Release"));

    let rrule = run_tool(
        &reg,
        "ical-tool",
        &ToolInput::from_text("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR"),
        &[
            ("mode", opt_s("expand-rrule")),
            ("occurrences", opt_i(5)),
            ("start_date", opt_s("2026-12-18")),
        ],
    );
    assert!(rrule.text.contains("2026-12-18"));
    assert!(rrule.text.contains("2026-12-21"));

    // 32. ascii-tree: paths -> tree & box table
    let tree = run_tool(
        &reg,
        "ascii-tree",
        &ToolInput::from_text(
            "crates/ferkit-core/src/lib.rs\ncrates/ferkit-cli/src/main.rs\nREADME.md",
        ),
        &[
            ("mode", opt_s("paths-to-tree")),
            ("style", opt_s("unicode")),
        ],
    );
    assert!(tree.text.contains("├──") || tree.text.contains("└──"));
    assert!(tree.text.contains("lib.rs"));

    // 33. gitignore-gen: multi-stack deduplicated .gitignore & .dockerignore
    let gi = run_tool(
        &reg,
        "gitignore-gen",
        &ToolInput::Empty,
        &[
            ("file_type", opt_s("gitignore")),
            ("stacks", opt_s("rust,node,macos")),
        ],
    );
    assert!(gi.text.contains("/target/"));
    assert!(gi.text.contains("node_modules/"));
    assert!(gi.text.contains(".DS_Store"));

    let di = run_tool(
        &reg,
        "gitignore-gen",
        &ToolInput::Empty,
        &[
            ("file_type", opt_s("dockerignore")),
            ("stacks", opt_s("rust,node")),
        ],
    );
    assert!(di.text.contains(".git"));

    // 34. meta-tags: HTML Meta/OG, JSON-LD, robots.txt
    let meta_in = "title=FerKit Toolbox\ndescription=112 offline Rust developer tools\nurl=https://ferkit.dev\nimage=https://ferkit.dev/og.png";
    let html_meta = run_tool(
        &reg,
        "meta-tags",
        &ToolInput::from_text(meta_in),
        &[("mode", opt_s("html-meta"))],
    );
    assert!(html_meta.text.contains("property=\"og:title\""));
    assert!(html_meta.text.contains("name=\"twitter:card\""));

    let json_ld = run_tool(
        &reg,
        "meta-tags",
        &ToolInput::from_text(meta_in),
        &[("mode", opt_s("json-ld"))],
    );
    assert!(json_ld.text.contains("application/ld+json"));

    let robots = run_tool(
        &reg,
        "meta-tags",
        &ToolInput::from_text("sitemap=https://ferkit.dev/sitemap.xml\ndisallow=/admin,/private"),
        &[("mode", opt_s("robots-txt"))],
    );
    assert!(robots.text.contains("User-agent: *"));
    assert!(robots.text.contains("Disallow: /admin"));
}

#[test]
fn upgraded_existing_tools_support_new_targets_topics_and_formats() {
    let reg = ToolRegistry::with_builtin_tools();

    // Upgrade 1: color-convert -> OKLCH, CMYK, Tailwind 50..950, two-color WCAG pair
    let color = run_tool(
        &reg,
        "color-convert",
        &ToolInput::from_text("#2563EB"),
        &[("compare_with", opt_s("#FFFFFF"))],
    );
    assert!(color.text.contains("oklch("));
    assert!(color.text.contains("cmyk("));
    assert!(color.text.contains("500"));
    assert!(color.text.contains("950"));
    assert!(color.text.contains("pair_check"));
    assert!(color.text.contains("#FFFFFF"));

    // Upgrade 2: json-schema-gen -> java, csharp, graphql, protobuf
    let sample_json = r#"{"id":1,"name":"FerKit","active":true,"tags":["rust","gpui"]}"#;
    let java = run_tool(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(sample_json),
        &[("target", opt_s("java")), ("root_name", opt_s("ToolInfo"))],
    );
    assert!(java.text.contains("public record ToolInfo"));

    let csharp = run_tool(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(sample_json),
        &[
            ("target", opt_s("csharp")),
            ("root_name", opt_s("ToolInfo")),
        ],
    );
    assert!(csharp.text.contains("public sealed record ToolInfo"));

    let gql = run_tool(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(sample_json),
        &[
            ("target", opt_s("graphql")),
            ("root_name", opt_s("ToolInfo")),
        ],
    );
    assert!(gql.text.contains("type ToolInfo {"));

    let proto = run_tool(
        &reg,
        "json-schema-gen",
        &ToolInput::from_text(sample_json),
        &[
            ("target", opt_s("protobuf")),
            ("root_name", opt_s("ToolInfo")),
        ],
    );
    assert!(proto.text.contains("syntax = \"proto3\";"));
    assert!(proto.text.contains("message ToolInfo {"));

    // Upgrade 3: cheatsheet -> 8 newly added developer topics
    for topic in [
        "docker", "k8s", "jq", "nginx", "vim", "tmux", "sql", "markdown",
    ] {
        let out = run_tool(
            &reg,
            "cheatsheet",
            &ToolInput::Empty,
            &[("topic", opt_s(topic))],
        );
        assert!(
            out.text.lines().count() >= 10,
            "cheatsheet topic `{topic}` should have rich entries"
        );
    }

    // Upgrade 4: table-convert -> sql-insert & transpose
    let csv = "id,name,active\n1,Alice,true\n2,Bob,false";
    let sql_ins = run_tool(
        &reg,
        "table-convert",
        &ToolInput::from_text(csv),
        &[
            ("from", opt_s("csv")),
            ("to", opt_s("sql-insert")),
            ("table_name", opt_s("users")),
        ],
    );
    assert!(sql_ins.text.contains("INSERT INTO users"));
    assert!(sql_ins.text.contains("'Alice'"));

    let transposed = run_tool(
        &reg,
        "table-convert",
        &ToolInput::from_text(csv),
        &[
            ("from", opt_s("csv")),
            ("to", opt_s("csv")),
            ("transpose", opt_b(true)),
        ],
    );
    assert!(transposed.text.contains("name,Alice,Bob"));
}

#[test]
fn smart_detector_and_utf8_safety_across_all_tools() {
    let reg = ToolRegistry::with_builtin_tools();

    // SmartDetector should recognize several newly added structured inputs
    let conn_matches =
        SmartDetector::detect(&reg, "postgresql://admin:pw@db.example.com:5432/prod");
    assert!(conn_matches.iter().any(|m| m.tool_id == "db-conn-str"));

    let spf_matches = SmartDetector::detect(&reg, "v=spf1 include:_spf.google.com ~all");
    assert!(spf_matches.iter().any(|m| m.tool_id == "dns-records"));

    let ics_matches = SmartDetector::detect(
        &reg,
        "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Hi\nEND:VEVENT\nEND:VCALENDAR",
    );
    assert!(ics_matches.iter().any(|m| m.tool_id == "ical-tool"));

    // Multibyte CJK + emoji must NEVER panic in SmartDetector or any of the tools
    let nasty = "你好世界🚀🎉\n中文测试—🔥—한국어—日本語\nfoo=bar\n{\"key\":\"值🚀\"}";
    let _ = SmartDetector::detect(&reg, nasty);
    for tool in reg.list() {
        let opts = ToolOptions::from_defaults(&tool.options_schema());
        let input = if tool.is_two_pane() {
            ToolInput::from_pair(nasty, nasty)
        } else {
            ToolInput::from_text(nasty)
        };
        // Returning Ok or Err is both fine; panicking is forbidden.
        let _ = tool.execute(&input, &opts, &CancellationToken::new());
    }
}

#[test]
fn phase2_standard_crate_regressions() {
    use base64::Engine as _;

    let reg = ToolRegistry::with_builtin_tools();

    // html-decode: full HTML5 named entities + numeric/hex refs (beyond the old 18-entity table).
    let html = run_tool(
        &reg,
        "html-decode",
        &ToolInput::from_text(
            "&rarr; &alpha; &CounterClockwiseContourIntegral; &#x1F680; &#128512; &amp;lt; &unknown;",
        ),
        &[],
    );
    assert_eq!(html.text, "→ α ∳ 🚀 😀 &lt; &unknown;");

    // punycode-qp: RFC 2045 Quoted-Printable multiline round-trip with CRLF canonicalization.
    let qp = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text("Hello café = 100%\nline two"),
        &[("mode", opt_s("qp-encode"))],
    );
    assert!(qp.text.contains("=C3=A9"));
    assert!(qp.text.contains("=3D"));
    assert!(qp.text.contains("\r\n"));
    let qp_back = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text(&qp.text),
        &[("mode", opt_s("qp-decode"))],
    );
    assert_eq!(qp_back.text, "Hello café = 100%\r\nline two");

    // base-codec: bs58 vectors, base58check checksum, Bech32/Bech32m round-trips.
    let b58 = run_tool(
        &reg,
        "base-codec",
        &ToolInput::from_text("Hello World"),
        &[("encoding", opt_s("base58")), ("mode", opt_s("encode"))],
    );
    assert_eq!(b58.text, "JxF12TrwUP45BMd");
    let b58_dec = run_tool(
        &reg,
        "base-codec",
        &ToolInput::from_text(&b58.text),
        &[("encoding", opt_s("base58")), ("mode", opt_s("decode"))],
    );
    assert_eq!(b58_dec.text, "Hello World");

    let b58c = run_tool(
        &reg,
        "base-codec",
        &ToolInput::from_text("Hello World"),
        &[
            ("encoding", opt_s("base58check")),
            ("mode", opt_s("encode")),
        ],
    );
    assert_eq!(b58c.text, "32UWxgjUJDXeRwy6c6Fxf");
    let b58c_dec = run_tool(
        &reg,
        "base-codec",
        &ToolInput::from_text(&b58c.text),
        &[
            ("encoding", opt_s("base58check")),
            ("mode", opt_s("decode")),
        ],
    );
    assert_eq!(b58c_dec.text, "Hello World");

    for encoding in ["bech32", "bech32m"] {
        let encoded = run_tool(
            &reg,
            "base-codec",
            &ToolInput::from_text("FerKit2026"),
            &[("encoding", opt_s(encoding)), ("mode", opt_s("encode"))],
        );
        assert!(encoded.text.starts_with("bc1"));
        let decoded = run_tool(
            &reg,
            "base-codec",
            &ToolInput::from_text(&encoded.text),
            &[("encoding", opt_s(encoding)), ("mode", opt_s("decode"))],
        );
        assert_eq!(decoded.text, "FerKit2026", "encoding={encoding}");
        assert_eq!(
            decoded.structured.as_ref().unwrap()["bech32_hrp"],
            "bc",
            "encoding={encoding}"
        );
    }

    // cookie-parse: parsed attributes, raw Domain dot, Expires, SameSite case, and audit flags.
    let cookie = run_tool(
        &reg,
        "cookie-parse",
        &ToolInput::from_text(
            "Set-Cookie: session_id=abc123; Domain=.example.com; Path=/; \
             Expires=Wed, 21 Oct 2026 07:28:00 GMT; Max-Age=3600; \
             Secure; HttpOnly; SameSite=lax",
        ),
        &[("mode", opt_s("parse-set-cookie"))],
    );
    let cookie_json = cookie.structured.as_ref().unwrap();
    let sc = &cookie_json["set_cookies"][0];
    assert_eq!(sc["name"], "session_id");
    assert_eq!(sc["value"], "abc123");
    assert_eq!(sc["domain"], ".example.com");
    assert_eq!(sc["path"], "/");
    assert_eq!(sc["expires"], "Wed, 21 Oct 2026 07:28:00 GMT");
    assert_eq!(sc["max_age"], 3600);
    assert_eq!(sc["same_site"], "lax");
    assert_eq!(sc["secure"], true);
    assert_eq!(sc["http_only"], true);
    assert_eq!(sc["partitioned"], false);
    assert_eq!(sc["audit_warnings"].as_array().unwrap().len(), 0);

    let parsed_cookie = run_tool(
        &reg,
        "cookie-parse",
        &ToolInput::from_text("Cookie: theme=dark; lang=zh-CN; token=a%20b"),
        &[("mode", opt_s("parse-cookie"))],
    );
    let parsed_cookie_json = parsed_cookie.structured.as_ref().unwrap();
    assert_eq!(parsed_cookie_json["count"], 3);
    assert_eq!(parsed_cookie_json["cookies"]["theme"], "dark");
    assert_eq!(parsed_cookie_json["cookies"]["lang"], "zh-CN");
    assert_eq!(parsed_cookie_json["cookies"]["token"], "a b");

    // email-inspect: multipart parsing, encoded-word subject, decoded attachment metadata.
    let eml = "From: Alice <alice@example.com>\r\n\
               To: Bob <bob@example.com>\r\n\
               Subject: =?UTF-8?B?RmVyS2l0IOa1i+ivlQ==?=\r\n\
               Message-ID: <abc@example.com>\r\n\
               Date: Fri, 18 Dec 2026 09:00:00 +0000\r\n\
               MIME-Version: 1.0\r\n\
               Content-Type: multipart/mixed; boundary=\"bnd\"\r\n\
               \r\n\
               --bnd\r\n\
               Content-Type: text/plain; charset=utf-8\r\n\
               \r\n\
               Hello FerKit!\r\n\
               --bnd\r\n\
               Content-Type: application/pdf; name=\"report.pdf\"\r\n\
               Content-Disposition: attachment; filename=\"report.pdf\"\r\n\
               Content-Transfer-Encoding: base64\r\n\
               \r\n\
               JVBERi0xLjQ=\r\n\
               --bnd--\r\n";
    let mail = run_tool(
        &reg,
        "email-inspect",
        &ToolInput::from_text(eml),
        &[("mode", opt_s("parse-eml"))],
    );
    let mail_json = mail.structured.as_ref().unwrap();
    assert_eq!(mail_json["from"], "Alice <alice@example.com>");
    assert_eq!(mail_json["to"], "Bob <bob@example.com>");
    assert_eq!(mail_json["subject"], "FerKit 测试");
    assert_eq!(mail_json["message_id"], "<abc@example.com>");
    assert_eq!(
        mail_json["content_type"],
        "multipart/mixed; boundary=\"bnd\""
    );
    let parts = mail_json["mime_parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["content_type"], "text/plain; charset=utf-8");
    assert_eq!(parts[0]["body_bytes"], 13);
    assert_eq!(parts[0]["preview"], "Hello FerKit!");
    assert_eq!(
        parts[1]["content_type"],
        "application/pdf; name=\"report.pdf\""
    );
    assert_eq!(parts[1]["transfer_encoding"], "base64");
    assert_eq!(
        parts[1]["disposition"],
        "attachment; filename=\"report.pdf\""
    );
    assert_eq!(parts[1]["filename"], "report.pdf");
    assert_eq!(parts[1]["body_bytes"], 8);
    assert_eq!(parts[1]["preview"], "%PDF-1.4");
    assert_eq!(mail_json["body_preview"], "Hello FerKit!");

    // image-inspect: real EXIF parsing (TIFF IFD0 layout like Pillow writes) + GPS,
    // and no metadata false positives on a clean PNG.
    let mut base_jpeg = Vec::new();
    let img = image::RgbImage::from_pixel(2, 2, image::Rgb([0x33, 0x66, 0x99]));
    img.write_to(
        &mut std::io::Cursor::new(&mut base_jpeg),
        image::ImageFormat::Jpeg,
    )
    .unwrap();

    const DATA_OFFSET: u32 = 8 + 2 + 9 * 12 + 4;
    const GPS_OFFSET: u32 = DATA_OFFSET + 3 * 8 + 20;
    const GPS_DATA_OFFSET: u32 = GPS_OFFSET + 2 + 6 * 12 + 4;
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"MM\x00\x2a\x00\x00\x00\x08");
    tiff.extend_from_slice(&9u16.to_be_bytes());
    let push_entry = |tiff: &mut Vec<u8>, tag: u16, typ: u16, count: u32, value: [u8; 4]| {
        tiff.extend_from_slice(&tag.to_be_bytes());
        tiff.extend_from_slice(&typ.to_be_bytes());
        tiff.extend_from_slice(&count.to_be_bytes());
        tiff.extend_from_slice(&value);
    };
    push_entry(&mut tiff, 0x010f, 2, 3, *b"FK\0\0");
    push_entry(&mut tiff, 0x0110, 2, 3, *b"M1\0\0");
    push_entry(&mut tiff, 0x0112, 3, 1, [0, 6, 0, 0]);
    push_entry(&mut tiff, 0x829a, 5, 1, DATA_OFFSET.to_be_bytes());
    push_entry(&mut tiff, 0x829d, 5, 1, (DATA_OFFSET + 8).to_be_bytes());
    push_entry(&mut tiff, 0x8825, 4, 1, GPS_OFFSET.to_be_bytes());
    push_entry(&mut tiff, 0x8827, 3, 1, [0, 200, 0, 0]);
    push_entry(&mut tiff, 0x9003, 2, 20, (DATA_OFFSET + 24).to_be_bytes());
    push_entry(&mut tiff, 0x920a, 5, 1, (DATA_OFFSET + 16).to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes());
    assert_eq!(tiff.len(), DATA_OFFSET as usize);
    for (num, den) in [(1u32, 125u32), (28, 10), (50, 1)] {
        tiff.extend_from_slice(&num.to_be_bytes());
        tiff.extend_from_slice(&den.to_be_bytes());
    }
    tiff.extend_from_slice(b"2026:12:20 10:30:00\0");
    assert_eq!(tiff.len(), GPS_OFFSET as usize);

    tiff.extend_from_slice(&6u16.to_be_bytes());
    push_entry(&mut tiff, 1, 2, 2, *b"N\0\0\0");
    push_entry(&mut tiff, 2, 5, 3, GPS_DATA_OFFSET.to_be_bytes());
    push_entry(&mut tiff, 3, 2, 2, *b"W\0\0\0");
    push_entry(&mut tiff, 4, 5, 3, (GPS_DATA_OFFSET + 24).to_be_bytes());
    push_entry(&mut tiff, 5, 1, 1, [0, 0, 0, 0]);
    push_entry(&mut tiff, 6, 5, 1, (GPS_DATA_OFFSET + 48).to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes());
    assert_eq!(tiff.len(), GPS_DATA_OFFSET as usize);
    for (num, den) in [(37u32, 1u32), (46, 1), (30, 1)] {
        tiff.extend_from_slice(&num.to_be_bytes());
        tiff.extend_from_slice(&den.to_be_bytes());
    }
    for (num, den) in [(122u32, 1u32), (25, 1), (10, 1)] {
        tiff.extend_from_slice(&num.to_be_bytes());
        tiff.extend_from_slice(&den.to_be_bytes());
    }
    tiff.extend_from_slice(&155u32.to_be_bytes());
    tiff.extend_from_slice(&10u32.to_be_bytes());

    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff);
    let mut exif_jpeg = Vec::new();
    exif_jpeg.extend_from_slice(&[0xff, 0xd8, 0xff, 0xe1]);
    exif_jpeg.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    exif_jpeg.extend_from_slice(&app1);
    exif_jpeg.extend_from_slice(&base_jpeg[2..]);
    let exif_uri = format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&exif_jpeg)
    );
    let inspected = run_tool(
        &reg,
        "image-inspect",
        &ToolInput::from_text(exif_uri),
        &[("mode", opt_s("inspect"))],
    );
    let data = inspected.structured.as_ref().unwrap();
    assert_eq!(data["has_exif"], true);
    assert_eq!(data["metadata_detected"], true);
    let exif = &data["exif"];
    assert_eq!(exif["make"], "FK");
    assert_eq!(exif["model"], "M1");
    assert_eq!(exif["orientation"], 6);
    assert_eq!(exif["orientation_name"], "Rotate 90 CW");
    assert_eq!(exif["datetime_original"], "2026-12-20 10:30:00");
    assert!((exif["exposure_time_seconds"].as_f64().unwrap() - 0.008).abs() < 1e-9);
    assert_eq!(exif["f_number"], 2.8);
    assert_eq!(exif["iso"], 200);
    assert_eq!(exif["focal_length"], 50.0);
    assert!((exif["gps_latitude"].as_f64().unwrap() - 37.775).abs() < 1e-9);
    assert!((exif["gps_longitude"].as_f64().unwrap() + 122.419_444_444_444_43).abs() < 1e-6);
    assert_eq!(exif["gps_altitude"], 15.5);

    let mut clean_png = Vec::new();
    let clean = image::RgbImage::from_pixel(2, 2, image::Rgb([0x10, 0x20, 0x30]));
    clean
        .write_to(
            &mut std::io::Cursor::new(&mut clean_png),
            image::ImageFormat::Png,
        )
        .unwrap();
    let clean_uri = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&clean_png)
    );
    let clean_out = run_tool(
        &reg,
        "image-inspect",
        &ToolInput::from_text(clean_uri),
        &[("mode", opt_s("inspect"))],
    );
    let clean_data = clean_out.structured.as_ref().unwrap();
    assert_eq!(clean_data["metadata_detected"], false);
    assert_eq!(clean_data["has_exif"], false);
    assert!(clean_data["exif"].is_null());
}
