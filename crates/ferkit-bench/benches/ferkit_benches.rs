//! Criterion benchmark suite covering representative tools across all 8 `ToolCategory` domains,
//! plus `SmartDetector` 64 KiB sampling and multi-step `Pipeline` chaining.
//!
//! Run with `cargo bench -p ferkit-bench`. Save a baseline for regression comparison with
//! `cargo bench -p ferkit-bench -- --save-baseline main` and compare later using
//! `cargo bench -p ferkit-bench -- --baseline main`.
//!
//! Key large-payload benchmarks (matching the original hand-rolled suite):
//! - ~10 MiB JSON formatting & jq filtering via `jaq`
//! - 100,000-line text diff via `imara-diff` Histogram
//! - 20 MiB streaming SHA-256 / BLAKE3 hashing
//! - 64 KiB `SmartDetector` sampling and base64 pipeline round-trip

use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::Arc;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use ferkit_core::{
    CancellationToken, Pipeline, SmartDetector, Tool, ToolInput, ToolOptions, ToolRegistry,
};

const MIB: usize = 1024 * 1024;

fn tool_with_options(
    reg: &ToolRegistry,
    id: &str,
    pairs: &[(&str, &str)],
) -> (Arc<dyn Tool>, ToolOptions) {
    let tool = reg
        .get(id)
        .unwrap_or_else(|| panic!("builtin tool `{id}` must be registered"));
    let schema = tool.options_schema();
    let options = ToolOptions::from_pairs(&schema, pairs.iter().copied())
        .unwrap_or_else(|err| panic!("invalid options for `{id}`: {err}"));
    (tool, options)
}

