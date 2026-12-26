//! Comprehensive integration tests for the 8 enhanced tools and 28 newly added tools (50 -> 78).

use ferkit_core::{CancellationToken, OptionValue, ToolInput, ToolOptions, ToolRegistry};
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
fn enhanced_crypto_hash_compression_data_id_cron_and_qr() {
    let reg = ToolRegistry::with_builtin_tools();

    // 1. aes-gcm: ChaCha20-Poly1305 & SM4-CBC roundtrips
    for cipher in ["aes-256-gcm", "chacha20-poly1305", "sm4-cbc"] {
        let enc = run_tool(
            &reg,
            "aes-gcm",
            &ToolInput::from_text("FerKit offline secret payload"),
            &[
                ("mode", opt_s("encrypt")),
                ("cipher", opt_s(cipher)),
                ("key", opt_s("ferkit-test-secret")),
                ("key_format", opt_s("passphrase")),
            ],
        );
        let dec = run_tool(
            &reg,
            "aes-gcm",
            &ToolInput::from_text(&enc.text),
            &[
                ("mode", opt_s("decrypt")),
                ("cipher", opt_s(cipher)),
                ("key", opt_s("ferkit-test-secret")),
                ("key_format", opt_s("passphrase")),
            ],
        );
        assert_eq!(dec.text, "FerKit offline secret payload", "cipher={cipher}");
    }

    // 2. hash: SM3, BLAKE2b, HMAC-BLAKE2b, CRC32, Adler32, xxHash64
    let sm3 = run_tool(
        &reg,
        "hash",
        &ToolInput::from_text("abc"),
        &[("algorithm", opt_s("sm3"))],
    );
    assert_eq!(
        sm3.text,
        "66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0"
    );
    let b2 = run_tool(
        &reg,
        "hash",
        &ToolInput::from_text("FerKit"),
        &[("algorithm", opt_s("blake2b"))],
    );
    assert_eq!(b2.text.len(), 128);
    let hmac_b2 = run_tool(
        &reg,
        "hash",
        &ToolInput::from_text("FerKit"),
        &[
            ("algorithm", opt_s("blake2b")),
            ("hmac_key", opt_s("secret-key")),
        ],
    );
    assert_eq!(hmac_b2.text.len(), 128);
    assert_ne!(b2.text, hmac_b2.text);
    for alg in ["crc32", "adler32", "murmur3", "keccak256"] {
        let out = run_tool(
            &reg,
            "hash",
            &ToolInput::from_text("123456789"),
            &[("algorithm", opt_s(alg))],
        );
        assert!(!out.text.is_empty(), "alg={alg}");
    }
    let luhn = run_tool(
        &reg,
        "hash",
        &ToolInput::from_text("79927398713"),
        &[("algorithm", opt_s("luhn"))],
    );
    assert_eq!(luhn.structured.as_ref().unwrap()["valid"], true);
    let ident = run_tool(
        &reg,
        "hash",
        &ToolInput::from_text("66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0"),
        &[("algorithm", opt_s("identify"))],
    );
    assert!(ident.text.contains("SHA-256") || ident.text.contains("SM3"));

    // 3. gzip-compress / gzip-decompress: brotli & zstd roundtrip
    let payload = "FerKit offline compression benchmark string ".repeat(8);
    for fmt in ["gzip", "zlib", "deflate", "brotli", "zstd"] {
        let comp = run_tool(
            &reg,
            "gzip-compress",
            &ToolInput::from_text(&payload),
            &[("format", opt_s(fmt))],
        );
        let decomp = run_tool(
            &reg,
            "gzip-decompress",
            &ToolInput::from_text(&comp.text),
            &[(
                "format",
                opt_s(if fmt == "brotli" { "brotli" } else { "auto" }),
            )],
        );
        assert_eq!(decomp.text, payload, "compression format={fmt}");
    }

    // 4. base64 Data URI encode & decode
    let duri = run_tool(
        &reg,
        "base64-encode",
        &ToolInput::from_text("{\"ok\":true}"),
        &[
            ("data_uri", opt_b(true)),
            ("mime_type", opt_s("application/json")),
        ],
    );
    assert!(duri.text.starts_with("data:application/json;base64,"));
    let back = run_tool(
        &reg,
        "base64-decode",
        &ToolInput::from_text(&duri.text),
        &[],
    );
    assert_eq!(back.text, "{\"ok\":true}");

    // 5. data-convert: XML, INI, Properties, Query String
    let xml_to_json = run_tool(
        &reg,
        "data-convert",
        &ToolInput::from_text("<root><item>alpha</item><item>beta</item></root>"),
        &[("from", opt_s("xml")), ("to", opt_s("json"))],
    );
    let parsed_xml: Value = serde_json::from_str(&xml_to_json.text).unwrap();
    assert_eq!(parsed_xml["root"]["item"][0], "alpha");

    let ini_to_json = run_tool(
        &reg,
        "data-convert",
        &ToolInput::from_text("[server]\nhost = 127.0.0.1\nport = 8080\n"),
        &[("from", opt_s("ini")), ("to", opt_s("json"))],
    );
    let parsed_ini: Value = serde_json::from_str(&ini_to_json.text).unwrap();
    assert_eq!(parsed_ini["server"]["host"], "127.0.0.1");

    let props_to_json = run_tool(
        &reg,
        "data-convert",
        &ToolInput::from_text("app.name=FerKit\napp.tools=78\n"),
        &[("from", opt_s("properties")), ("to", opt_s("json"))],
    );
    let parsed_props: Value = serde_json::from_str(&props_to_json.text).unwrap();
    assert_eq!(parsed_props["app"]["name"], "FerKit");

    let qs_to_json = run_tool(
        &reg,
        "data-convert",
        &ToolInput::from_text("foo=bar&num=42"),
        &[("from", opt_s("query")), ("to", opt_s("json"))],
    );
    let parsed_qs: Value = serde_json::from_str(&qs_to_json.text).unwrap();
    assert_eq!(parsed_qs["foo"], "bar");

    // 6. id-gen: NanoID, KSUID, Snowflake, ObjectId
    for kind in ["nanoid", "ksuid", "snowflake", "objectid"] {
        let out = run_tool(
            &reg,
            "id-gen",
            &ToolInput::Empty,
            &[("kind", opt_s(kind)), ("count", opt_i(2))],
        );
        assert_eq!(out.text.lines().count(), 2, "kind={kind}");
    }

    // 7. cron-explain: 6-field Quartz / AWS cron
    let quartz = run_tool(
        &reg,
        "cron-explain",
        &ToolInput::from_text("0 15 10 * * ?"),
        &[],
    );
    assert!(quartz.text.contains("next_runs") || quartz.structured.is_some());
}

