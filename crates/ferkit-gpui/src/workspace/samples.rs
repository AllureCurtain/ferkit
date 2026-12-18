//! Curated default sample inputs shown when a user selects a tool with an empty buffer.

use crate::theme::PIPELINE_TARGET_ID;

/// Valid self-signed X.509 certificate for `demo.ferkit.local` (2026–2036, RSA-2048).
const SAMPLE_X509_PEM: &str = "\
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

/// Valid Ed25519 SPKI public key PEM for `pem-jwk` default sample.
const SAMPLE_ED25519_PUBLIC_PEM: &str = "\
-----BEGIN PUBLIC KEY-----\n\
MCowBQYDK2VwAyEACTyglThO0gwmBqrHixLIHJ2tEK8ww4F/231E1VjGudM=\n\
-----END PUBLIC KEY-----";

/// Valid 264×264 grayscale PNG QR code encoding `https://ferkit.dev` for `qr-decode` and `image-inspect`.
const SAMPLE_QR_PNG_DATA_URI: &str = "\
data:image/png;base64,\
iVBORw0KGgoAAAANSUhEUgAAAQgAAAEICAAAAACGnTUjAAAFhUlEQVR4Ae3AA6AkWZbG8f937o3IzKdyS2Oubdu2bdu2bdu2bWmMnpZKr54yMyLu+Xa3anqmhztr1a+aqwCCqwAIrgIguAqA4CoAgqsACK4CILgKgOAqAIKrAAiuAiC4CoDgKgCCqwAIrgIguAqA4CoAgqsACK4CILgKgOAqAIKrAAiuAiC4CoDgKgCCqwAIrgIguAqA4CoAgqsACK4CILgKgMq/QPzbmCvEC2euEFeYF07825gXiuAqAIKrAAiuAiC4CoDgKgCCqwAIrgKg8iIyLxrx/JkXzjx/4grznMyLRrxICK4CILgKgOAqAIKrAAiuAiC4CoDgKgAq/0ri+TP/OuL5M1eIK8wLJ54/869CcBUAwVUABFcBEFwFQHAVAMFVAARXAVD5T2auEM/JPH/iCnOFuML8pyK4CoDgKgCCqwAIrgIguAqA4CoAgqsAqPwnEy8a8d+K4CoAgqsACK4CILgKgOAqAIKrAAiuAqDyr2T+dcwV4grznMS/j/kPQXAVAMFVAARXARBcBUBwFQDBVQAEVwFQeRGJfxtxhblCXGGek7lCvGjEfyiCqwAIrgIguAqA4CoAgqsACK4CILgKgMq/wPz7mCvE82f+dcx/CoKrAAiuAiC4CoDgKgCCqwAIrgIguAqAyr9AXGGek/iPIZ4/8ZzEFeY5iSvMFeL5My8UwVUABFcBEFwFQHAVAMFVAARXARBcBYDMv424wrxw4grzohHPyTx/4kVjXiQEVwEQXAVAcBUAwVUABFcBEFwFQHAVAJV/gXjhxL+OuML824grzHMSV5jnJK4wLxTBVQAEVwEQXAVAcBUAwVUABFcBEFwFQOVfYK4QV5jnJJ6Tef7EFeYK8ZzMv464wjwn8W9CcBUAwVUABFcBEFwFQHAVAMFVAARXAVD5F4jnJK4wV5grxBXiOZkXzlwhnpO5QlxhXjjz/IkXCcFVAARXARBcBUBwFQDBVQAEVwEQXAVA5UVkXjTmRWOuEFeY5ySuMFeIK8xzEleY5ySuMC8SgqsACK4CILgKgOAqAIKrAAiuAiC4CgCZF048J3OFuMJcIZ6TuUJcYa4QV5jnTzx/5gpxhblCvGjMC0VwFQDBVQAEVwEQXAVAcBUAwVUABFcBUHkRmSvEFeYK8ZzMFeIK88KJ5888f+YKcYW5Qjwnc4V4kRBcBUBwFQDBVQAEVwEQXAVAcBUAwVUAVP6DiReNeE7mOYkXjbjCXCGuEFeYFwnBVQAEVwEQXAVAcBUAwVUABFcBEFwFQOVfYJ6TeU7mhRMvnHnRmOdP/IcguAqA4CoAgqsACK4CILgKgOAqAIKrAKj8C8S/jXlO5gpxhblCPH/mCvGcxBXm+TPPSVxhXiiCqwAIrgIguAqA4CoAgqsACK4CILgKgMqLyLxoxPMnnpO4wlwhrjBXiOfP/OuYFwnBVQAEVwEQXAVAcBUAwVUABFcBEFwFQOVfSTx/5oUzV4h/G/FvI64wLxTBVQAEVwEQXAVAcBUAwVUABFcBEFwFQOW/iblC/NuYF078qxBcBUBwFQDBVQAEVwEQXAVAcBUAwVUAVP6TmSvEFeYKcYW5QrxozHMS/yEIrgIguAqA4CoAgqsACK4CILgKgOAqACr/SubfRzwn8fyZ5ySek3hO5grxb0JwFQDBVQAEVwEQXAVAcBUAwVUABFcBUHkRiX8bcYV5TuJFI64wz8k8J3GFeU7iRUJwFQDBVQAEVwEQXAVAcBUAwVUABFcBIHMVQHAVAMFVAARXARBcBUBwFQDBVQAEVwEQXAVAcBUAwVUABFcBEFwFQHAVAMFVAARXARBcBUBwFQDBVQAEVwEQXAVAcBUAwVUABFcBEFwFQHAVAMFVAARXARBcBUBwFQDBVQAEVwHwjx+rdzu/OQfcAAAAAElFTkSuQmCC";

