//! Foreground benchmark. Count frames submitted by GPUI's renderer.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use gpui_kit::profiler::FrameDurationSnapshot;
use gpui_kit::{App, Entity, EntityInputHandler, Window};

use crate::workspace::{replace_editor_text, FerKitWorkspace};

const WARMUP: usize = 60;
const SAMPLES: usize = 360;
const EMPTY_JSON: &str = r#"{"text":""}"#;
const CSV_BENCH_ROWS: usize = 20_000;
const JSON_TREE_ELEMENTS: usize = 2_000;
const LARGE_MARKDOWN_MIN_BYTES: usize = 260 * 1024;
const PALETTE_QUERIES: &[&str] = &[
    "j", "js", "jso", "json", "b", "ba", "bas", "base", "d", "di", "dif", "diff", "h", "ha", "has",
    "hash",
];

#[derive(Clone, Copy, Debug)]
enum Scene {
    Redraw,
    Scroll,
    Typing,
    PaletteSearch,
    CsvGridScroll,
    JsonTreeView,
    LargeMarkdownPreview,
}

pub fn start(workspace: Entity<FerKitWorkspace>, window: &Window, cx: &mut App) {
    // A fully obscured window can stop receiving frame callbacks altogether.
    let timeout = cx.background_executor().timer(Duration::from_secs(120));
    cx.spawn(async move |_| {
        timeout.await;
        invalid("timed out waiting for foreground frames");
    })
    .detach();
    schedule(workspace, window, Scene::Redraw, 0, None);
}

fn invalid(reason: &str) -> ! {
    eprintln!("Invalid frame benchmark: {reason}");
    std::process::exit(2);
}

fn build_csv_grid_payload() -> String {
    let mut out = String::with_capacity(CSV_BENCH_ROWS * 40 + 32);
    out.push_str("id,name,region,amount,status\n");
    for i in 0..CSV_BENCH_ROWS {
        let region = match i % 4 {
            0 => "us-east",
            1 => "us-west",
            2 => "eu-central",
            _ => "ap-south",
        };
        let status = if i % 5 == 0 { "pending" } else { "settled" };
        let _ = writeln!(
            out,
            "{i:05},record-{i},{region},{:.2},{status}",
            (i as f64) * 1.25
        );
    }
    out
}

fn build_json_tree_payload() -> String {
    let mut out = String::with_capacity(JSON_TREE_ELEMENTS * 96 + 8);
    out.push_str("[\n");
    for i in 0..JSON_TREE_ELEMENTS {
        if i > 0 {
            out.push_str(",\n");
        }
        let _ = write!(
            out,
            r#"  {{"id":{i},"name":"node-{i}","active":{},"tags":["bench","tier-{}"],"meta":{{"score":{},"rev":{}}}}}"#,
            i % 2 == 0,
            i % 5,
            i * 3,
            i % 17
        );
    }
    out.push_str("\n]");
    out
}

fn build_large_markdown_payload() -> String {
    let mut out = String::with_capacity(LARGE_MARKDOWN_MIN_BYTES + 16 * 1024);
    out.push_str("# FerKit Large Markdown Frame Benchmark\n\n");
    let mut section = 0usize;
    while out.len() <= LARGE_MARKDOWN_MIN_BYTES {
        section += 1;
        let _ = write!(
            out,
            "## Section {section}: Throughput & Rendering Pipeline\n\n\
             This section benchmarks foreground Markdown preview rendering with headings, \
             bulleted lists, inline `code_tokens`, and fenced code blocks.\n\n\
             - Frame budget target: **8.33 ms** at 120 Hz\n\
             - Section index: `{section}`\n\n\
             ```rust\n\
             fn section_{section}(input: &[u8]) -> usize {{\n\
                 input.iter().filter(|&&b| b != b'\\n').count()\n\
             }}\n\
             ```\n\n"
        );
    }
    out
}

struct Baseline {
    snapshot: FrameDurationSnapshot,
    start: Instant,
}