#[test]
fn batch1_codecs_and_ciphers_roundtrip() {
    let reg = ToolRegistry::with_builtin_tools();

    // base-codec across all encodings
    for enc in [
        "base32",
        "base32hex",
        "base58",
        "base58check",
        "base62",
        "ascii85",
        "bech32",
    ] {
        let encoded = run_tool(
            &reg,
            "base-codec",
            &ToolInput::from_text("FerKit2026"),
            &[("encoding", opt_s(enc)), ("mode", opt_s("encode"))],
        );
        let decoded = run_tool(
            &reg,
            "base-codec",
            &ToolInput::from_text(&encoded.text),
            &[("encoding", opt_s(enc)), ("mode", opt_s("decode"))],
        );
        assert_eq!(decoded.text, "FerKit2026", "base-codec={enc}");
    }

    // text-binary: binary, decimal, hexdump, endian swap
    let bin = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text("Hi!"),
        &[("mode", opt_s("to-binary"))],
    );
    let from_bin = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text(&bin.text),
        &[("mode", opt_s("from-binary"))],
    );
    assert_eq!(from_bin.text, "Hi!");

    let dec = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text("AB"),
        &[("mode", opt_s("to-decimal"))],
    );
    assert_eq!(dec.text, "65 66");
    let from_dec = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text(&dec.text),
        &[("mode", opt_s("from-decimal"))],
    );
    assert_eq!(from_dec.text, "AB");

    let dump = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text("FerKit Hexdump"),
        &[("mode", opt_s("hexdump"))],
    );
    assert!(dump.text.contains("00000000"));
    assert!(dump.text.contains("FerKit"));

    let swap = run_tool(
        &reg,
        "text-binary",
        &ToolInput::from_text("01020304"),
        &[("mode", opt_s("swap-endian-32"))],
    );
    assert_eq!(swap.text.to_ascii_lowercase(), "04030201");

    // classic-cipher: ROT13, ROT47, Caesar, XOR, Morse, NATO
    let r13 = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text("Hello FerKit"),
        &[("mode", opt_s("rot13"))],
    );
    let r13_back = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text(&r13.text),
        &[("mode", opt_s("rot13"))],
    );
    assert_eq!(r13_back.text, "Hello FerKit");

    let xor_enc = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text("secret"),
        &[("mode", opt_s("xor-encrypt-hex")), ("key", opt_s("k9"))],
    );
    let xor_dec = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text(&xor_enc.text),
        &[("mode", opt_s("xor-decrypt-hex")), ("key", opt_s("k9"))],
    );
    assert_eq!(xor_dec.text, "secret");

    let morse = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text("SOS"),
        &[("mode", opt_s("morse-encode"))],
    );
    let morse_back = run_tool(
        &reg,
        "classic-cipher",
        &ToolInput::from_text(&morse.text),
        &[("mode", opt_s("morse-decode"))],
    );
    assert_eq!(morse_back.text, "SOS");

    // punycode-qp: Punycode, Quoted-Printable, RFC 2047
    let puny = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text("bücher.example.com"),
        &[("mode", opt_s("punycode-encode"))],
    );
    assert_eq!(puny.text, "xn--bcher-kva.example.com");
    let puny_back = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text(&puny.text),
        &[("mode", opt_s("punycode-decode"))],
    );
    assert_eq!(puny_back.text, "bücher.example.com");

    let qp = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text("Café = 100%"),
        &[("mode", opt_s("qp-encode"))],
    );
    let qp_back = run_tool(
        &reg,
        "punycode-qp",
        &ToolInput::from_text(&qp.text),
        &[("mode", opt_s("qp-decode"))],
    );
    assert_eq!(qp_back.text, "Café = 100%");

    // url-defang: defang <-> fang & strip trackers
    let defanged = run_tool(
        &reg,
        "url-defang",
        &ToolInput::from_text("https://evil.example.com/a?utm_source=x&ok=1 203.0.113.5"),
        &[("mode", opt_s("defang"))],
    );
    assert!(defanged.text.contains("hxxps[://]"));
    assert!(defanged.text.contains("[.]"));
    let fanged = run_tool(
        &reg,
        "url-defang",
        &ToolInput::from_text(&defanged.text),
        &[("mode", opt_s("fang"))],
    );
    assert!(fanged.text.contains("https://evil.example.com/a"));
    assert!(fanged.text.contains("203.0.113.5"));

    let stripped = run_tool(
        &reg,
        "url-defang",
        &ToolInput::from_text("https://ferkit.dev/docs?utm_source=x&fbclid=y&page=2"),
        &[("mode", opt_s("strip-trackers"))],
    );
    assert_eq!(stripped.text, "https://ferkit.dev/docs?page=2");
}