/// Default `(left, right)` sample inputs shown when a tool is selected with an empty editor.
pub fn sample_input_for_tool(tool_id: &str) -> (&'static str, &'static str) {
    match tool_id {
        PIPELINE_TARGET_ID => (
            "eyJ1c2VyIjoieWFvIiwicm9sZXMiOlsicnVzdCIsImdwdWkiXSwiZnBzIjoxMjB9%0A",
            "",
        ),
        "json-format" => (
            r#"{"name":"FerKit","engine":"GPUI","fast":true,"tools":["json","diff","jwt","mcp"]}"#,
            "",
        ),
        "json-query" => (
            r#"{"items":[{"name":"ferkit-core","ms":0.13},{"name":"ferkit-bench","ms":75.8}]}"#,
            "",
        ),
        "data-convert" => (
            r#"{"service":"ferkit","version":"0.1.0","offline":true}"#,
            "",
        ),
        "binary-codec" => (
            r#"{"event":"order.paid","order_id":"ord_9001","amount_cents":2999,"ok":true}"#,
            "",
        ),
        "json-schema-gen" => (
            r#"{"orderId":"ord_2026_01","amountCents":4900,"paid":true,"items":[{"sku":"ferkit-pro","qty":1}]}"#,
            "",
        ),
        "env-convert" => (
            "# FerKit Service Configuration\nAPP_ENV=production\nHTTP_PORT=8080\nDATABASE_URL=\"postgres://ferkit@localhost:5432/core\"\nSTRIPE_WEBHOOK_SECRET=whsec_live_example_12345",
            "",
        ),
        "text-diff" => (
            "fn main() {\n    println!(\"hello world\");\n    let version = 1;\n}\n",
            "fn main() {\n    println!(\"hello ferkit\");\n    let version = 2;\n    println!(\"gpu ready\");\n}\n",
        ),
        "jwt-decode" => (
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkZlcktpdCBEZXYiLCJpYXQiOjE3MzQzNjAwMDAsImV4cCI6MTg5MzQ1NjAwMH0.7M9p3u7s_5S_8rX9N6F1Z3kY-p1Q2w3E4r5T6y7U8i9",
            "",
        ),
        "jwt-sign" => (
            "{\n  \"sub\": \"usr_ferkit_01\",\n  \"email\": \"dev@ferkit.dev\",\n  \"roles\": [\"admin\", \"billing\"]\n}",
            "",
        ),
        "password-hash" => ("correct-horse-battery-staple", ""),
        "aes-gcm" => (
            "{\"merchant\":\"ferkit\",\"api_key\":\"rk_live_987654321\"}",
            "",
        ),
        "totp" => (
            "otpauth://totp/FerKit:dev@ferkit.dev?secret=JBSWY3DPEHPK3PXP&issuer=FerKit&digits=6&period=30",
            "",
        ),
        "webhook-verify" => (
            r#"{"id":"evt_1QFerKit01","object":"event","type":"checkout.session.completed","data":{"amount_total":4900,"currency":"usd"}}"#,
            "",
        ),
        "x509-decode" => (SAMPLE_X509_PEM, ""),
        "base64-encode" => ("FerKit offline Rust + GPUI toolbox", ""),
        "base64-decode" => ("RmVyS2l0IG9mZmxpbmUgUnVzdCArIEdQVUkgdG9vbGJveA==", ""),
        "url-encode" => (
            "https://example.com/search?q=ferkit rust+gpui&lang=zh-CN",
            "",
        ),
        "url-decode" => (
            "https%3A%2F%2Fexample.com%2Fsearch%3Fq%3Dferkit%20rust%2Bgpui",
            "",
        ),
        "hex-encode" => ("FerKit", ""),
        "hex-decode" => ("4665724b6974", ""),
        "html-encode" => ("<button class=\"btn\">FerKit & GPUI</button>", ""),
        "html-decode" => (
            "&lt;button class=&quot;btn&quot;&gt;FerKit &amp; GPUI&lt;/button&gt;",
            "",
        ),
        "unicode-escape" => ("FerKit 极速百宝箱 🚀", ""),
        "unicode-unescape" => (r"FerKit 极速百宝箱 🚀", ""),
        "gzip-compress" => (r#"{"event":"checkout","sdk":"ferkit","ok":true}"#, ""),
        "gzip-decompress" => (
            "H4sIAGO/I2sAA6tWSi1LzStRslJKzkhNzs4vLVHSUSpOyQYKpKUWZWeCuPlAXklRaWotANzOqIotAAAA",
            "",
        ),
        "string-escape" => ("line 1: \"hello\"\nline 2: 'ferkit'", ""),
        "url-parse" => (
            "https://api.ferkit.dev:8443/v1/tools?q=rust+gpui&mode=offline#top",
            "",
        ),
        "curl-parse" => (
            "curl -X POST https://api.ferkit.dev/v1/charge -H 'Authorization: Bearer sk_test_123' -H 'Content-Type: application/json' -d '{\"amount\":1999,\"currency\":\"USD\"}'",
            "",
        ),
        "ip-cidr" => ("192.168.10.42/24", ""),
        "http-status" => ("429", ""),
        "http-headers" => (
            "HTTP/2 200\ncontent-type: application/json; charset=utf-8\ncache-control: no-store\naccess-control-allow-origin: *\nset-cookie: session_id=fk_live_98a7b6c5; Path=/; Secure; HttpOnly; SameSite=Lax",
            "",
        ),
        "user-agent" => (
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_6_1) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            "",
        ),
        "sql-format" => (
            "select u.id, u.email, count(o.id) as total_orders from users u left join orders o on o.user_id = u.id where u.active = true group by u.id order by total_orders desc limit 20;",
            "",
        ),
        "xml-format" => (
            "<?xml version=\"1.0\"?><toolbox name=\"FerKit\"><engine>GPUI</engine><fps>120</fps></toolbox>",
            "",
        ),
        "markdown-html" => (
            "# FerKit Architecture\n\n> Offline, deterministic, GPU-accelerated developer toolbox.\n\n## Core Features\n- Zero-copy `Rope` text buffers\n- Built-in **MCP Server** (`ferkit mcp`)\n- CyberChef-style [Recipe Pipelines](https://github.com/AllureCurtain/ferkit)\n\n```rust\nlet reg = ToolRegistry::with_builtin_tools();\n```",
            "",
        ),
        "case-convert" => ("ferKitWorkspaceView", ""),
        "slugify" => ("FerKit: Blazing-Fast Rust + GPUI Developer Toolbox!", ""),
        "line-tools" => ("banana\napple\nbanana\n\ncherry\napple\n", ""),
        "text-stats" => (
            "FerKit runs 100% offline with GPU-accelerated Rope buffers.",
            "",
        ),
        "number-base" => ("0xFF_00_AA", ""),
        "color-convert" => ("#3B82F6", ""),
        "chmod-calc" => ("755", ""),
        "regex-test" => ("ferkit-0.1.0\nferkit-cli-0.1.0\ngpui-kit-1.0.0\n", ""),
        "timestamp" => ("1734360000", ""),
        "cron-explain" => ("*/15 * * * *", ""),
        "hash" => ("FerKit", ""),
        "id-gen" => ("", ""),
        "qr-generate" => ("https://ferkit.dev", ""),
        "lorem-gen" => ("", ""),
        // Batch 1-3 expanded tools (28 new tools -> 78 total)
        "base-codec" => ("FerKit offline toolbox", ""),
        "text-binary" => ("FerKit!", ""),
        "classic-cipher" => ("Gur Dhvpx Oebja Sbk Whzcf Bire Gur Ynml Qbt.", ""),
        "punycode-qp" => ("bücher.example.com", ""),
        "url-defang" => (
            "https://malicious.example.com/login?utm_source=phish&id=42 (203.0.113.10)",
            "",
        ),
        "json-diff" => (
            "{\n  \"service\": \"ferkit\",\n  \"version\": \"0.1.0\",\n  \"tools\": 50,\n  \"features\": [\"cli\", \"gpui\"]\n}",
            "{\n  \"service\": \"ferkit\",\n  \"version\": \"0.2.0\",\n  \"tools\": 78,\n  \"features\": [\"cli\", \"gpui\", \"mcp\"],\n  \"offline\": true\n}",
        ),
        "json-schema-validate" => (
            "{\n  \"id\": \"usr_42\",\n  \"email\": \"dev@ferkit.dev\",\n  \"age\": 28,\n  \"roles\": [\"admin\", \"dev\"]\n}",
            "{\n  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n  \"type\": \"object\",\n  \"required\": [\"id\", \"email\"],\n  \"properties\": {\n    \"id\": { \"type\": \"string\", \"minLength\": 3 },\n    \"email\": { \"type\": \"string\", \"format\": \"email\" },\n    \"age\": { \"type\": \"integer\", \"minimum\": 0 },\n    \"roles\": { \"type\": \"array\", \"items\": { \"type\": \"string\" }, \"uniqueItems\": true }\n  },\n  \"additionalProperties\": false\n}",
        ),
        "html-to-markdown" => (
            "<h1>FerKit Docs</h1><p>Fast <strong>offline</strong> <code>Rust + GPUI</code> toolbox with <a href=\"https://ferkit.dev\">78 tools</a>.</p><ul><li>Zero cloud upload</li><li>MCP ready</li></ul>",
            "",
        ),
        "code-format" => (
            ".card{display:flex;gap:12px;padding:16px;background:#111827;color:#f9fafb;border-radius:8px}",
            "",
        ),
        "table-convert" => (
            "[{\"tool\":\"json-diff\",\"category\":\"json-data\",\"two_pane\":true},{\"tool\":\"keygen\",\"category\":\"crypto-auth\",\"two_pane\":false}]",
            "",
        ),
        "list-compare" => (
            "alpha\nbeta\ngamma\ndelta\n",
            "beta\ndelta\nepsilon\nzeta\n",
        ),
        "list-convert" => ("ord_1001\nord_1002\nord_1003\nord_1004\n", ""),
        "text-extract" => (
            "Alert from 198.51.100.24 -> https://api.ferkit.dev/v1/health contact ops@ferkit.dev sha256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "",
        ),
        "text-clean" => (
            concat!("\x1b[32mINFO\x1b[0m  user=dev@ferkit.dev token=", "sk_live_", "demo1234567890abcd  caf\u{00e9}\u{200b}"),
            "",
        ),
        "keygen" => ("", ""),
        "pem-jwk" => (SAMPLE_ED25519_PUBLIC_PEM, ""),
        "basic-auth" => ("ferkit_admin:s3cr3t-token", ""),
        "password-gen" => ("", ""),
        "kdf-derive" => ("correct-horse-battery-staple", ""),
        "id-inspect" => ("01941f2e-7b20-7a4b-9e6c-4a3b2c1d0e9f", ""),
        "docker-compose" => (
            "docker run -d --name ferkit-redis -p 6379:6379 -e REDIS_PASSWORD=secret -v redis_data:/data --restart unless-stopped redis:7-alpine",
            "",
        ),
        "net-lookup" => ("192.168.1.42", ""),
        "math-bitwise" => ("(2^10 + sqrt(144)) * 3.5", ""),
        "cheatsheet" => ("", ""),
        "barcode-gen" => ("FERKIT-2026", ""),
        "svg-placeholder" => ("", ""),
        "qr-decode" => (SAMPLE_QR_PNG_DATA_URI, ""),
        "image-inspect" => (SAMPLE_QR_PNG_DATA_URI, ""),
        // Pro expansion batch (+34 tools -> 112 total)
        "json-repair" => (
            "```json\n{\n  // LLM / JSON5 dirty payload\n  user: 'yao',\n  active: True,\n  tags: ['rust', 'gpui',],\n  meta: None,\n}\n```",
            "",
        ),
        "json-flatten" => (
            "{\"app\":{\"name\":\"FerKit\",\"ports\":[8080,8443]},\"db\":{\"host\":\"localhost\",\"tls\":true}}",
            "",
        ),
        "json-patch-apply" => (
            "{\n  \"service\": \"ferkit\",\n  \"version\": \"1.0.0\",\n  \"features\": [\"cli\", \"gpui\"]\n}",
            "[\n  { \"op\": \"replace\", \"path\": \"/version\", \"value\": \"2.0.0\" },\n  { \"op\": \"add\", \"path\": \"/features/-\", \"value\": \"mcp\" },\n  { \"op\": \"add\", \"path\": \"/offline\", \"value\": true }\n]",
        ),
        "json-path" => (
            "{\"store\":{\"books\":[{\"title\":\"Programming Rust\",\"price\":49},{\"title\":\"Zero To Production\",\"price\":39},{\"title\":\"Designing Data-Intensive Apps\",\"price\":55}]}}",
            "",
        ),
        "php-serialize" => (
            r#"a:3:{s:4:"user";s:3:"yao";s:5:"roles";a:2:{i:0;s:5:"admin";i:1;s:3:"dev";}s:6:"active";b:1;}"#,
            "",
        ),
        "i18n-convert" => (
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n  <string name=\"app_name\">FerKit</string>\n  <string name=\"welcome\">Welcome back, %1$s!</string>\n  <string name=\"save_btn\">Save Changes</string>\n</resources>",
            "",
        ),
        "oauth-pkce" => ("", ""),
        "secret-scan" => (
            concat!("# Example log snippet with synthetic test credentials\nAWS_ACCESS_KEY_ID=", "AKIA", "IOSFODNN7EXAMPLE\nGITHUB_TOKEN=", "ghp_", "1234567890abcdefghijklmnopqrstuvwxyz\nDATABASE_URL=postgres://admin:S3cr3tPass!@db.internal:5432/prod\nSTRIPE_KEY=", "sk_live_", "FAKE0000000000000000000000"),
            "",
        ),
        "saml-decode" => (
            "PHNhbWxwOlJlc3BvbnNlIHhtbG5zOnNhbWxwPSJ1cm46b2FzaXM6bmFtZXM6dGM6U0FNTDoyLjA6cHJvdG9jb2wiIElEPSJfZGVtbzEiPjxJc3N1ZXI+aHR0cHM6Ly9pZHAuZmVya2l0LmRldi9zYW1sPC9Jc3N1ZXI+PFN1YmplY3Q+PE5hbWVJRD5kZXZAZmVya2l0LmRldjwvTmFtZUlEPjwvU3ViamVjdD48L3NhbWxwOlJlc3BvbnNlPg==",
            "",
        ),
        "asn1-decode" => (SAMPLE_X509_PEM, ""),
        "ssh-key" => (
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAn8oJU4TtIMJgaqx4sSyBydrRCvMMOBf9t9RNVYxrnT dev@ferkit.local",
            "",
        ),
        "byte-codec" => ("300\n-42\n150000", ""),
        "email-inspect" => (
            "From: FerKit Alerts <alerts@ferkit.dev>\nTo: dev@example.com\nSubject: =?UTF-8?B?RmVyS2l0IOaegeiAgeiviuW8oA==?=\nDate: Fri, 18 Dec 2026 09:00:00 +0000\nMessage-ID: <20261218.01@ferkit.dev>\nMIME-Version: 1.0\nContent-Type: text/plain; charset=utf-8\n\nAll 112 offline developer tools passed CI cleanly.",
            "",
        ),
        "cookie-parse" => (
            "Set-Cookie: session_id=fk_98a7b6c5; Path=/; Domain=ferkit.dev; Max-Age=86400; Secure; HttpOnly; SameSite=Lax",
            "",
        ),
        "har-sanitize" => (
            "{\"log\":{\"version\":\"1.2\",\"entries\":[{\"time\":42,\"request\":{\"method\":\"POST\",\"url\":\"https://api.ferkit.dev/v1/auth?api_key=secret123\",\"headers\":[{\"name\":\"Authorization\",\"value\":\"Bearer eyJhbGciOiJIUzI1NiJ9.secret\"},{\"name\":\"Content-Type\",\"value\":\"application/json\"}],\"cookies\":[{\"name\":\"sid\",\"value\":\"abc999\"}]},\"response\":{\"status\":200,\"headers\":[{\"name\":\"Set-Cookie\",\"value\":\"sid=xyz\"}],\"content\":{\"size\":512,\"mimeType\":\"application/json\"}}}]}}",
            "",
        ),
        "db-conn-str" => (
            "postgresql://ferkit_admin:s3cr3tPass@db-primary.internal:5432/ferkit_prod?sslmode=require&connect_timeout=10",
            "",
        ),
        "dns-records" => (
            "v=spf1 include:_spf.google.com ip4:203.0.113.0/24 -all\nv=DMARC1; p=quarantine; rua=mailto:dmarc@ferkit.dev; pct=100; adkim=s",
            "",
        ),
        "url-build" => ("q=ferkit rust\nlang=zh-CN\npage=1\nempty=", ""),
        "ip-subnet-split" => ("10.20.0.0/22", ""),
        "glob-test" => (
            "Cargo.toml\ncrates/ferkit-core/src/lib.rs\ncrates/ferkit-gpui/src/main.rs\ntarget/debug/ferkit\nREADME.md\nscripts/release.sh",
            "",
        ),
        "log-parse" => (
            "203.0.113.5 - - [18/Dec/2026:10:12:01 +0000] \"GET /api/v1/tools HTTP/2.0\" 200 4120 \"-\" \"curl/8.6\"\n203.0.113.9 - - [18/Dec/2026:10:12:03 +0000] \"POST /api/v1/run HTTP/2.0\" 429 128 \"-\" \"FerKit/1.0\"\n203.0.113.5 - - [18/Dec/2026:10:12:05 +0000] \"GET /api/v1/health HTTP/2.0\" 502 64 \"-\" \"k8s-probe\"",
            "",
        ),
        "text-similarity" => (
            "FerKit is a blazing-fast offline Rust and GPUI developer toolbox.",
            "FerKit is a fast, native offline Rust + GPUI developer toolkit.",
        ),
        "cjk-text" => ("使用FerKit112个离线工具处理JSON和SQL，速度高达120FPS！", ""),
        "llm-token" => (
            "FerKit provides 112 offline developer utilities across desktop GPUI, CLI pipelines, and a built-in MCP server.\n同时支持中英文与代码混合文本的 Token 估算和上下文分块。",
            "",
        ),
        "sql-bind" => (
            "SELECT id, email, status FROM orders WHERE tenant_id = ? AND status = ? AND total_cents >= ? ORDER BY created_at DESC LIMIT ?",
            "42(Integer), paid(String), 1999(Long), 25(Integer)",
        ),
        "semver-tool" => ("1.12.3-beta.2", ""),
        "svg-jsx" => (
            "<svg class=\"icon\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M9 12l2 2 4-4\"/></svg>",
            "",
        ),
        "env-diff" => (
            "APP_ENV=staging\nHTTP_PORT=8080\nLOG_LEVEL=debug\nAPI_SECRET=stg_secret_001\nLEGACY_FLAG=true",
            "APP_ENV=production\nHTTP_PORT=8080\nLOG_LEVEL=info\nAPI_SECRET=prod_secret_999\nREDIS_URL=redis://cache:6379",
        ),
        "timezone-convert" => ("2026-07-15 14:30:00", ""),
        "duration-sla" => ("99.95%", ""),
        "ical-tool" => ("RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR;COUNT=6", ""),
        "ascii-tree" => (
            "crates/ferkit-core/src/lib.rs\ncrates/ferkit-core/src/tools/mod.rs\ncrates/ferkit-cli/src/main.rs\ncrates/ferkit-gpui/src/workspace/mod.rs\nCargo.toml\nREADME.md",
            "",
        ),
        "gitignore-gen" => ("", ""),
        "meta-tags" => (
            "title: FerKit — Native Rust + GPUI Developer Toolbox\ndescription: 112 offline developer tools in a single native app, CLI, and MCP server.\nurl: https://ferkit.dev\nimage: https://ferkit.dev/og-card.png\nauthor: @ferkit_dev",
            "",
        ),
        _ => ("", ""),
    }
}