fn schedule(
    workspace: Entity<FerKitWorkspace>,
    window: &Window,
    scene: Scene,
    frame: usize,
    mut baseline: Option<Baseline>,
) {
    window.on_next_frame(move |window, cx| {
        if !window.is_window_active() || !window.is_visible() {
            if matches!(scene, Scene::Redraw) && frame == 0 {
                schedule(workspace, window, scene, 0, None);
                return;
            }
            invalid("window lost focus or visibility");
        }

        if frame == WARMUP {
            let refresh = window
                .refresh_interval(cx)
                .map(|d| format!("{:.2} Hz", 1.0 / d.as_secs_f64()))
                .unwrap_or_else(|| "unknown".to_string());
            println!(
                "{scene:?} foreground, refresh={refresh}, power={:?}, thermal={:?}",
                cx.power_mode(),
                cx.thermal_state()
            );
            baseline = Some(Baseline {
                snapshot: window.frame_duration_snapshot(),
                start: Instant::now(),
            });
        }
        if frame == WARMUP + SAMPLES {
            let ws = workspace.read(cx);
            let input = ws.primary_input.read(cx);
            match scene {
                Scene::Scroll if input.visible_row_range().is_none_or(|rows| rows.start == 0) => {
                    invalid("editor did not scroll");
                }
                Scene::Typing if input.text().len() != EMPTY_JSON.len() + frame => {
                    invalid("editor missed text input");
                }
                Scene::PaletteSearch if !ws.palette_open || ws.bench_palette_results_len() == 0 => {
                    invalid("command palette did not filter tools");
                }
                Scene::CsvGridScroll
                    if ws.active_tool_id != "csv-query"
                        || input.visible_row_range().is_none_or(|rows| rows.start == 0) =>
                {
                    invalid("csv-query grid editor did not scroll");
                }
                Scene::JsonTreeView if ws.active_tool_id != "json-tree" => {
                    invalid("json-tree tool was not active");
                }
                Scene::LargeMarkdownPreview
                    if ws.active_tool_id != "markdown-preview"
                        || input.text().len() <= LARGE_MARKDOWN_MIN_BYTES =>
                {
                    invalid("markdown-preview large document was not loaded");
                }
                _ => {}
            }
            report(&baseline.expect("warmup finished"), window);
            let next = match scene {
                Scene::Redraw => Scene::Scroll,
                Scene::Scroll => Scene::Typing,
                Scene::Typing => Scene::PaletteSearch,
                Scene::PaletteSearch => Scene::CsvGridScroll,
                Scene::CsvGridScroll => Scene::JsonTreeView,
                Scene::JsonTreeView => Scene::LargeMarkdownPreview,
                Scene::LargeMarkdownPreview => {
                    cx.quit();
                    return;
                }
            };
            schedule(workspace, window, next, 0, None);
            return;
        }

        workspace.update(cx, |ws, cx| match scene {
            Scene::Redraw => cx.notify(),
            Scene::Scroll => {
                if frame == 0 {
                    let rows = (0..10_000)
                        .map(|i| format!(r#"  {{"id":{i},"label":"FerKit"}}"#))
                        .collect::<Vec<_>>()
                        .join(",\n");
                    replace_editor_text(&ws.primary_input, format!("[\n{rows}\n]"), window, cx);
                    ws.trigger_execute_immediate(window, cx);
                }
                ws.primary_input.update(cx, |editor, cx| {
                    editor.scroll_by_y_f64(-16.0, cx);
                });
            }
            Scene::Typing => {
                if frame == 0 {
                    let start = Instant::now();
                    replace_editor_text(&ws.primary_input, EMPTY_JSON, window, cx);
                    println!("Replace 10,000 JSON records: {:.2?}", start.elapsed());
                    ws.primary_input.update(cx, |editor, cx| {
                        let cursor = EMPTY_JSON.len() - 2;
                        editor.set_selected_range(cursor..cursor, cx);
                        editor.focus(window, cx);
                    });
                }
                ws.primary_input.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, "x", window, cx);
                });
            }
            Scene::PaletteSearch => {
                if frame == 0 {
                    ws.open_command_palette(window, cx);
                }
                let query = PALETTE_QUERIES[frame % PALETTE_QUERIES.len()];
                ws.bench_set_palette_query(query, window, cx);
            }
            Scene::CsvGridScroll => {
                if frame == 0 {
                    ws.select_tool("csv-query", true, window, cx);
                    let start = Instant::now();
                    let payload = build_csv_grid_payload();
                    replace_editor_text(&ws.primary_input, payload, window, cx);
                    println!("Load {CSV_BENCH_ROWS} CSV rows: {:.2?}", start.elapsed());
                    ws.trigger_execute_immediate(window, cx);
                }
                ws.primary_input.update(cx, |editor, cx| {
                    editor.scroll_by_y_f64(-16.0, cx);
                });
                cx.notify();
            }
            Scene::JsonTreeView => {
                if frame == 0 {
                    ws.select_tool("json-tree", true, window, cx);
                    let start = Instant::now();
                    let payload = build_json_tree_payload();
                    replace_editor_text(&ws.primary_input, payload, window, cx);
                    println!(
                        "Load {JSON_TREE_ELEMENTS} JSON tree elements: {:.2?}",
                        start.elapsed()
                    );
                    ws.trigger_execute_immediate(window, cx);
                }
                cx.notify();
            }
            Scene::LargeMarkdownPreview => {
                if frame == 0 {
                    ws.select_tool("markdown-preview", true, window, cx);
                    let start = Instant::now();
                    let payload = build_large_markdown_payload();
                    let bytes = payload.len();
                    replace_editor_text(&ws.primary_input, payload, window, cx);
                    println!(
                        "Load {bytes}-byte Markdown document: {:.2?}",
                        start.elapsed()
                    );
                    ws.trigger_execute_immediate(window, cx);
                }
                cx.notify();
            }
        });
        schedule(workspace, window, scene, frame + 1, baseline);
    });
}

fn report(before: &Baseline, window: &Window) {
    let elapsed = before.start.elapsed().as_secs_f64();
    let after = window.frame_duration_snapshot();
    let mut intervals = after.present_interval_histogram;
    let mut draws = after.draw_duration_histogram;
    intervals
        .subtract(&before.snapshot.present_interval_histogram)
        .expect("cumulative intervals");
    draws
        .subtract(&before.snapshot.draw_duration_histogram)
        .expect("cumulative draws");
    if intervals.is_empty() || draws.is_empty() {
        invalid("no measured presentations or draws");
    }
    println!(
        "GPUI intervals={} draws={} fps={:.2} interval p50/p95/p99={:.2}/{:.2}/{:.2} ms draw p95={:.2} ms",
        intervals.len(), draws.len(), intervals.len() as f64 / elapsed,
        intervals.value_at_quantile(0.50) as f64 / 1e6,
        intervals.value_at_quantile(0.95) as f64 / 1e6,
        intervals.value_at_quantile(0.99) as f64 / 1e6,
        draws.value_at_quantile(0.95) as f64 / 1e6,
    );
}