#[test]
fn batch1_data_and_text_tools() {
    let reg = ToolRegistry::with_builtin_tools();

    // json-diff: semantic summary & RFC 6902 patch
    let patch = run_tool(
        &reg,
        "json-diff",
        &ToolInput::from_pair(
            r#"{"a":1,"b":2,"nested":{"x":true}}"#,
            r#"{"a":1,"b":3,"c":4,"nested":{"x":false}}"#,
        ),
        &[("format", opt_s("json-patch"))],
    );
    let ops: Value = serde_json::from_str(&patch.text).unwrap();
    assert!(ops.as_array().unwrap().len() >= 3);

    // json-schema-validate: valid and invalid instances
    let schema = r#"{
        "type": "object",
        "required": ["email", "age"],
        "properties": {
            "email": { "type": "string", "format": "email" },
            "age": { "type": "integer", "minimum": 18 }
        }
    }"#;
    let ok_val = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"{"email":"dev@ferkit.dev","age":25}"#, schema),
        &[],
    );
    assert_eq!(ok_val.structured.as_ref().unwrap()["valid"], true);

    let bad_val = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"{"email":"not-an-email","age":10}"#, schema),
        &[],
    );
    assert_eq!(bad_val.structured.as_ref().unwrap()["valid"], false);
    assert!(
        bad_val.structured.as_ref().unwrap()["error_count"]
            .as_u64()
            .unwrap()
            >= 2
    );

    // html-to-markdown
    let md = run_tool(
        &reg,
        "html-to-markdown",
        &ToolInput::from_text("<h1>Title</h1><p>Hello <strong>world</strong> and <a href=\"https://ferkit.dev\">docs</a>.</p>"),
        &[],
    );
    assert!(md.text.contains("# Title"));
    assert!(md.text.contains("**world**"));
    assert!(md.text.contains("[docs](https://ferkit.dev)"));

    // code-format: CSS & JS pretty / minify
    let pretty_css = run_tool(
        &reg,
        "code-format",
        &ToolInput::from_text("body{color:red;margin:0}"),
        &[("language", opt_s("css")), ("mode", opt_s("pretty"))],
    );
    assert!(pretty_css.text.contains('\n'));
    let min_css = run_tool(
        &reg,
        "code-format",
        &ToolInput::from_text(&pretty_css.text),
        &[("language", opt_s("css")), ("mode", opt_s("minify"))],
    );
    assert!(!min_css.text.contains('\n'));

    // table-convert: JSON -> Markdown -> CSV
    let md_tbl = run_tool(
        &reg,
        "table-convert",
        &ToolInput::from_text(r#"[{"name":"Alice","score":99},{"name":"Bob","score":85}]"#),
        &[("from", opt_s("json")), ("to", opt_s("markdown"))],
    );
    assert!(md_tbl.text.contains("| name"));
    let csv_tbl = run_tool(
        &reg,
        "table-convert",
        &ToolInput::from_text(&md_tbl.text),
        &[("from", opt_s("markdown")), ("to", opt_s("csv"))],
    );
    assert!(csv_tbl.text.contains("Alice,99"));

    // list-compare
    let cmp = run_tool(
        &reg,
        "list-compare",
        &ToolInput::from_pair("a\nb\nc\n", "b\nc\nd\n"),
        &[("operation", opt_s("intersection"))],
    );
    assert_eq!(cmp.text.trim(), "b\nc");

    // list-convert
    let sql_in = run_tool(
        &reg,
        "list-convert",
        &ToolInput::from_text("u1\nu2\nu3\n"),
        &[("preset", opt_s("sql-in"))],
    );
    assert_eq!(sql_in.text, "IN ('u1', 'u2', 'u3')");

    // text-extract
    let extracted = run_tool(
        &reg,
        "text-extract",
        &ToolInput::from_text("ping 10.0.0.1 and 192.168.1.5 email a@b.co"),
        &[("target", opt_s("ipv4"))],
    );
    assert!(extracted.text.contains("10.0.0.1"));
    assert!(extracted.text.contains("192.168.1.5"));

    // text-clean
    let no_ansi = run_tool(
        &reg,
        "text-clean",
        &ToolInput::from_text("\x1b[31mERROR\x1b[0m ok"),
        &[("mode", opt_s("strip-ansi"))],
    );
    assert_eq!(no_ansi.text, "ERROR ok");

    let masked = run_tool(
        &reg,
        "text-clean",
        &ToolInput::from_text("contact user@example.com"),
        &[("mode", opt_s("mask-pii"))],
    );
    assert!(!masked.text.contains("user@example.com"));
}

