use super::super::samples::SAMPLE_QR_PNG_DATA_URI as SAMPLE;
use super::{colors, compare, css, edit, icons, svg};
use crate::{
    BinarySource, CancellationToken, OptionSpec, PreviewKind, Tool, ToolCategory, ToolError,
    ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult, ToolSample,
};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::io::Cursor;

#[derive(Clone, Copy)]
enum Design {
    Diff,
    Compress,
    Crop,
    Palette,
    Watermark,
    Favicon,
    Svg,
    Vision,
    Gradient,
    Shadow,
}

pub(super) fn register(registry: &mut ToolRegistry) {
    for tool in [
        Design::Diff,
        Design::Compress,
        Design::Crop,
        Design::Palette,
        Design::Watermark,
        Design::Favicon,
        Design::Svg,
        Design::Vision,
        Design::Gradient,
        Design::Shadow,
    ] {
        registry.register(tool);
    }
}

impl Tool for Design {
    fn id(&self) -> &'static str {
        match self {
            Self::Diff => "image-diff",
            Self::Compress => "image-compress",
            Self::Crop => "image-crop",
            Self::Palette => "image-palette",
            Self::Watermark => "image-watermark",
            Self::Favicon => "favicon-gen",
            Self::Svg => "svg-optimize",
            Self::Vision => "color-blindness",
            Self::Gradient => "gradient-gen",
            Self::Shadow => "css-shadow",
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Diff => "Image Diff",
            Self::Compress => "Image Compression",
            Self::Crop => "Crop & Rotate",
            Self::Palette => "Image Palette",
            Self::Watermark => "Watermark",
            Self::Favicon => "Favicon Generator",
            Self::Svg => "SVG Optimizer",
            Self::Vision => "Color Vision Simulator",
            Self::Gradient => "CSS Gradient",
            Self::Shadow => "CSS Shadow",
        }
    }
    fn summary(&self) -> &'static str {
        match self {
            Self::Diff => "Compare pixels using OKLab HyAB and export a difference mask",
            Self::Compress => "Compress PNG, JPEG or WebP with a size target",
            Self::Crop => "Crop a region, rotate, flip and resize proportionally",
            Self::Palette => "Extract dominant colors, their proportions and CSS variables",
            Self::Watermark => "Place or tile text or an image with adjustable opacity",
            Self::Favicon => "Package PNG icons, a multi-size ICO, HTML and a web manifest",
            Self::Svg => "Compact SVG paths and remove metadata while retaining references",
            Self::Vision => {
                "Simulate protanopia, deuteranopia or tritanopia using Brettel projection"
            }
            Self::Gradient => {
                "Generate linear, radial or conic CSS gradients from JSON color stops"
            }
            Self::Shadow => "Compose layered CSS box shadows from JSON",
        }
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::ImageDesign
    }
    fn keywords(&self) -> &'static [&'static str] {
        match self {
            Self::Gradient | Self::Shadow | Self::Palette => &["css", "design", "color"],
            Self::Favicon => &["icon", "ico", "manifest", "zip"],
            Self::Svg => &["svg", "xml", "vector", "minify"],
            Self::Diff => &["pixelmatch", "compare", "mask"],
            _ => &["png", "jpeg", "webp", "photo", "image"],
        }
    }
    fn is_two_pane(&self) -> bool {
        matches!(self, Self::Diff | Self::Watermark)
    }
    fn accepts_binary_pair(&self) -> bool {
        self.is_two_pane()
    }
    fn accepts_binary_input(&self) -> bool {
        matches!(
            self,
            Self::Diff
                | Self::Compress
                | Self::Crop
                | Self::Palette
                | Self::Watermark
                | Self::Favicon
                | Self::Vision
        )
    }
    fn is_deterministic(&self) -> bool {
        !matches!(self, Self::Watermark)
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(match self {
            Self::Diff => ToolSample::pair(SAMPLE, SAMPLE),
            Self::Watermark => ToolSample::pair(SAMPLE, "FerKit"),
            Self::Gradient => ToolSample::single(
                r##"[{"color":"#154b70","position":0},{"color":"#36cab4","position":100}]"##,
            ),
            Self::Shadow => ToolSample::single(
                r#"[{"x":0,"y":6,"blur":14,"spread":1,"color":"rgba(32,55,90,0.3)"}]"#,
            ),
            Self::Svg => ToolSample::single(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><!-- triangle --><path fill="#4278ce" d="M0.000 0.000 L20 0 L10 20 Z"/></svg>"##,
            ),
            _ => ToolSample::single(SAMPLE),
        })
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        match self {
            Self::Gradient | Self::Shadow => (Some("json"), Some("css")),
            Self::Svg => (Some("xml"), Some("xml")),
            Self::Palette => (None, Some("css")),
            _ => (None, Some("json")),
        }
    }
    fn output_extension(&self, opts: &ToolOptions) -> &'static str {
        match self {
            Self::Favicon => "zip",
            Self::Svg => "svg",
            Self::Gradient | Self::Shadow | Self::Palette => "css",
            Self::Compress => match opts.get_str("format", "png") {
                "jpeg" => "jpg",
                "webp" => "webp",
                _ => "png",
            },
            _ => "png",
        }
    }
    fn preview_kind(&self, _: &ToolOptions) -> PreviewKind {
        match self {
            Self::Svg => PreviewKind::Svg,
            Self::Favicon => PreviewKind::None,
            _ => PreviewKind::Image,
        }
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        use OptionSpec as O;
        let mut specs = match self {
            Self::Diff => vec![
                integer(
                    "threshold",
                    "Threshold (%)",
                    "OKLab HyAB threshold as a percentage",
                    10,
                    0,
                    100,
                ),
                O::bool_opt(
                    "include_aa",
                    "Include Antialiasing",
                    "Count antialiased edges as differences",
                    false,
                ),
                O::bool_opt(
                    "checkerboard",
                    "Checkerboard",
                    "Composite transparency over a checkerboard instead of white",
                    true,
                ),
                O::bool_opt(
                    "diff_mask",
                    "Difference Mask",
                    "Leave matching pixels transparent",
                    false,
                ),
                integer(
                    "alpha",
                    "Background Opacity (%)",
                    "Grayscale context in the difference image",
                    10,
                    0,
                    100,
                ),
                O::text_opt(
                    "diff_color",
                    "Difference Color",
                    "Highlight changed pixels",
                    "#ff0000",
                ),
                O::text_opt(
                    "diff_color_alt",
                    "Darker Color",
                    "Separate color for darkened pixels",
                    "",
                ),
            ],
            Self::Compress => vec![
                O::select_opt(
                    "format",
                    "Format",
                    "Target encoding",
                    vec!["png", "jpeg", "webp"],
                    "png",
                ),
                integer(
                    "quality",
                    "Quality",
                    "JPEG and WebP quality, PNG is lossless",
                    85,
                    1,
                    100,
                ),
                integer(
                    "target_bytes",
                    "Target Bytes",
                    "Find the highest tested quality within the size limit, 0 disables",
                    0,
                    0,
                    1_000_000_000,
                ),
            ],
            Self::Crop => vec![
                integer("x", "X", "Left pixel", 0, 0, 16383),
                integer("y", "Y", "Top pixel", 0, 0, 16383),
                integer("width", "Width", "Crop width, 0 to right edge", 0, 0, 16384),
                integer(
                    "height",
                    "Height",
                    "Crop height, 0 to bottom edge",
                    0,
                    0,
                    16384,
                ),
                O::select_opt(
                    "rotate",
                    "Rotate",
                    "Clockwise degrees after cropping",
                    vec!["0", "90", "180", "270"],
                    "0",
                ),
                O::select_opt(
                    "flip",
                    "Flip",
                    "Mirror after rotation",
                    vec!["none", "horizontal", "vertical", "both"],
                    "none",
                ),
                integer(
                    "resize_width",
                    "Resize Width",
                    "Proportional output width, 0 keeps the current size",
                    0,
                    0,
                    16384,
                ),
            ],
            Self::Palette => vec![integer(
                "colors",
                "Colors",
                "Maximum number of color groups",
                6,
                1,
                32,
            )],
            Self::Watermark => vec![
                O::select_opt(
                    "position",
                    "Position",
                    "Placement within the image",
                    vec![
                        "top-left",
                        "top-right",
                        "center",
                        "bottom-left",
                        "bottom-right",
                        "tile",
                    ],
                    "bottom-right",
                ),
                integer("opacity", "Opacity (%)", "Watermark opacity", 50, 0, 100),
                integer(
                    "margin",
                    "Margin",
                    "Pixel inset or tile spacing",
                    8,
                    0,
                    8192,
                ),
                integer(
                    "font_size",
                    "Font Size",
                    "Text height in pixels",
                    24,
                    1,
                    512,
                ),
                O::text_opt("color", "Color", "CSS text color", "#222222"),
                O::text_opt(
                    "mark",
                    "Pipeline Watermark",
                    "Text or image data URI when using the previous binary attachment",
                    "",
                )
                .as_wide(),
            ],
            Self::Favicon => vec![O::text_opt(
                "sizes",
                "Icon Sizes",
                "Comma-separated square sizes, ICO supports up to 256",
                "16,32,48,180,192,512",
            )],
            Self::Svg => vec![
                integer(
                    "precision",
                    "Precision",
                    "Fractional digits retained in path coordinates",
                    3,
                    0,
                    12,
                ),
                O::bool_opt(
                    "remove_metadata",
                    "Remove Metadata",
                    "Remove editor metadata and comments",
                    true,
                ),
            ],
            Self::Vision => vec![
                O::select_opt(
                    "vision",
                    "Color Vision",
                    "Simulated color vision deficiency",
                    vec!["protanopia", "deuteranopia", "tritanopia"],
                    "protanopia",
                ),
                integer(
                    "strength",
                    "Strength (%)",
                    "Blend in linear RGB",
                    100,
                    0,
                    100,
                ),
            ],
            Self::Gradient => vec![
                O::select_opt(
                    "gradient_type",
                    "Gradient Type",
                    "CSS gradient geometry",
                    vec!["linear", "radial", "conic"],
                    "linear",
                ),
                integer(
                    "angle",
                    "Angle",
                    "Clockwise degrees from the top",
                    90,
                    -360,
                    360,
                ),
            ],
            Self::Shadow => Vec::new(),
        };
        if !matches!(self, Self::Svg | Self::Gradient | Self::Shadow) {
            specs.push(O::select_opt(
                "input_encoding",
                "Input Encoding",
                "Use an image file, data URI or previous binary output",
                vec!["auto", "data-uri", "previous-binary"],
                "auto",
            ));
        }
        specs
    }
    fn execute(
        &self,
        input: &ToolInput,
        opts: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        match self {
            Self::Svg => return svg::optimize(&input.try_borrow_text()?, opts, cancel),
            Self::Gradient => return css::gradient(&input.try_borrow_text()?, opts, cancel),
            Self::Shadow => return css::shadow(&input.try_borrow_text()?, cancel),
            _ => {}
        }
        let (left, right) = sources(input, self.is_two_pane(), opts)?;
        let image = decode(&left)?;
        cancel.check()?;
        let result = match self {
            Self::Diff => compare::diff(&image, &decode(&right)?, opts, cancel),
            Self::Compress => edit::compress(image, left.len(), opts, cancel),
            Self::Crop => edit::crop(image, opts),
            Self::Palette => colors::palette(&image, opts, cancel),
            Self::Watermark => edit::watermark(image, &right, opts, cancel),
            Self::Favicon => icons::generate(image, opts, cancel),
            Self::Vision => colors::simulate(image, opts, cancel),
            _ => Err(ToolError::Execution(format!(
                "unhandled image design tool `{}`",
                self.id()
            ))),
        }?;
        cancel.check()?;
        Ok(result)
    }
}