// ---------------------------------------------------------------------------
// 1. JsonData: 10 MiB JSON format + 1 MiB jq filter (jaq)
// ---------------------------------------------------------------------------
fn bench_json_data(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("json_data");
    let payload = "{\"n\":1}\n".repeat(100_000);
    group.throughput(Throughput::Bytes(payload.len() as u64));
    let input = ToolInput::from_text(payload);
    let (tool, opts) = tool_with_options(&reg, "jsonl-convert", &[]);
    group.bench_function("jsonl-convert-100k", |b| {
        b.iter(|| black_box(tool.execute(&input, &opts, &cancel).expect("jsonl-convert")))
    });

    let payload = synthesize_large_json(10 * MIB);
    let payload_bytes = payload.len() as u64;
    let input = ToolInput::from_text(payload);
    let (tool, opts) = tool_with_options(&reg, "json-format", &[("indent", "2")]);
    group.sample_size(10);
    group.throughput(Throughput::Bytes(payload_bytes));
    group.bench_function("json-format-10MiB", |b| {
        b.iter(|| black_box(tool.execute(&input, &opts, &cancel).expect("json-format")))
    });

    let query_payload = synthesize_large_json(MIB);
    let query_bytes = query_payload.len() as u64;
    let query_input = ToolInput::from_text(query_payload);
    let (query_tool, query_opts) = tool_with_options(
        &reg,
        "json-query",
        &[
            (
                "filter",
                ".records[] | select(.ok == true) | {id, latency_us}",
            ),
            ("compact", "true"),
        ],
    );
    group.sample_size(20);
    group.throughput(Throughput::Bytes(query_bytes));
    group.bench_function("json-query-jaq-1MiB", |b| {
        b.iter(|| {
            black_box(
                query_tool
                    .execute(&query_input, &query_opts, &cancel)
                    .expect("jq"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 2. Codec: base64 encode/decode + gzip compress/decompress (1 MiB / 256 KiB)
// ---------------------------------------------------------------------------
fn bench_codec(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("codec");

    let payload = synthesize_log_lines(24_000); // ~1.2 MiB
    let payload_bytes = payload.len() as u64;
    let input = ToolInput::from_text(payload.clone());
    let (enc_tool, enc_opts) = tool_with_options(&reg, "base64-encode", &[]);
    group.throughput(Throughput::Bytes(payload_bytes));
    group.bench_function("base64-encode", |b| {
        b.iter(|| {
            black_box(
                enc_tool
                    .execute(&input, &enc_opts, &cancel)
                    .expect("b64 encode"),
            )
        })
    });

    let encoded = enc_tool
        .execute(&input, &enc_opts, &cancel)
        .expect("b64 encode")
        .text;
    let dec_input = ToolInput::from_text(encoded);
    let (dec_tool, dec_opts) = tool_with_options(&reg, "base64-decode", &[]);
    group.bench_function("base64-decode", |b| {
        b.iter(|| {
            black_box(
                dec_tool
                    .execute(&dec_input, &dec_opts, &cancel)
                    .expect("b64 decode"),
            )
        })
    });

    let compress_payload = synthesize_log_lines(5_000);
    let compress_bytes = compress_payload.len() as u64;
    let compress_input = ToolInput::from_text(compress_payload);
    let (gzip_tool, gzip_opts) = tool_with_options(
        &reg,
        "gzip-compress",
        &[("format", "gzip"), ("encoding", "base64")],
    );
    group.throughput(Throughput::Bytes(compress_bytes));
    group.bench_function("gzip-compress", |b| {
        b.iter(|| {
            black_box(
                gzip_tool
                    .execute(&compress_input, &gzip_opts, &cancel)
                    .expect("gzip"),
            )
        })
    });

    let compressed = gzip_tool
        .execute(&compress_input, &gzip_opts, &cancel)
        .expect("gzip")
        .text;
    let decompress_input = ToolInput::from_text(compressed);
    let (gunzip_tool, gunzip_opts) = tool_with_options(
        &reg,
        "gzip-decompress",
        &[("format", "gzip"), ("encoding", "base64")],
    );
    group.bench_function("gzip-decompress", |b| {
        b.iter(|| {
            black_box(
                gunzip_tool
                    .execute(&decompress_input, &gunzip_opts, &cancel)
                    .expect("gunzip"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 3. CryptoAuth: 20 MiB streaming SHA-256 / BLAKE3 + 64 KiB AES-256-GCM
// ---------------------------------------------------------------------------
fn bench_crypto_auth(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("crypto_auth");
    group.sample_size(10);

    let hash_payload = "F".repeat(20 * MIB);
    let hash_bytes = hash_payload.len() as u64;
    let hash_input = ToolInput::from_text(hash_payload);
    group.throughput(Throughput::Bytes(hash_bytes));
    for algo in ["sha256", "blake3"] {
        let (tool, opts) = tool_with_options(&reg, "hash", &[("algorithm", algo)]);
        group.bench_function(format!("hash-{algo}-20MiB"), |b| {
            b.iter(|| black_box(tool.execute(&hash_input, &opts, &cancel).expect("hash")))
        });
    }

    let aead_payload = synthesize_log_lines(1_500); // ~64 KiB
    let aead_bytes = aead_payload.len() as u64;
    let aead_input = ToolInput::from_text(aead_payload);
    let hex_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let (enc_tool, enc_opts) = tool_with_options(
        &reg,
        "aes-gcm",
        &[
            ("mode", "encrypt"),
            ("cipher", "aes-256-gcm"),
            ("key", hex_key),
            ("aad", "ferkit-bench"),
            ("encoding", "base64"),
        ],
    );
    group.throughput(Throughput::Bytes(aead_bytes));
    group.bench_function("aes-256-gcm-encrypt-64KiB", |b| {
        b.iter(|| {
            black_box(
                enc_tool
                    .execute(&aead_input, &enc_opts, &cancel)
                    .expect("encrypt"),
            )
        })
    });

    let ciphertext = enc_tool
        .execute(&aead_input, &enc_opts, &cancel)
        .expect("encrypt")
        .text;
    let dec_input = ToolInput::from_text(ciphertext);
    let (dec_tool, dec_opts) = tool_with_options(
        &reg,
        "aes-gcm",
        &[
            ("mode", "decrypt"),
            ("cipher", "aes-256-gcm"),
            ("key", hex_key),
            ("aad", "ferkit-bench"),
            ("encoding", "base64"),
        ],
    );
    group.bench_function("aes-256-gcm-decrypt-64KiB", |b| {
        b.iter(|| {
            black_box(
                dec_tool
                    .execute(&dec_input, &dec_opts, &cancel)
                    .expect("decrypt"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 4. NetworkWeb: URL parsing + HTTP/1.1 header parsing + curl command parsing
// ---------------------------------------------------------------------------
fn bench_network_web(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("network_web");

    let url = "https://user@api.ferkit.dev:8443/v1/projects/ferkit/tools/base64-decode?filter=active&page=3&sort=name&token=abc123#section";
    let url_input = ToolInput::from_text(url);
    let (url_tool, url_opts) = tool_with_options(&reg, "url-parse", &[]);
    group.bench_function("url-parse", |b| {
        b.iter(|| {
            black_box(
                url_tool
                    .execute(&url_input, &url_opts, &cancel)
                    .expect("url-parse"),
            )
        })
    });

    let header_doc = synthesize_http_response();
    let header_bytes = header_doc.len() as u64;
    let header_input = ToolInput::from_text(header_doc);
    let (hdr_tool, hdr_opts) =
        tool_with_options(&reg, "http-headers", &[("security_audit", "true")]);
    group.throughput(Throughput::Bytes(header_bytes));
    group.bench_function("http-headers-50", |b| {
        b.iter(|| {
            black_box(
                hdr_tool
                    .execute(&header_input, &hdr_opts, &cancel)
                    .expect("headers"),
            )
        })
    });

    let curl_cmd = "curl -sSL -o /tmp/out.json -G -H 'X-Tag: a' -H 'X-Tag: b' -d 'q=rust' -d 'page=2' 'https://api.ferkit.dev/search'";
    let curl_input = ToolInput::from_text(curl_cmd);
    let (curl_tool, curl_opts) = tool_with_options(&reg, "curl-parse", &[("target", "json")]);
    group.bench_function("curl-parse", |b| {
        b.iter(|| {
            black_box(
                curl_tool
                    .execute(&curl_input, &curl_opts, &cancel)
                    .expect("curl"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 5. TextDiff: 100,000-line Histogram diff + 1.2 MiB regex scan
// ---------------------------------------------------------------------------
fn bench_text_diff(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("text_diff");
    let payload = "e\u{301}👩‍💻".repeat(100_000);
    group.throughput(Throughput::Bytes(payload.len() as u64));
    let input = ToolInput::from_text(payload);
    let (tool, opts) = tool_with_options(&reg, "unicode-inspect", &[]);
    group.bench_function("unicode-inspect-100k", |b| {
        b.iter(|| {
            black_box(
                tool.execute(&input, &opts, &cancel)
                    .expect("unicode-inspect"),
            )
        })
    });

    let (left, right) = synthesize_large_diff_pair(100_000, 250);
    let diff_bytes = (left.len() + right.len()) as u64;
    let diff_input = ToolInput::from_pair(left, right);
    let (diff_tool, diff_opts) = tool_with_options(&reg, "text-diff", &[("context_lines", "3")]);
    group.sample_size(10);
    group.throughput(Throughput::Bytes(diff_bytes));
    group.bench_function("text-diff-100k-lines", |b| {
        b.iter(|| {
            black_box(
                diff_tool
                    .execute(&diff_input, &diff_opts, &cancel)
                    .expect("diff"),
            )
        })
    });

    let log_payload = synthesize_log_lines(24_000); // ~1.2 MiB
    let log_bytes = log_payload.len() as u64;
    let log_input = ToolInput::from_text(log_payload);
    let (regex_tool, regex_opts) = tool_with_options(
        &reg,
        "regex-test",
        &[
            ("pattern", r"status=(?:4\d\d|5\d\d)"),
            ("max_matches", "100000"),
        ],
    );
    group.sample_size(20);
    group.throughput(Throughput::Bytes(log_bytes));
    group.bench_function("regex-test-1MiB-scan", |b| {
        b.iter(|| {
            black_box(
                regex_tool
                    .execute(&log_input, &regex_opts, &cancel)
                    .expect("regex"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 6. FormatDev: Markdown→HTML, HTML→Markdown, SQL formatting
// ---------------------------------------------------------------------------
fn bench_format_dev(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("format_dev");
    group.sample_size(20);

    let markdown = synthesize_markdown(100 * 1024);
    let md_bytes = markdown.len() as u64;
    let md_input = ToolInput::from_text(markdown);
    let (md_tool, md_opts) = tool_with_options(&reg, "markdown-html", &[("mode", "html")]);
    group.throughput(Throughput::Bytes(md_bytes));
    group.bench_function("markdown-html-100KiB", |b| {
        b.iter(|| {
            black_box(
                md_tool
                    .execute(&md_input, &md_opts, &cancel)
                    .expect("markdown"),
            )
        })
    });

    let html = synthesize_html(64 * 1024);
    let html_bytes = html.len() as u64;
    let html_input = ToolInput::from_text(html);
    let (html_tool, html_opts) = tool_with_options(&reg, "html-to-markdown", &[]);
    group.throughput(Throughput::Bytes(html_bytes));
    group.bench_function("html-to-markdown-64KiB", |b| {
        b.iter(|| {
            black_box(
                html_tool
                    .execute(&html_input, &html_opts, &cancel)
                    .expect("html2md"),
            )
        })
    });

    let sql = synthesize_sql(64 * 1024);
    let sql_bytes = sql.len() as u64;
    let sql_input = ToolInput::from_text(sql);
    let (sql_tool, sql_opts) = tool_with_options(&reg, "sql-format", &[("indent", "2")]);
    group.throughput(Throughput::Bytes(sql_bytes));
    group.bench_function("sql-format-64KiB", |b| {
        b.iter(|| {
            black_box(
                sql_tool
                    .execute(&sql_input, &sql_opts, &cancel)
                    .expect("sql"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 7. TimeSchedule: Unix timestamp conversion + cron schedule explanation
// ---------------------------------------------------------------------------
fn bench_time_schedule(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("time_schedule");

    let ts_input = ToolInput::from_text("1767225600");
    let (ts_tool, ts_opts) = tool_with_options(&reg, "timestamp", &[("tz_offset_hours", "8")]);
    group.bench_function("timestamp", |b| {
        b.iter(|| {
            black_box(
                ts_tool
                    .execute(&ts_input, &ts_opts, &cancel)
                    .expect("timestamp"),
            )
        })
    });

    let cron_input = ToolInput::from_text("*/5 9-17 * * 1-5");
    let (cron_tool, cron_opts) = tool_with_options(&reg, "cron-explain", &[("count", "50")]);
    group.bench_function("cron-explain-50", |b| {
        b.iter(|| {
            black_box(
                cron_tool
                    .execute(&cron_input, &cron_opts, &cancel)
                    .expect("cron"),
            )
        })
    });

    let ics = synthesize_ical();
    let ics_input = ToolInput::from_text(ics);
    let (ical_tool, ical_opts) = tool_with_options(&reg, "ical-tool", &[("mode", "parse-ics")]);
    group.bench_function("ical-parse", |b| {
        b.iter(|| {
            black_box(
                ical_tool
                    .execute(&ics_input, &ical_opts, &cancel)
                    .expect("ical"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 8. Generator: QR code SVG, lorem prose, UUID/ULID generation
// ---------------------------------------------------------------------------
fn bench_generator(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("generator");

    let qr_input = ToolInput::from_text(
        "https://github.com/AllureCurtain/ferkit/tree/main/crates/ferkit-core?bench=qr-generate",
    );
    let (qr_tool, qr_opts) =
        tool_with_options(&reg, "qr-generate", &[("render", "svg"), ("ec_level", "M")]);
    group.bench_function("qr-generate-svg", |b| {
        b.iter(|| black_box(qr_tool.execute(&qr_input, &qr_opts, &cancel).expect("qr")))
    });

    let lorem_input = ToolInput::from_text("");
    let (lorem_tool, lorem_opts) = tool_with_options(
        &reg,
        "lorem-gen",
        &[("mode", "paragraphs"), ("count", "20")],
    );
    group.bench_function("lorem-gen-20-paragraphs", |b| {
        b.iter(|| {
            black_box(
                lorem_tool
                    .execute(&lorem_input, &lorem_opts, &cancel)
                    .expect("lorem"),
            )
        })
    });

    let id_input = ToolInput::from_text("");
    let (id_tool, id_opts) =
        tool_with_options(&reg, "id-gen", &[("kind", "uuid-v7"), ("count", "100")]);
    group.bench_function("id-gen-100-uuids", |b| {
        b.iter(|| {
            black_box(
                id_tool
                    .execute(&id_input, &id_opts, &cancel)
                    .expect("id-gen"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// 9. SmartDetector 64 KiB sampling + Pipeline chaining
// ---------------------------------------------------------------------------
fn bench_detector_and_pipeline(c: &mut Criterion) {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("engine");

    let sample = synthesize_large_json(64 * 1024);
    let sample_bytes = sample.len() as u64;
    group.throughput(Throughput::Bytes(sample_bytes));
    group.bench_function("smart-detector-64KiB", |b| {
        b.iter(|| black_box(SmartDetector::detect(&reg, &sample)))
    });

    let pipeline = Pipeline::parse("base64-encode | base64-decode").expect("valid pipeline");
    let pipeline_payload = synthesize_log_lines(1_200); // ~64 KiB
    let pipeline_bytes = pipeline_payload.len() as u64;
    let pipeline_input = ToolInput::from_text(pipeline_payload);
    group.throughput(Throughput::Bytes(pipeline_bytes));
    group.bench_function("pipeline-base64-roundtrip-64KiB", |b| {
        b.iter(|| {
            black_box(
                pipeline
                    .execute_with_trace(&reg, &pipeline_input, &cancel, false)
                    .expect("pipeline"),
            )
        })
    });

    group.finish();
}

// ---------------------------------------------------------------------------
// Data synthesis helpers
// ---------------------------------------------------------------------------
fn synthesize_large_json(min_bytes: usize) -> String {
    let mut buf = String::with_capacity(min_bytes + 4096);
    buf.push_str("{\"service\":\"ferkit\",\"records\":[");
    let mut idx = 0usize;
    while buf.len() < min_bytes {
        if idx > 0 {
            buf.push(',');
        }
        write!(
            &mut buf,
            "{{\"id\":{idx},\"trace\":\"trc_{idx:08x}\",\"ok\":{},\"latency_us\":{},\"tags\":[\"rust\",\"gpui\",\"rope\"]}}",
            !idx.is_multiple_of(7),
            (idx * 37) % 9500
        )
        .ok();
        idx += 1;
    }
    buf.push_str("]}");
    buf
}

fn synthesize_large_diff_pair(lines: usize, mutate_every: usize) -> (String, String) {
    let mut left = String::with_capacity(lines * 48);
    let mut right = String::with_capacity(lines * 48);
    for i in 0..lines {
        writeln!(
            &mut left,
            "2026-12-16T22:00:00Z INFO  [worker-{:02}] processed sequence={i:06} status=200",
            i % 16
        )
        .ok();
        if i.is_multiple_of(mutate_every) {
            writeln!(
                &mut right,
                "2026-12-16T22:00:00Z WARN  [worker-{:02}] retried sequence={i:06} status=429",
                i % 16
            )
            .ok();
        } else {
            writeln!(
                &mut right,
                "2026-12-16T22:00:00Z INFO  [worker-{:02}] processed sequence={i:06} status=200",
                i % 16
            )
            .ok();
        }
    }
    (left, right)
}

fn synthesize_log_lines(lines: usize) -> String {
    let mut buf = String::with_capacity(lines * 64);
    for i in 0..lines {
        writeln!(
            &mut buf,
            "2026-12-20T12:{:02}:{:02}Z INFO  [api-{:02}] request_id={i:08} method=GET path=/v1/items/{} status={} latency={}us",
            i % 60,
            (i * 7) % 60,
            i % 8,
            i % 97,
            if i % 11 == 0 { 500 } else { 200 },
            (i * 37) % 9000
        )
        .ok();
    }
    buf
}

fn synthesize_http_response() -> String {
    let mut buf = String::from("HTTP/1.1 200 OK\r\n");
    buf.push_str("Content-Type: application/json; charset=utf-8\r\n");
    buf.push_str("Content-Length: 1024\r\n");
    buf.push_str("Cache-Control: no-store\r\n");
    buf.push_str("Strict-Transport-Security: max-age=63072000; includeSubDomains; preload\r\n");
    for i in 0..50 {
        writeln!(
            &mut buf,
            "X-FerKit-Trace-{i:02}: value-{i:02}-abcdef0123456789"
        )
        .ok();
    }
    buf.push_str("\r\n{\"ok\":true}");
    buf
}

fn synthesize_markdown(min_bytes: usize) -> String {
    let mut buf = String::with_capacity(min_bytes + 1024);
    let mut section = 0usize;
    while buf.len() < min_bytes {
        write!(
            &mut buf,
            "## Section {section}\n\n\
             Paragraph for **section {section}** with _emphasis_, `inline code`, and a [link](https://ferkit.dev/docs/{section}).\n\n\
             | Name | Score | Notes |\n| :--- | ---: | :---: |\n| ferkit | 100 | offline |\n| bench | 42 | criterion |\n\n\
             - item one\n- item two\n  - nested item\n\n\
             1. first\n2. second\n\n\
             > Quoted wisdom for section {section}.\n\n\
             ```rust\nlet section = {section};\n```\n\n"
        )
        .ok();
        section += 1;
    }
    buf
}

fn synthesize_html(min_bytes: usize) -> String {
    let mut buf = String::with_capacity(min_bytes + 1024);
    buf.push_str("<!DOCTYPE html><html><head><title>FerKit</title><style>body{color:#333}</style></head><body>");
    let mut section = 0usize;
    while buf.len() < min_bytes {
        write!(
            &mut buf,
            "<article><h2>Section {section}</h2><p>Fast <strong>offline</strong> <em>toolbox</em> with <code>Rust + GPUI</code> and <a href=\"https://ferkit.dev/{section}\">docs</a>.</p><ul><li>alpha</li><li>beta &amp; gamma</li></ul><table><tr><th>Name</th><th>Score</th></tr><tr><td>ferkit</td><td>100</td></tr></table></article>"
        )
        .ok();
        section += 1;
    }
    buf.push_str("</body></html>");
    buf
}

fn synthesize_sql(min_bytes: usize) -> String {
    let mut buf = String::with_capacity(min_bytes + 1024);
    let mut idx = 0usize;
    while buf.len() < min_bytes {
        writeln!(
            &mut buf,
            "SELECT u.id, u.name, o.total FROM users u JOIN orders o ON o.user_id = u.id WHERE u.active = TRUE AND o.created_at >= '2026-01-{:02}' ORDER BY o.total DESC LIMIT {idx};",
            (idx % 28) + 1
        )
        .ok();
        idx += 1;
    }
    buf
}

fn synthesize_ical() -> String {
    let mut buf = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//FerKit//Bench//EN\r\n");
    for i in 0..40 {
        write!(
            &mut buf,
            "BEGIN:VEVENT\r\nUID:event-{i}@ferkit.dev\r\nDTSTAMP:20261220T000000Z\r\nDTSTART:202612{:02}T090000Z\r\nDTEND:202612{:02}T100000Z\r\nSUMMARY:Benchmark Event {i}\r\nEND:VEVENT\r\n",
            (i % 28) + 1,
            (i % 28) + 1
        )
        .ok();
    }
    buf.push_str("END:VCALENDAR\r\n");
    buf
}

criterion_group!(
    benches,
    bench_json_data,
    bench_codec,
    bench_crypto_auth,
    bench_network_web,
    bench_text_diff,
    bench_format_dev,
    bench_time_schedule,
    bench_generator,
    bench_detector_and_pipeline,
);
criterion_main!(benches);