#[test]
fn batch2_crypto_ops_and_media_tools() {
    let reg = ToolRegistry::with_builtin_tools();

    // keygen -> pem-jwk -> jwk-to-pem roundtrip (Ed25519 & ECDSA P-256)
    for alg in ["ed25519", "ecdsa-p256"] {
        let kp = run_tool(
            &reg,
            "keygen",
            &ToolInput::Empty,
            &[("algorithm", opt_s(alg)), ("output", opt_s("json"))],
        );
        let kp_json: Value = serde_json::from_str(&kp.text).unwrap();
        let pub_pem = kp_json["public_key_pem"].as_str().unwrap();

        let jwk = run_tool(
            &reg,
            "pem-jwk",
            &ToolInput::from_text(pub_pem),
            &[("mode", opt_s("pem-to-jwk"))],
        );
        let jwk_val: Value = serde_json::from_str(&jwk.text).unwrap();
        assert!(jwk_val["kty"].is_string(), "alg={alg}");

        let pem_back = run_tool(
            &reg,
            "pem-jwk",
            &ToolInput::from_text(&jwk.text),
            &[("mode", opt_s("jwk-to-pem"))],
        );
        assert!(
            pem_back.text.contains("BEGIN PUBLIC KEY"),
            "alg={alg}: {}",
            pem_back.text
        );
    }

    // basic-auth roundtrip (passing full encoded text directly to decode verifies Swap & Flip!)
    let ba_enc = run_tool(
        &reg,
        "basic-auth",
        &ToolInput::from_text("alice:s3cr3t"),
        &[("mode", opt_s("encode"))],
    );
    let header = ba_enc.structured.as_ref().unwrap()["header"]
        .as_str()
        .unwrap();
    assert!(header.starts_with("Authorization: Basic "));
    let ba_dec = run_tool(
        &reg,
        "basic-auth",
        &ToolInput::from_text(&ba_enc.text),
        &[("mode", opt_s("decode"))],
    );
    let ba_dec_json: Value = serde_json::from_str(&ba_dec.text).unwrap();
    assert_eq!(ba_dec_json["username"], "alice");
    assert_eq!(ba_dec_json["password"], "s3cr3t");

    // password-gen: password, BIP-39 12-word mnemonic, audit
    let bip39 = run_tool(
        &reg,
        "password-gen",
        &ToolInput::Empty,
        &[("mode", opt_s("bip39-12"))],
    );
    assert_eq!(bip39.structured.as_ref().unwrap()["word_count"], 12);
    let audit = run_tool(
        &reg,
        "password-gen",
        &ToolInput::from_text("Tr0ub4dor&3!FerKit"),
        &[("mode", opt_s("audit"))],
    );
    assert!(
        audit.structured.as_ref().unwrap()["effective_entropy_bits"]
            .as_f64()
            .unwrap()
            > 60.0
    );

    // kdf-derive: PBKDF2, HKDF, Scrypt, Argon2id
    for alg in ["pbkdf2-sha256", "hkdf-sha256", "scrypt", "argon2id"] {
        let out = run_tool(
            &reg,
            "kdf-derive",
            &ToolInput::from_text("ferkit-secret"),
            &[
                ("algorithm", opt_s(alg)),
                ("salt", opt_s("saltsaltsalt")),
                ("iterations", opt_i(1000)),
                ("length", opt_i(32)),
            ],
        );
        let v = out.structured.as_ref().unwrap();
        assert_eq!(v["derived_hex"].as_str().unwrap().len(), 64, "kdf={alg}");
    }

    // id-inspect: UUID v7, ObjectId, Snowflake
    let id_v7 = run_tool(
        &reg,
        "id-inspect",
        &ToolInput::from_text("01941f2e-7b20-7a4b-9e6c-4a3b2c1d0e9f"),
        &[],
    );
    let id_json = id_v7.structured.as_ref().unwrap();
    assert_eq!(id_json["kind"], "uuid");
    assert_eq!(id_json["version"], 7);

    // docker-compose: run -> compose -> run
    let compose = run_tool(
        &reg,
        "docker-compose",
        &ToolInput::from_text("docker run -d --name cache -p 6379:6379 -e FOO=bar redis:7"),
        &[("mode", opt_s("run-to-compose"))],
    );
    assert!(compose.text.contains("image: redis:7"));
    let back_run = run_tool(
        &reg,
        "docker-compose",
        &ToolInput::from_text(&compose.text),
        &[("mode", opt_s("compose-to-run"))],
    );
    assert!(back_run.text.contains("docker run"));
    assert!(back_run.text.contains("redis:7"));

    // net-lookup: IPv4, IP range -> CIDR, port lookup
    let range = run_tool(
        &reg,
        "net-lookup",
        &ToolInput::from_text("10.0.0.0 - 10.0.0.255"),
        &[("mode", opt_s("ip-range-cidr"))],
    );
    assert!(range.text.contains("10.0.0.0/24"));

    let port = run_tool(
        &reg,
        "net-lookup",
        &ToolInput::from_text("5432"),
        &[("mode", opt_s("port-lookup"))],
    );
    assert!(port.text.to_ascii_lowercase().contains("postgres"));

    // math-bitwise: math expr, bitwise, ieee754, roman
    let math = run_tool(
        &reg,
        "math-bitwise",
        &ToolInput::from_text("(2^10 + sqrt(144)) * 2"),
        &[("mode", opt_s("expr"))],
    );
    assert_eq!(math.structured.as_ref().unwrap()["formatted"], "2072");

    let bw = run_tool(
        &reg,
        "math-bitwise",
        &ToolInput::from_text("(0xFF << 8) | 0x0F"),
        &[("mode", opt_s("bitwise"))],
    );
    assert_eq!(bw.structured.as_ref().unwrap()["u64"], 0xff0f);

    let rom = run_tool(
        &reg,
        "math-bitwise",
        &ToolInput::from_text("2026"),
        &[("mode", opt_s("roman"))],
    );
    assert!(rom.text.contains("MMXXVI"));

    // cheatsheet
    let cs = run_tool(
        &reg,
        "cheatsheet",
        &ToolInput::from_text("rebase"),
        &[("topic", opt_s("git"))],
    );
    assert!(cs.text.to_ascii_lowercase().contains("rebase"));

    // barcode-gen: Code128 & EAN-13
    let bc128 = run_tool(
        &reg,
        "barcode-gen",
        &ToolInput::from_text("FERKIT-78"),
        &[("symbology", opt_s("code128")), ("format", opt_s("svg"))],
    );
    assert!(bc128.text.starts_with("<svg"));

    let ean = run_tool(
        &reg,
        "barcode-gen",
        &ToolInput::from_text("400638133393"),
        &[("symbology", opt_s("ean13")), ("format", opt_s("svg"))],
    );
    assert!(ean.text.contains("4006381333931"));

    // svg-placeholder
    let svg = run_tool(
        &reg,
        "svg-placeholder",
        &ToolInput::from_text("FerKit Preview"),
        &[("width", opt_i(400)), ("height", opt_i(200))],
    );
    assert!(svg.text.contains("width=\"400\""));
    assert!(svg.text.contains("FerKit Preview"));

    // qr-generate (png-data-uri) -> qr-decode & image-inspect (inspect + strip-exif/resize)
    let qr_png = run_tool(
        &reg,
        "qr-generate",
        &ToolInput::from_text("https://ferkit.dev/v2"),
        &[("render", opt_s("png-data-uri"))],
    );
    assert!(qr_png.text.starts_with("data:image/png;base64,"));

    let qr_decoded = run_tool(&reg, "qr-decode", &ToolInput::from_text(&qr_png.text), &[]);
    assert_eq!(qr_decoded.text, "https://ferkit.dev/v2");

    let img_info = run_tool(
        &reg,
        "image-inspect",
        &ToolInput::from_text(&qr_png.text),
        &[("mode", opt_s("inspect"))],
    );
    let img_json: Value = serde_json::from_str(&img_info.text).unwrap();
    assert_eq!(img_json["mime_type"], "image/png");
    assert!(img_json["width"].as_u64().unwrap() > 0);

    let img_reencoded = run_tool(
        &reg,
        "image-inspect",
        &ToolInput::from_text(&qr_png.text),
        &[("mode", opt_s("strip-to-webp")), ("max_width", opt_i(128))],
    );
    assert!(img_reencoded.text.starts_with("data:image/webp;base64,"));
}