const MAX_IMAGE_FILE_BYTES: usize = 64 * 1024 * 1024;

fn integer(
    key: &'static str,
    label: &'static str,
    desc: &'static str,
    default: i64,
    min: i64,
    max: i64,
) -> OptionSpec {
    OptionSpec::int_opt(key, label, desc, default, Some(min), Some(max))
}

pub(super) fn invalid(err: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(err.to_string())
}

fn read_file_bounded(path: &std::path::Path) -> ToolResult<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(invalid)?;
    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    let mut data = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(invalid)?;
        if n == 0 {
            break;
        }
        if data.len().saturating_add(n) > MAX_IMAGE_FILE_BYTES {
            return Err(invalid("Image input exceeds 64 MiB limit"));
        }
        data.extend_from_slice(&buf[..n]);
    }
    Ok(data)
}

fn read_input_bounded(input: &ToolInput) -> ToolResult<Vec<u8>> {
    let mut data = Vec::new();
    input.for_each_chunk(|chunk| {
        if data.len().saturating_add(chunk.len()) > MAX_IMAGE_FILE_BYTES {
            return Err(invalid("Image input exceeds 64 MiB limit"));
        }
        data.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(data)
}

fn source_bytes(source: &BinarySource) -> ToolResult<Cow<'_, [u8]>> {
    match source {
        BinarySource::Bytes(bytes) => {
            if bytes.len() > MAX_IMAGE_FILE_BYTES {
                return Err(invalid("Image input exceeds 64 MiB limit"));
            }
            Ok(Cow::Borrowed(bytes))
        }
        BinarySource::File(path) => read_file_bounded(path).map(Cow::Owned),
    }
}

fn inline(raw: &str) -> ToolResult<Vec<u8>> {
    let payload = super::super::util::strip_data_uri(raw.trim()).map_or(raw.trim(), |(_, p)| p);
    let bytes = super::super::util::decode_base64_auto(payload).map_err(invalid)?;
    if bytes.len() > MAX_IMAGE_FILE_BYTES {
        return Err(invalid("Image input exceeds 64 MiB limit"));
    }
    Ok(bytes)
}

fn mark_bytes(raw: &str) -> ToolResult<Vec<u8>> {
    if raw.trim().starts_with("data:") {
        inline(raw)
    } else {
        Ok(raw.as_bytes().to_vec())
    }
}

type ImageSources<'a> = (Cow<'a, [u8]>, Cow<'a, [u8]>);

fn sources<'a>(
    input: &'a ToolInput,
    pair: bool,
    opts: &ToolOptions,
) -> ToolResult<ImageSources<'a>> {
    if let ToolInput::BinaryPair { left, right } = input {
        return Ok((source_bytes(left)?, source_bytes(right)?));
    }
    if pair && !matches!(input, ToolInput::Bytes(_) | ToolInput::File(_)) {
        if let Some((left, right)) = input.try_borrow_pair()? {
            return Ok((Cow::Owned(inline(&left)?), Cow::Owned(mark_bytes(&right)?)));
        }
    }
    let left = match input {
        ToolInput::Bytes(bytes) => {
            if bytes.len() > MAX_IMAGE_FILE_BYTES {
                return Err(invalid("Image input exceeds 64 MiB limit"));
            }
            Cow::Borrowed(bytes.as_slice())
        }
        ToolInput::File(_) | ToolInput::Stdin => Cow::Owned(read_input_bounded(input)?),
        _ => Cow::Owned(inline(&input.try_borrow_text()?)?),
    };
    let right = mark_bytes(opts.get_str("mark", ""))?;
    if pair && right.is_empty() {
        return Err(invalid("Expected a second image or watermark"));
    }
    Ok((left, Cow::Owned(right)))
}

