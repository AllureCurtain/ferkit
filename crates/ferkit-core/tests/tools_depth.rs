//! Integration tests for W2-A tool depth & real-usability upgrades:
//! - `code-format`: AST-grade JS (`oxc`) & CSS (`malva`), improved auto-detection
//! - `image-compress` / `image-watermark`: optimal PNG color types, lossy quantization + `target_bytes`, per-char font fallback
//! - `svg-optimize`: default attribute stripping, whitespace normalization, empty `<g>` removal
//! - `archive-inspect`: `.tar.zst` inspection, extraction, and decompression bomb protection
//! - `code-diff`: Python & Go structural diff with comments, strings, operators, and delimiter validation
//! - `cjk-text` & sample inputs: 162-tool samples and expanded SC <-> TC phrase disambiguation

use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};

fn registry() -> &'static ToolRegistry {
    static REG: std::sync::OnceLock<ToolRegistry> = std::sync::OnceLock::new();
    REG.get_or_init(ToolRegistry::with_builtin_tools)
}

fn run(id: &str, input: &ToolInput, opts: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = registry()
        .get(id)
        .unwrap_or_else(|| panic!("tool `{id}` missing"));
    let parsed = ToolOptions::from_pairs(&tool.options_schema(), opts.iter().copied())?;
    tool.execute(input, &parsed, &CancellationToken::new())
}

fn run_ok(id: &str, input: &ToolInput, opts: &[(&str, &str)]) -> ToolOutput {
    run(id, input, opts).unwrap_or_else(|e| panic!("`{id}` failed: {e}"))
}

// ---------------------------------------------------------------------------
// 1. code-format: AST-grade JS (oxc) & CSS (malva) + auto-detection
// ---------------------------------------------------------------------------