#[test]
fn real_user_audit_regressions_utf8_smart_detect_qr_roundtrip_and_pii() {
    use ferkit_core::SmartDetector;

    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    // 1. Multibyte UTF-8 (CJK & emoji) must NEVER panic in SmartDetector or any of the 78 tools
    let tricky_utf8 = [
        "今天下午三点开会讨论发布计划，记得带上笔记本。",
        "🚀🔥🎉✨💡",
        "#中",
        "#中文",
        "Bearer 中文测试",
        "a🚀b🔥c中文",
    ];
    for sample in tricky_utf8 {
        let _ = SmartDetector::detect(&reg, sample);
        for tool in reg.list() {
            let input = if tool.is_two_pane() {
                ToolInput::from_pair(sample, "右侧中文对比 🚀")
            } else {
                ToolInput::from_text(sample)
            };
            let _ = tool.execute(&input, &ToolOptions::new(), &cancel);
        }
    }

    // 2. SmartDetector: HTML5 must route to `html-to-markdown` (not `xml-format` which fails on `<br>`),
    //    real XML still routes to `xml-format`, and JWK JSON ranks `pem-jwk` above `json-format`.
    let html_top = SmartDetector::detect(
        &reg,
        "<!DOCTYPE html><html><body><h1>Hi</h1><p>Hello<br>World</p></body></html>",
    );
    assert_eq!(
        html_top.first().map(|m| m.tool_id),
        Some("html-to-markdown"),
        "HTML5 doc should match html-to-markdown, got: {html_top:?}"
    );
    assert!(
        !html_top.iter().any(|m| m.tool_id == "xml-format"),
        "HTML5 doc must not be detected as strict xml-format"
    );

    let xml_top = SmartDetector::detect(
        &reg,
        r#"<?xml version="1.0"?><catalog><book id="1"><title>Rust</title></book></catalog>"#,
    );
    assert_eq!(xml_top.first().map(|m| m.tool_id), Some("xml-format"));

    let jwk_top = SmartDetector::detect(
        &reg,
        r#"{"kty":"OKP","crv":"Ed25519","x":"CTyglThO0gwmBqrHixLIHJ2tEK8ww4F_231E1VjGudM"}"#,
    );
    assert_eq!(jwk_top.first().map(|m| m.tool_id), Some("pem-jwk"));

    // 3. qr-generate -> qr-decode roundtrip across ALL 3 render modes (unicode, svg, png-data-uri)
    for render_mode in ["unicode", "svg", "png-data-uri"] {
        let qr = run_tool(
            &reg,
            "qr-generate",
            &ToolInput::from_text("https://ferkit.dev/roundtrip"),
            &[("render", opt_s(render_mode))],
        );
        let decoded = run_tool(&reg, "qr-decode", &ToolInput::from_text(&qr.text), &[]);
        assert_eq!(
            decoded.text.trim(),
            "https://ferkit.dev/roundtrip",
            "qr-decode failed on qr-generate render={render_mode}"
        );
    }

    // 4. basic-auth bidirectional Swap & Flip: encode -> decode -> encode
    let enc1 = run_tool(
        &reg,
        "basic-auth",
        &ToolInput::from_text("alice:s3cr3t"),
        &[("mode", opt_s("encode"))],
    );
    let dec1 = run_tool(
        &reg,
        "basic-auth",
        &ToolInput::from_text(&enc1.text),
        &[("mode", opt_s("decode"))],
    );
    assert!(dec1.text.contains("\"username\": \"alice\""));
    let enc2 = run_tool(
        &reg,
        "basic-auth",
        &ToolInput::from_text(&dec1.text),
        &[("mode", opt_s("encode"))],
    );
    assert!(
        enc2.text
            .starts_with("Authorization: Basic YWxpY2U6czNjcjN0"),
        "expected decode JSON -> encode roundtrip, got: {}",
        enc2.text
    );

    // 5. text-clean mask-pii redacts Chinese mobile phone numbers alongside email & IP
    let masked = run_tool(
        &reg,
        "text-clean",
        &ToolInput::from_text("Phone: 13812345678 / +86 13912345678, Email: a@b.dev, IP: 10.0.0.1"),
        &[("mode", opt_s("mask-pii"))],
    );
    assert!(!masked.text.contains("13812345678"));
    assert!(!masked.text.contains("13912345678"));
    assert!(masked.text.contains("[REDACTED_PHONE]"));
    assert!(masked.text.contains("[REDACTED_EMAIL]"));
    assert!(masked.text.contains("[REDACTED_IP]"));

    // 6. table-convert: East Asian / CJK / Japanese / Korean / ASCII display-width alignment
    let cjk_csv = "姓名,城市,角色\n张三,北京,工程师\nAlice,Tokyo,Dev\n김철수,서울,개발자";
    for to_fmt in ["markdown", "ascii", "unicode"] {
        let out = run_tool(
            &reg,
            "table-convert",
            &ToolInput::from_text(cjk_csv),
            &[("from", opt_s("csv")), ("to", opt_s(to_fmt))],
        );
        let lines: Vec<&str> = out.text.lines().collect();
        assert!(
            lines.len() >= 5,
            "table-convert {to_fmt} should produce rows"
        );
        // Verify visual display width of every row matches exactly (accounting for 2-cell CJK chars)
        let visual_width = |line: &str| -> usize {
            line.chars()
                .map(|c| {
                    let u = c as u32;
                    if matches!(u, 0x3000..=0x30FF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xFF01..=0xFF60)
                    {
                        2
                    } else {
                        1
                    }
                })
                .sum()
        };
        let expected_w = visual_width(lines[0]);
        for (idx, line) in lines.iter().enumerate() {
            assert_eq!(
                visual_width(line),
                expected_w,
                "table-convert {to_fmt} row {idx} misaligned:\n{}",
                out.text
            );
        }
    }
}