pub(super) fn decode(bytes: &[u8]) -> ToolResult<RgbaImage> {
    let mut img = super::super::raster::decode_image_bounded(bytes, None)?;
    if let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)) {
        if let Some(orientation) = exif
            .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
            .and_then(|f| f.value.get_uint(0))
            .and_then(|v| image::metadata::Orientation::from_exif(v as u8))
        {
            img.apply_orientation(orientation);
        }
    }
    Ok(img.into_rgba8())
}

pub(super) fn color(raw: &str) -> ToolResult<Rgba<u8>> {
    Ok(Rgba(
        raw.parse::<csscolorparser::Color>()
            .map_err(invalid)?
            .to_rgba8(),
    ))
}

pub(super) fn png(img: &RgbaImage) -> ToolResult<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png).map_err(invalid)?;
    Ok(buf.into_inner())
}

pub(super) fn report(data: Value) -> ToolResult<ToolOutput> {
    Ok(ToolOutput::with_structured(
        serde_json::to_string_pretty(&data).map_err(invalid)?,
        data,
    ))
}

pub(super) fn edited(image: &RgbaImage, mut data: Value) -> ToolResult<ToolOutput> {
    let bytes = png(image)?;
    data["width"] = json!(image.width());
    data["height"] = json!(image.height());
    data["output_bytes"] = json!(bytes.len());
    Ok(report(data)?.with_binary(bytes, "image/png"))
}
