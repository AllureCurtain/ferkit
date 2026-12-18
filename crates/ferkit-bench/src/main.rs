//! Large-payload performance benchmark suite (warmup + 5-run median):
//! 1. ~10 MiB JSON formatting & validation
//! 2. 100,000-line text Diff using `imara-diff` Histogram
//! 3. 20 MiB streaming BLAKE3 / SHA-256 hashing

use std::fmt::Write;
use std::time::Instant;

use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

const MEASURED_RUNS: usize = 5;

fn main() {
    println!("FerKit Large-Payload Performance Benchmark (1 warmup + {MEASURED_RUNS} runs)");
    println!("==================================================================");

    let registry = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    // Benchmark 1: ~10 MiB JSON formatting
    let target_bytes = 10 * 1024 * 1024;
    let json_payload = synthesize_large_json(target_bytes);
    let json_mb = (json_payload.len() as f64) / (1024.0 * 1024.0);

    let json_tool = registry.get("json-format").expect("json-format registered");
    let json_opts = ToolOptions::from_pairs(&json_tool.options_schema(), [("indent", "2")])
        .expect("valid json options");
    let json_input = ToolInput::from_text(json_payload);

    let (json_min, json_med, json_max, json_out) = measure(MEASURED_RUNS, || {
        json_tool
            .execute(&json_input, &json_opts, &cancel)
            .expect("10 MiB JSON format succeeded")
    });
    println!(
        "[1] JSON Format (~{json_mb:.2} MiB -> {:.2} MiB): median {json_med:.2} ms (min {json_min:.2} / max {json_max:.2}, {:.1} MiB/s)",
        (json_out.text.len() as f64) / (1024.0 * 1024.0),
        json_mb / (json_med / 1000.0)
    );

    // Benchmark 2: 100,000-line Histogram Diff
    let line_count = 100_000usize;
    let (left, right) = synthesize_large_diff_pair(line_count, 250);
    let total_mb = ((left.len() + right.len()) as f64) / (1024.0 * 1024.0);

    let diff_tool = registry.get("text-diff").expect("text-diff registered");
    let diff_opts = ToolOptions::from_pairs(&diff_tool.options_schema(), [("context_lines", "3")])
        .expect("valid diff options");
    let diff_input = ToolInput::from_pair(left, right);

    let (diff_min, diff_med, diff_max, diff_out) = measure(MEASURED_RUNS, || {
        diff_tool
            .execute(&diff_input, &diff_opts, &cancel)
            .expect("100K-line diff succeeded")
    });
    let stats = diff_out.structured.expect("diff structured stats");
    println!(
        "[2] 100K-Line Histogram Diff ({total_mb:.2} MiB total, +{} / -{} across {} hunks): median {diff_med:.2} ms (min {diff_min:.2} / max {diff_max:.2})",
        stats["additions"], stats["removals"], stats["hunks"]
    );

    // Benchmark 3: 20 MiB streaming hash (SHA-256 & BLAKE3)
    let hash_bytes = 20 * 1024 * 1024;
    let hash_payload = "F".repeat(hash_bytes);
    let hash_mb = (hash_payload.len() as f64) / (1024.0 * 1024.0);
    let hash_input = ToolInput::from_text(hash_payload);
    let hash_tool = registry.get("hash").expect("hash registered");

    for algo in ["sha256", "blake3"] {
        let hash_opts = ToolOptions::from_pairs(&hash_tool.options_schema(), [("algorithm", algo)])
            .expect("valid hash options");
        let (h_min, h_med, h_max, _) = measure(MEASURED_RUNS, || {
            hash_tool
                .execute(&hash_input, &hash_opts, &cancel)
                .expect("hash succeeded")
        });
        println!(
            "[3] Streaming {algo:<6} ({hash_mb:.1} MiB): median {h_med:.2} ms (min {h_min:.2} / max {h_max:.2}, {:.1} MiB/s)",
            hash_mb / (h_med / 1000.0)
        );
    }
}

fn measure<T, F: FnMut() -> T>(runs: usize, mut f: F) -> (f64, f64, f64, T) {
    // 1 warmup iteration
    let mut last = f();
    let mut times_ms = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t0 = Instant::now();
        last = f();
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times_ms.sort_by(|a, b| a.total_cmp(b));
    let min = times_ms[0];
    let med = times_ms[runs / 2];
    let max = times_ms[runs - 1];
    (min, med, max, last)
}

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