#[cfg(feature = "format-dev")]
#[test]
fn code_format_js_ast_and_css_malva() {
    let js_src = "export const calc=(items)=>{const re=/[a-z]+/gi;return items.map(x=>`${x}:${re.test(x)}`);};";
    let pretty = run_ok(
        "code-format",
        &ToolInput::from_text(js_src),
        &[("language", "js"), ("mode", "pretty"), ("indent", "2")],
    );
    assert!(
        pretty.text.contains('\n'),
        "expected multi-line JS:\n{}",
        pretty.text
    );
    assert!(pretty.text.contains("/[a-z]+/gi"));
    assert!(pretty.text.contains("`${x}:${re.test(x)}`"));

    let minified = run_ok(
        "code-format",
        &ToolInput::from_text(&pretty.text),
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(minified.text.len() < pretty.text.len());
    assert!(minified.text.contains("/[a-z]+/gi"));

    // ASI preservation in minify mode
    let asi = "let a = 1\nlet b = 2\nfunction f() {\n  return\n  a + b\n}\n";
    let asi_min = run_ok(
        "code-format",
        &ToolInput::from_text(asi),
        &[("language", "js"), ("mode", "minify")],
    );
    assert!(asi_min.text.contains("let a=1\nlet b=2"));
    assert!(asi_min.text.contains("return\na+b"));

    // CSS pretty via malva
    let css_src =
        ".card{display:flex;gap:12px;color:#fff;}@media (min-width:600px){.card{padding:16px;}}";
    let css_pretty = run_ok(
        "code-format",
        &ToolInput::from_text(css_src),
        &[("language", "css"), ("mode", "pretty"), ("indent", "2")],
    );
    assert!(css_pretty.text.contains("display: flex;"));
    assert!(
        css_pretty.text.contains("@media (min-width: 600px)")
            || css_pretty.text.contains("@media (min-width:600px)")
    );
    assert!(css_pretty.text.lines().count() >= 6);

    // Auto-detection for tsx, jsx, typescript, scss
    let cases = [
        (
            "export function Card({ title }: { title: string }) { return <div>{title}</div>; }",
            "tsx",
        ),
        (
            "export const Badge = () => <span className=\"ok\" />;",
            "jsx",
        ),
        ("interface User { id: number; name: string; }", "typescript"),
        (
            "$accent: #2563eb; .btn { &:hover { color: $accent; } }",
            "scss",
        ),
    ];
    for (src, expected_lang) in cases {
        let out = run_ok(
            "code-format",
            &ToolInput::from_text(src),
            &[("language", "auto"), ("mode", "pretty")],
        );
        let meta = out.structured.as_ref().expect("structured metadata");
        assert_eq!(
            meta["language"], expected_lang,
            "auto-detect mismatch for {src:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. image-compress PNG color-type optimization & target_bytes quantization
// ---------------------------------------------------------------------------

#[cfg(feature = "image-design")]
fn encode_rgba_png(img: &image::RgbaImage) -> Vec<u8> {
    use image::codecs::png::PngEncoder;
    use image::ImageEncoder;
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(
            img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("encode rgba png");
    out
}

#[cfg(feature = "image-design")]
#[test]
fn image_compress_png_optimal_color_types_and_target_bytes() {
    // 1) Opaque color image -> rgb8 (PNG IHDR color type 2)
    let opaque_color = image::RgbaImage::from_fn(32, 32, |x, y| {
        image::Rgba([(x * 8) as u8, (y * 8) as u8, 120, 255])
    });
    let opaque_png = encode_rgba_png(&opaque_color);
    let out_rgb = run_ok(
        "image-compress",
        &ToolInput::Bytes(opaque_png),
        &[("format", "png"), ("quality", "100")],
    );
    let meta_rgb = out_rgb.structured.as_ref().expect("structured");
    assert_eq!(meta_rgb["color_type"], "rgb8");
    let bytes_rgb = &out_rgb.binary.as_ref().expect("binary").bytes;
    assert_eq!(bytes_rgb[25], 2, "PNG IHDR color type should be RGB (2)");
    assert!(image::load_from_memory(bytes_rgb).is_ok());

    // 2) Opaque monochrome image -> l8 (PNG IHDR color type 0)
    let opaque_gray = image::RgbaImage::from_fn(32, 32, |x, y| {
        let g = ((x + y) * 4) as u8;
        image::Rgba([g, g, g, 255])
    });
    let out_l8 = run_ok(
        "image-compress",
        &ToolInput::Bytes(encode_rgba_png(&opaque_gray)),
        &[("format", "png"), ("quality", "100")],
    );
    assert_eq!(out_l8.structured.as_ref().unwrap()["color_type"], "l8");
    assert_eq!(out_l8.binary.as_ref().unwrap().bytes[25], 0);

    // 3) Transparent monochrome image -> la8 (PNG IHDR color type 4)
    let alpha_gray = image::RgbaImage::from_fn(32, 32, |x, y| {
        let g = ((x * 7) % 256) as u8;
        let a = if (x + y) % 2 == 0 { 255 } else { 128 };
        image::Rgba([g, g, g, a])
    });
    let out_la8 = run_ok(
        "image-compress",
        &ToolInput::Bytes(encode_rgba_png(&alpha_gray)),
        &[("format", "png"), ("quality", "100")],
    );
    assert_eq!(out_la8.structured.as_ref().unwrap()["color_type"], "la8");
    assert_eq!(out_la8.binary.as_ref().unwrap().bytes[25], 4);

    // 4) High-entropy image with target_bytes -> lossy quantization meets target
    let noisy = image::RgbaImage::from_fn(96, 96, |x, y| {
        let h = x
            .wrapping_mul(374_761_393)
            .wrapping_add(y.wrapping_mul(668_265_263));
        let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        image::Rgba([
            (h & 0xff) as u8,
            ((h >> 8) & 0xff) as u8,
            ((h >> 16) & 0xff) as u8,
            255,
        ])
    });
    let noisy_png = encode_rgba_png(&noisy);
    let lossless = run_ok(
        "image-compress",
        &ToolInput::Bytes(noisy_png.clone()),
        &[("format", "png"), ("quality", "100")],
    );
    let lossless_len = lossless.binary.as_ref().unwrap().bytes.len();
    let target = (lossless_len * 3) / 4;
    let target_str = target.to_string();
    let compressed = run_ok(
        "image-compress",
        &ToolInput::Bytes(noisy_png),
        &[
            ("format", "png"),
            ("quality", "95"),
            ("target_bytes", &target_str),
        ],
    );
    let cmeta = compressed.structured.as_ref().unwrap();
    let cbytes = &compressed.binary.as_ref().unwrap().bytes;
    assert_eq!(
        cmeta["target_met"],
        true,
        "expected PNG target_bytes {target} to be met; got {}",
        cbytes.len()
    );
    assert!(cbytes.len() <= target);
    assert!(cbytes.len() < lossless_len);
    assert!(image::load_from_memory(cbytes).is_ok());
}

// ---------------------------------------------------------------------------
// 3. svg-optimize: default attrs, whitespace normalization, empty <g> removal
// ---------------------------------------------------------------------------

#[cfg(feature = "image-design")]
#[test]
fn svg_optimize_strips_defaults_normalizes_ws_and_drops_empty_groups() {
    let raw = r##"<svg xmlns="http://www.w3.org/2000/svg" version="1.1" viewBox=" 0,  0,  100   200 ">
        <defs>
            <linearGradient id="grad1"><stop offset="0%" stop-color="#fff"/></linearGradient>
        </defs>
        <g></g>
        <g/>
        <g><g>  <!-- nested empty --> </g></g>
        <g opacity="1"></g>
        <g id="keep-empty"></g>
        <polygon class="  hero   icon  " points=" 10,20   30, 40   50,60 " fill-opacity="1" stroke-opacity="1.0" opacity="100%"/>
        <text id="label">Keep   spaces</text>
        <style>.hero { fill: url(#grad1); }</style>
    </svg>"##;
    let out = run_ok("svg-optimize", &ToolInput::from_text(raw), &[]);
    let svg = &out.text;
    assert!(
        !svg.contains("version=\"1.1\""),
        "redundant version should be stripped: {svg}"
    );
    assert!(
        !svg.contains("fill-opacity="),
        "redundant fill-opacity should be stripped: {svg}"
    );
    assert!(
        !svg.contains("stroke-opacity="),
        "redundant stroke-opacity should be stripped: {svg}"
    );
    assert!(
        !svg.contains("opacity="),
        "redundant opacity should be stripped: {svg}"
    );
    assert!(
        svg.contains("viewBox=\"0 0 100 200\""),
        "viewBox should be normalized: {svg}"
    );
    assert!(
        svg.contains("points=\"10 20 30 40 50 60\""),
        "points should be normalized: {svg}"
    );
    assert!(
        svg.contains("class=\"hero icon\""),
        "class whitespace should collapse: {svg}"
    );
    assert!(
        !svg.contains("<g/>") && !svg.contains("<g></g>"),
        "empty plain <g> should be dropped: {svg}"
    );
    assert!(
        svg.contains("id=\"keep-empty\""),
        "group with id must be preserved: {svg}"
    );
    assert!(
        svg.contains("linearGradient") && svg.contains("id=\"grad1\""),
        "defs/gradient must be preserved: {svg}"
    );
    assert!(
        svg.contains("<text id=\"label\">Keep   spaces</text>"),
        "text whitespace must be preserved: {svg}"
    );
    assert!(
        svg.contains("<style>.hero { fill: url(#grad1); }</style>"),
        "style must be preserved: {svg}"
    );
}

// ---------------------------------------------------------------------------
// 4. archive-inspect: .tar.zst inspect, extract & decompression bomb limit
// ---------------------------------------------------------------------------

#[cfg(feature = "file-docs-core")]
#[test]
fn archive_inspect_supports_tar_zst_and_blocks_bombs() {
    use std::io::{Cursor, Read};

    let mut tar_builder = tar::Builder::new(Vec::new());
    for (path, body) in [
        ("docs/readme.txt", &b"hello zstd tar"[..]),
        ("src/main.rs", &b"fn main() {}"[..]),
    ] {
        let mut hdr = tar::Header::new_gnu();
        hdr.set_size(body.len() as u64);
        hdr.set_cksum();
        tar_builder
            .append_data(&mut hdr, path, body)
            .expect("append tar entry");
    }
    let tar_bytes = tar_builder.into_inner().expect("finish tar");
    let zst_bytes = zstd::stream::encode_all(Cursor::new(&tar_bytes), 3).expect("encode zstd");
    assert!(zst_bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]));

    // Inspect
    let inspected = run_ok("archive-inspect", &ToolInput::Bytes(zst_bytes.clone()), &[]);
    let meta = inspected.structured.as_ref().expect("structured");
    assert_eq!(meta["format"], "tar.zst");
    assert_eq!(meta["entry_count"], 2);

    // Extract single file
    let extracted = run_ok(
        "archive-inspect",
        &ToolInput::Bytes(zst_bytes),
        &[("extract", r#"["docs/readme.txt"]"#)],
    );
    let zip_bytes = &extracted.binary.as_ref().expect("extracted zip").bytes;
    let mut zip = zip::ZipArchive::new(Cursor::new(zip_bytes)).expect("open extracted zip");
    let mut content = Vec::new();
    zip.by_name("docs/readme.txt")
        .expect("entry in zip")
        .read_to_end(&mut content)
        .expect("read entry");
    assert_eq!(content, b"hello zstd tar");

    // Decompression bomb: single 129 MiB zeroed TAR entry compressed with zstd (tiny on disk)
    let mut bomb_tar = Vec::new();
    let bomb_size: u64 = 129 * 1024 * 1024;
    let mut hdr = tar::Header::new_gnu();
    hdr.set_path("bomb.bin").expect("set path");
    hdr.set_size(bomb_size);
    hdr.set_entry_type(tar::EntryType::Regular);
    hdr.set_cksum();
    bomb_tar.extend_from_slice(hdr.as_bytes());
    let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 1).expect("zstd encoder");
    std::io::Write::write_all(&mut encoder, &bomb_tar).expect("write tar header");
    let zero_block = vec![0u8; 1024 * 1024];
    for _ in 0..130 {
        std::io::Write::write_all(&mut encoder, &zero_block).expect("write bomb chunk");
    }
    let bomb_zst = encoder.finish().expect("finish bomb zstd");
    assert!(
        run("archive-inspect", &ToolInput::Bytes(bomb_zst), &[]).is_err(),
        "archive-inspect must reject >128 MiB tar.zst bomb"
    );
}

// ---------------------------------------------------------------------------
// 5. code-diff: Python & Go structural diff
// ---------------------------------------------------------------------------

#[cfg(feature = "text-diff")]
#[test]
fn code_diff_supports_python_and_go_structural_diff() {
    let tool = registry().get("code-diff").expect("code-diff");
    let py_opts = ToolOptions::from_pairs(&tool.options_schema(), [("language", "python")])
        .expect("python opts");
    let go_opts =
        ToolOptions::from_pairs(&tool.options_schema(), [("language", "go")]).expect("go opts");
    assert_eq!(tool.syntax_languages(&py_opts), (Some("python"), None));
    assert_eq!(tool.syntax_languages(&go_opts), (Some("go"), None));

    // Python: formatting + comment changes ignored when ignore_comments=true
    let py_left = r#"
# old comment
def greet(name):
    msg = f"hello {name}"
    doc = """multi
line"""
    return (name := msg)
"#;
    let py_right = r#"
def greet( name ):
    # new comment
    msg   =   f"hello {name}"
    doc = """multi
line"""
    return ( name := msg )
"#;
    let py_eq = run_ok(
        "code-diff",
        &ToolInput::from_pair(py_left, py_right),
        &[("language", "python"), ("ignore_comments", "true")],
    );
    assert_eq!(py_eq.structured.as_ref().unwrap()["equal"], true);

    let py_with_comments = run_ok(
        "code-diff",
        &ToolInput::from_pair(py_left, py_right),
        &[("language", "python"), ("ignore_comments", "false")],
    );
    assert_eq!(
        py_with_comments.structured.as_ref().unwrap()["equal"],
        false
    );

    // Python: unbalanced delimiter rejected in error mode, falls back in text mode
    assert!(run(
        "code-diff",
        &ToolInput::from_pair("def f(x:\n    return x", "def f(x):\n    return x"),
        &[("language", "python"), ("fallback", "error")],
    )
    .is_err());
    let py_fb = run_ok(
        "code-diff",
        &ToolInput::from_pair("def f(x:\n    return x", "def f(x):\n    return x"),
        &[("language", "python"), ("fallback", "text")],
    );
    assert!(py_fb.text.starts_with("Text fallback:"));

    // Go: formatting + line/block comment changes ignored when ignore_comments=true
    let go_left = r#"
package main
// old comment
func run(ch chan int) int {
    raw := `hello
world`
    r := 'a'
    _ = raw
    _ = r
    return <-ch
}
"#;
    let go_right = r#"
package main
/* different block comment */
func run( ch chan int ) int {
    raw:=`hello
world`
    r:='a'
    _=raw
    _=r
    return <-ch
}
"#;
    let go_eq = run_ok(
        "code-diff",
        &ToolInput::from_pair(go_left, go_right),
        &[("language", "go"), ("ignore_comments", "true")],
    );
    assert_eq!(go_eq.structured.as_ref().unwrap()["equal"], true);

    let go_changed = run_ok(
        "code-diff",
        &ToolInput::from_pair(
            "package main\nfunc f() int { return 1 }",
            "package main\nfunc f() int { return 2 }",
        ),
        &[("language", "go")],
    );
    assert_eq!(go_changed.structured.as_ref().unwrap()["equal"], false);
    assert!(run(
        "code-diff",
        &ToolInput::from_pair("package main\nfunc f() {", "package main\nfunc f() {}"),
        &[("language", "go"), ("fallback", "error")],
    )
    .is_err());
}

// ---------------------------------------------------------------------------
// 6. Updated 162-tool sample inputs & expanded CJK SC <-> TC phrases
// ---------------------------------------------------------------------------

#[test]
fn updated_162_tool_samples_and_expanded_cjk_phrases() {
    let sample_tools = [
        "cjk-text",
        "llm-token",
        "html-to-markdown",
        "email-inspect",
        "meta-tags",
    ];
    for id in sample_tools {
        if let Some(tool) = registry().get(id) {
            let sample = tool
                .sample_input()
                .unwrap_or_else(|| panic!("`{id}` missing sample_input"));
            assert!(
                sample.left.contains("162"),
                "`{id}` sample_input should mention 162 tools: {}",
                sample.left
            );
            assert!(
                !sample.left.contains("112"),
                "`{id}` sample_input still contains stale 112: {}",
                sample.left
            );
        }
    }

    #[cfg(feature = "text-diff")]
    {
        let phrase_cases = [
            ("覆盖率", "覆蓋率"),
            ("二进制", "二進制"),
            ("脏数据", "髒數據"),
            ("标签", "標籤"),
            ("发布", "發佈"),
            ("缓冲区", "緩衝區"),
            ("托管", "託管"),
            ("控制台", "控制臺"),
            ("合并分支", "合併分支"),
            ("松耦合", "鬆耦合"),
        ];
        for (sc, tc) in phrase_cases {
            let to_tc = run_ok(
                "cjk-text",
                &ToolInput::from_text(sc),
                &[("mode", "sc-to-tc")],
            );
            assert_eq!(to_tc.text, tc, "sc-to-tc failed for {sc}");
            let to_sc = run_ok(
                "cjk-text",
                &ToolInput::from_text(tc),
                &[("mode", "tc-to-sc")],
            );
            assert_eq!(to_sc.text, sc, "tc-to-sc failed for {tc}");
        }
    }
}
