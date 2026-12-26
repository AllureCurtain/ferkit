use ferkit_core::{
    BinarySource, CancellationToken, Pipeline, ToolInput, ToolOptions, ToolOutput, ToolRegistry,
    ToolResult,
};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::json;
use std::io::{Cursor, Read};

fn execute(id: &str, input: &ToolInput, options: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = ToolRegistry::with_builtin_tools().get(id).unwrap();
    let opts = ToolOptions::from_pairs(&tool.options_schema(), options.iter().copied())?;
    tool.execute(input, &opts, &CancellationToken::new())
}
fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}
fn fixture() -> RgbaImage {
    RgbaImage::from_fn(2, 2, |x, _| {
        if x == 0 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    })
}
fn pixels(out: &ToolOutput) -> RgbaImage {
    image::load_from_memory(&out.binary.as_ref().unwrap().bytes)
        .unwrap()
        .into_rgba8()
}
fn pair(left: &RgbaImage, right: &RgbaImage) -> ToolInput {
    ToolInput::BinaryPair {
        left: BinarySource::Bytes(png(left)),
        right: BinarySource::Bytes(png(right)),
    }
}

#[test]
fn pixelmatch_alpha_mask_bounds_and_color_projection() {
    let a = fixture();
    let mut b = a.clone();
    b[(1, 1)] = Rgba([255, 255, 255, 255]);
    let diff = execute("image-diff", &pair(&a, &b), &[("diff_mask", "true")]).unwrap();
    let data = diff.structured.as_ref().unwrap();
    assert_eq!(data["difference_ratio"], 0.25);
    assert_eq!(data["bounds"], json!([1, 1, 1, 1]));
    assert_eq!(pixels(&diff)[(0, 0)][3], 0);
    assert_eq!(pixels(&diff)[(1, 1)], Rgba([255, 0, 0, 255]));
    let mut c = a;
    c[(1, 1)] = Rgba([0, 0, 0, 0]);
    b[(1, 1)] = Rgba([255, 255, 255, 0]);
    let same = execute("image-diff", &pair(&b, &c), &[("threshold", "0")]).unwrap();
    assert_eq!(same.structured.unwrap()["different_pixels"], 0);
    let neutral = execute(
        "color-blindness",
        &ToolInput::Bytes(png(&c)),
        &[("strength", "0")],
    )
    .unwrap();
    assert_eq!(pixels(&neutral), c);
    for (kind, reference) in [
        ("protanopia", [107i16, 92, 12]),
        ("deuteranopia", [164, 139, 0]),
        ("tritanopia", [255, 0, 77]),
    ] {
        let out = execute(
            "color-blindness",
            &ToolInput::Bytes(png(&c)),
            &[("vision", kind)],
        )
        .unwrap();
        let projected = pixels(&out);
        for (channel, expected) in reference.into_iter().enumerate() {
            assert!(
                (i16::from(projected[(0, 0)][channel]) - expected).abs() <= 1,
                "{kind}: {:?}",
                projected[(0, 0)]
            );
        }
        assert_eq!(projected[(1, 1)][3], 0);
    }
}
#[test]
fn transforms_preserve_pixels_proportions_and_quality_limits() {
    let img = fixture();
    let input = || ToolInput::Bytes(png(&img));
    let rotated = execute("image-crop", &input(), &[("height", "1"), ("rotate", "90")]).unwrap();
    let dst = pixels(&rotated);
    assert_eq!(dst.dimensions(), (1, 2));
    assert_eq!(dst[(0, 0)], img[(0, 0)]);
    assert_eq!(dst[(0, 1)], img[(1, 0)]);
    assert!(execute("image-crop", &input(), &[("width", "3")]).is_err());
    let palette = execute("image-palette", &input(), &[]).unwrap();
    assert!(palette.text.contains("#FF0000") && palette.text.contains("#0000FF"));
    let data = palette.structured.unwrap();
    assert_eq!(data["colors"].as_array().unwrap().len(), 2);
    assert_eq!(data["colors"][0]["ratio"], 0.5);
    let mark = RgbaImage::from_pixel(1, 1, Rgba([235, 10, 205, 255]));
    let transparent = execute("image-watermark", &pair(&img, &mark), &[("opacity", "0")]).unwrap();
    assert_eq!(pixels(&transparent), img);
    let tiled = execute(
        "image-watermark",
        &pair(&img, &mark),
        &[("position", "tile"), ("margin", "0"), ("opacity", "100")],
    )
    .unwrap();
    assert!(pixels(&tiled).pixels().all(|p| *p == mark[(0, 0)]));
    for fmt in ["png", "jpeg", "webp"] {
        let out = execute(
            "image-compress",
            &input(),
            &[("format", fmt), ("target_bytes", "1")],
        )
        .unwrap();
        assert_eq!(pixels(&out).dimensions(), (2, 2));
        let data = out.structured.unwrap();
        assert_eq!(data["target_met"], false);
        assert_eq!(data["output_bytes"], out.binary.unwrap().bytes.len());
    }
}
#[test]
fn image_recipe_emits_reproducible_icons_with_resolvable_manifest() {
    let p=Pipeline::parse("image-crop rotate=90 | image-compress input_encoding=previous-binary | image-watermark input_encoding=previous-binary mark=demo opacity=0 | favicon-gen input_encoding=previous-binary sizes=16,32,48").unwrap();
    let run = || {
        p.execute(
            &ToolRegistry::with_builtin_tools(),
            &ToolInput::Bytes(png(&fixture())),
            &CancellationToken::new(),
        )
        .unwrap()
        .final_output
        .binary
        .unwrap()
        .bytes
    };
    let a = run();
    assert_eq!(a, run());
    let mut zip = zip::ZipArchive::new(Cursor::new(a)).unwrap();
    let mut bytes = Vec::new();
    zip.by_name("favicon.ico")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let ico = ico::IconDir::read(Cursor::new(bytes)).unwrap();
    assert_eq!(
        ico.entries().iter().map(|e| e.width()).collect::<Vec<_>>(),
        [16, 32, 48]
    );
    let mut text = String::new();
    zip.by_name("site.webmanifest")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    for icon in manifest["icons"].as_array().unwrap() {
        assert!(zip.by_name(icon["src"].as_str().unwrap()).is_ok());
    }
}
#[test]
fn design_preview_keeps_css_and_svg_references() {
    let svg = r##"<svg viewBox="0 0 10 10"><!-- note --><defs><linearGradient id="g"/><mask id="m"/></defs><path d="M0.000 0 l10.001 0" mask="url(#m)" fill="url(#g)"/></svg>"##;
    let text = execute(
        "svg-optimize",
        &ToolInput::from_text(svg),
        &[("precision", "2")],
    )
    .unwrap()
    .text;
    assert!(
        text.contains("viewBox")
            && text.contains("url(#g)")
            && text.contains("url(#m)")
            && text.contains("M0 0h10")
            && !text.contains("note")
    );
    let gradient = execute(
        "gradient-gen",
        &ToolInput::from_text(
            r#"[{"color":"red","position":0},{"color":"transparent","position":100}]"#,
        ),
        &[("gradient_type", "conic"), ("angle", "50")],
    )
    .unwrap();
    assert!(gradient
        .text
        .contains("conic-gradient(from 50deg, red 0%, transparent 100%)"));
    assert!(gradient.preview_png.is_some() && gradient.binary.is_none());
    let shadow = execute(
        "css-shadow",
        &ToolInput::from_text(
            r#"[{"x":1,"y":2,"color":"red"},{"x":-1,"y":3,"color":"blue","inset":true}]"#,
        ),
        &[],
    )
    .unwrap();
    assert_eq!(
        shadow.text,
        "box-shadow: 1px 2px 0px 0px red,\n  inset -1px 3px 0px 0px blue;"
    );
}
#[test]
fn styled_qr_reads_back_and_retail_check_digits_are_validated() {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    let logo = format!("data:image/png;base64,{}", STANDARD.encode(png(&fixture())));
    let qr = execute(
        "qr-generate",
        &ToolInput::from_text("二维码 FerKit"),
        &[
            ("ec_level", "H"),
            ("render", "png-data-uri"),
            ("foreground", "#012345"),
            ("transparent", "true"),
            ("roundness", "35"),
            ("finder_style", "rounded"),
            ("logo", &logo),
            ("logo_size", "20"),
        ],
    )
    .unwrap();
    assert_eq!(pixels(&qr)[(0, 0)][3], 0);
    let decoded = execute(
        "qr-decode",
        &ToolInput::Bytes(qr.binary.unwrap().bytes),
        &[],
    )
    .unwrap();
    assert_eq!(decoded.text, "二维码 FerKit");
    for (kind, raw, expected, len) in [
        ("ean8", "9638507", "96385074", 67),
        ("upca", "03600029145", "036000291452", 95),
        ("code39", "ABC", "ABC", 79),
    ] {
        let out = execute(
            "barcode-gen",
            &ToolInput::from_text(raw),
            &[("symbology", kind)],
        )
        .unwrap()
        .structured
        .unwrap();
        assert_eq!(out["label"], expected);
        assert_eq!(out["modules"], len);
    }
    assert!(execute(
        "barcode-gen",
        &ToolInput::from_text("96385071"),
        &[("symbology", "ean8")]
    )
    .is_err());
    assert!(execute(
        "barcode-gen",
        &ToolInput::from_text("FerKit"),
        &[("symbology", "datamatrix")]
    )
    .unwrap()
    .text
    .contains("<path"));
    let avif = execute(
        "image-inspect",
        &ToolInput::Bytes(png(&fixture())),
        &[("mode", "strip-to-avif")],
    )
    .unwrap();
    assert_eq!(&avif.binary.unwrap().bytes[4..12], b"ftypavif");
}