#[test]
fn json_schema_path_and_patch_standard_compliance_regressions() {
    let reg = ToolRegistry::with_builtin_tools();

    // json-schema-validate: uniqueItems compares objects independent of key order
    // (regression for serde_json preserve_order + serialized-string comparison).
    let duplicate_objects = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(
            r#"[{"a":1,"b":2},{"b":2,"a":1}]"#,
            r#"{"type":"array","uniqueItems":true}"#,
        ),
        &[("output", opt_s("json"))],
    );
    let parsed: Value = serde_json::from_str(&duplicate_objects.text).unwrap();
    assert_eq!(parsed["valid"], false);
    assert_eq!(parsed["error_count"], 1);
    assert_eq!(parsed["errors"][0]["keyword"], "uniqueItems");

    // Modern 2020-12 keywords: if/then/else, dependentRequired, propertyNames,
    // contains/minContains and unevaluatedProperties.
    let modern_schema = r#"{
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "kind": { "type": "string" },
            "card": { "type": "string" }
        },
        "if": { "properties": { "kind": { "const": "card" } }, "required": ["kind"] },
        "then": { "required": ["card"] },
        "dependentRequired": { "card": ["kind"] },
        "propertyNames": { "pattern": "^[a-z]+$" },
        "unevaluatedProperties": false
    }"#;
    let modern_ok = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"{"kind":"card","card":"1234"}"#, modern_schema),
        &[],
    );
    assert_eq!(modern_ok.structured.as_ref().unwrap()["valid"], true);

    let modern_bad = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"{"kind":"card","Bad":1}"#, modern_schema),
        &[("output", opt_s("json"))],
    );
    let bad_json: Value = serde_json::from_str(&modern_bad.text).unwrap();
    assert_eq!(bad_json["valid"], false);
    let bad_keywords: Vec<&str> = bad_json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["keyword"].as_str())
        .collect();
    assert!(
        bad_keywords.contains(&"propertyNames") || bad_keywords.contains(&"unevaluatedProperties"),
        "expected modern keyword errors, got {bad_keywords:?}"
    );
    assert!(bad_keywords.contains(&"required") || bad_keywords.contains(&"if"));

    let dependent_bad = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(
            r#"{"a":1}"#,
            r#"{"type":"object","dependentRequired":{"a":["b"]}}"#,
        ),
        &[],
    );
    assert_eq!(dependent_bad.structured.as_ref().unwrap()["valid"], false);

    let contains_ok = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(
            r#"[1,5,6]"#,
            r#"{"type":"array","contains":{"type":"integer","minimum":5},"minContains":2}"#,
        ),
        &[],
    );
    assert_eq!(contains_ok.structured.as_ref().unwrap()["valid"], true);
    let contains_bad = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(
            r#"[1,5]"#,
            r#"{"type":"array","contains":{"type":"integer","minimum":5},"minContains":2}"#,
        ),
        &[],
    );
    assert_eq!(contains_bad.structured.as_ref().unwrap()["valid"], false);

    // In-schema $dynamicAnchor / $dynamicRef resolves offline.
    let dynamic_schema = r##"{
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://ferkit.dev/schema/dynamic",
        "$defs": {
            "item": { "$dynamicAnchor": "node", "type": "number" }
        },
        "type": "array",
        "items": { "$dynamicRef": "#node" }
    }"##;
    let dynamic_ok = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"[1,2.5]"#, dynamic_schema),
        &[],
    );
    assert_eq!(dynamic_ok.structured.as_ref().unwrap()["valid"], true);
    let dynamic_bad = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(r#"["x"]"#, dynamic_schema),
        &[],
    );
    assert_eq!(dynamic_bad.structured.as_ref().unwrap()["valid"], false);

    // Draft-07 auto-detection (boolean exclusiveMinimum).
    let draft7_bad = run_tool(
        &reg,
        "json-schema-validate",
        &ToolInput::from_pair(
            r#"{"n":5}"#,
            r#"{"$schema":"http://json-schema.org/draft-07/schema#","properties":{"n":{"type":"number","exclusiveMinimum":5}}}"#,
        ),
        &[],
    );
    assert_eq!(draft7_bad.structured.as_ref().unwrap()["valid"], false);

    // Remote $ref must fail offline instead of fetching http(s) resources.
    let schema_tool = reg.get("json-schema-validate").unwrap();
    let schema_opts = ToolOptions::from_defaults(&schema_tool.options_schema());
    let remote_err = schema_tool
        .execute(
            &ToolInput::from_pair("{}", r#"{"$ref":"https://example.com/never-fetch.json"}"#),
            &schema_opts,
            &CancellationToken::new(),
        )
        .expect_err("remote $ref must not resolve offline");
    assert!(!remote_err.to_string().is_empty());

    // json-path: RFC 9535 evaluation with located paths, shorthand root, and filter syntax.
    let path_doc = r#"{"store":{"books":[{"title":"Rust","price":35},{"title":"Go","price":20}],"tag-list":["a"]}}"#;
    let located = run_tool(
        &reg,
        "json-path",
        &ToolInput::from_text(path_doc),
        &[
            ("expression", opt_s("$.store.books[?@.price < 30]")),
            ("include_paths", opt_b(true)),
        ],
    );
    let located_json: Value = serde_json::from_str(&located.text).unwrap();
    assert_eq!(located_json.as_array().unwrap().len(), 1);
    assert_eq!(located_json[0]["path"], "$.store.books[1]");
    assert_eq!(located_json[0]["value"]["title"], "Go");
    assert_eq!(located.structured.as_ref().unwrap()["match_count"], 1);

    let shorthand = run_tool(
        &reg,
        "json-path",
        &ToolInput::from_text(path_doc),
        &[("expression", opt_s("store.books[*].title"))],
    );
    let shorthand_json: Value = serde_json::from_str(&shorthand.text).unwrap();
    assert_eq!(shorthand_json, serde_json::json!(["Rust", "Go"]));

    // json-patch-apply: test/copy/move ops plus structured metadata.
    let patched = run_tool(
        &reg,
        "json-patch-apply",
        &ToolInput::from_pair(
            r#"{"a":1,"b":{"c":2},"list":[1,2]}"#,
            r#"[
                {"op":"test","path":"/a","value":1},
                {"op":"copy","from":"/a","path":"/a_copy"},
                {"op":"move","from":"/b/c","path":"/c_moved"},
                {"op":"add","path":"/list/1","value":9},
                {"op":"remove","path":"/list/0"}
            ]"#,
        ),
        &[("mode", opt_s("rfc6902")), ("indent", opt_i(4))],
    );
    let patched_json: Value = serde_json::from_str(&patched.text).unwrap();
    assert_eq!(patched_json["a"], 1);
    assert_eq!(patched_json["a_copy"], 1);
    assert_eq!(patched_json["c_moved"], 2);
    assert_eq!(patched_json["list"], serde_json::json!([9, 2]));
    assert_eq!(patched.structured.as_ref().unwrap()["mode"], "rfc6902");
    assert_eq!(patched.structured.as_ref().unwrap()["ops_applied"], 5);
    assert_eq!(patched.structured.as_ref().unwrap()["result"], patched_json);
    assert!(patched.text.contains("\n    \"a\""));

    // Failed RFC 6902 operations are rejected with the failing operation index.
    let patch_tool = reg.get("json-patch-apply").unwrap();
    let patch_opts = ToolOptions::from_defaults(&patch_tool.options_schema());
    let patch_err = patch_tool
        .execute(
            &ToolInput::from_pair(
                r#"{"a":1}"#,
                r#"[{"op":"replace","path":"/a","value":2},{"op":"test","path":"/a","value":1}]"#,
            ),
            &patch_opts,
            &CancellationToken::new(),
        )
        .expect_err("failing test op must error");
    assert!(patch_err.to_string().contains("patch op #1"));
}
