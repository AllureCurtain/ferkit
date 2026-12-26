//! Live visual preview renderer for image, QR code, barcode, SVG, color, and Markdown/HTML tools.
//!
//! Decodes `data:image/*;base64,...` outputs, raw `<svg ...>` markup, `color-convert`
//! JSON payloads, and `markdown-html` / `html-to-markdown` documents into native GPUI
//! visual widgets (plus clean binary export bytes).

use std::collections::HashSet;
use std::sync::Arc;

use ferkit_core::PreviewKind;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::views::dev_views::{
    parse_dev_interactive_preview, render_dev_interactive_preview, DevInteractivePreview,
    DevViewProps,
};
use crate::views::file_views::{
    parse_file_doc_preview, render_file_doc_preview, FileDocPreview, FileDocViewProps,
};
use crate::views::image_views::{
    parse_interactive_image_preview, render_interactive_image_preview, InteractiveImagePreview,
    InteractiveImageProps,
};
use crate::workspace::FerKitWorkspace;

/// Parsed visual preview artifact derived from a tool's output text.
#[derive(Clone, Debug)]
pub enum VisualPreview {
    /// Raster or SVG image pre-decoded into GPUI's [`RenderImage`] for instant, deterministic painting.
    Image {
        render_image: Arc<RenderImage>,
        width_px: u32,
        height_px: u32,
        format_label: &'static str,
        byte_len: usize,
        is_binary_exportable: bool,
    },
    /// Rich color swatch + WCAG 2.1 contrast preview for `color-convert`.
    Color(ColorPreviewData),
    /// Rendered Markdown document preview (e.g. `html-to-markdown` or `markdown-html` TOC mode).
    Markdown(SharedString),
    /// Rendered HTML document preview (e.g. `markdown-html` HTML mode).
    Html(SharedString),
    /// Specialized interactive file/document preview (archive tree, directory diff, duplicate groups, PDF pages, chunked Markdown).
    FileDoc(FileDocPreview),
    /// Specialized interactive image preview (palette swatches, before/after compare, interactive crop, watermark, CSS design).
    InteractiveImage(InteractiveImagePreview),
    /// Specialized interactive developer preview (regex table, cron builder, hex diff, structured diff changes).
    DevInteractive(DevInteractivePreview),
}

/// Borrowed UI state threaded into interactive visual preview renderers.
#[derive(Clone, Copy)]
pub struct InteractivePreviewState<'a> {
    pub collapsed_dirs: &'a HashSet<String>,
    pub selected_extract_paths: &'a HashSet<String>,
    pub active_pdf_page: usize,
    pub active_md_chunk: usize,
    pub image_compare_split: f32,
    pub image_compare_side_by_side: bool,
    pub image_preview_zoom: u16,
    pub crop_rect: (i64, i64, i64, i64),
    pub copied_swatch: Option<&'a str>,
    pub breaking_only_filter: bool,
    pub active_hex_diff_index: usize,
    pub watermark_position: &'a str,
    pub watermark_opacity: i64,
    pub watermark_margin: i64,
    pub gradient_type: &'a str,
    pub gradient_angle: i64,
}

#[derive(Clone, Debug)]
pub struct ColorPreviewData {
    pub hex: String,
    pub rgb_str: String,
    pub hsl_str: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub alpha: f32,
    pub contrast_white: f64,
    pub contrast_black: f64,
    pub recommended_fg: String,
}

/// Decoded binary payload extracted from an output text (e.g. `data:image/png;base64,...`),
/// used by `Save Output` to write genuine binary image files instead of text strings.
#[derive(Clone, Debug)]
pub struct ExportableBinary {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

/// Attempts to decode a `data:image/<mime>;base64,<payload>` string into raw bytes + format.
pub fn decode_data_uri_image(text: &str) -> Option<(ImageFormat, Vec<u8>)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.split(';').next()?.trim();
    let is_b64 = meta
        .split(';')
        .any(|p| p.trim().eq_ignore_ascii_case("base64"));
    if !is_b64 {
        return None;
    }
    let format = ImageFormat::from_mime_type(mime)?;
    let bytes = decode_base64_payload(payload)?;
    if bytes.is_empty() {
        return None;
    }
    Some((format, bytes))
}

/// Fast O(1) header sniffer for `data:image/<mime>;base64,...` that reads only the URI prefix
/// (no base64 decode or full-buffer copy) so Save dialogs on the UI thread stay instant.
pub fn sniff_data_uri_image_extension(prefix: &str) -> Option<&'static str> {
    let trimmed = prefix.trim_start();
    let rest = trimmed.strip_prefix("data:")?;
    let (meta, _) = rest.split_once(',')?;
    let mime = meta.split(';').next()?.trim();
    let is_b64 = meta
        .split(';')
        .any(|p| p.trim().eq_ignore_ascii_case("base64"));
    if !is_b64 {
        return None;
    }
    ImageFormat::from_mime_type(mime).map(ImageFormat::extension)
}

/// Extracts a saveable binary payload if the output is a `data:image/...;base64,...` URI.
pub fn extract_exportable_binary(text: &str) -> Option<ExportableBinary> {
    let (format, bytes) = decode_data_uri_image(text)?;
    Some(ExportableBinary {
        bytes,
        extension: format.extension(),
    })
}

/// Builds a tool-aware [`VisualPreview`], trying specialized interactive image and file/doc
/// previews before falling back to [`output_preview`].
pub fn output_preview_for_tool(
    tool_id: &str,
    output: &mut ferkit_core::ToolOutput,
    kind: PreviewKind,
    source_image_bytes: Option<&[u8]>,
    renderer: &SvgRenderer,
) -> Option<VisualPreview> {
    if let Some(interactive) =
        parse_interactive_image_preview(tool_id, output, source_image_bytes, renderer)
    {
        return Some(VisualPreview::InteractiveImage(interactive));
    }
    if let Some(file_doc) = parse_file_doc_preview(tool_id, output, renderer) {
        return Some(VisualPreview::FileDoc(file_doc));
    }
    if let Some(dev_preview) = parse_dev_interactive_preview(tool_id, output) {
        return Some(VisualPreview::DevInteractive(dev_preview));
    }
    output_preview(output, kind, renderer)
}

pub fn output_preview(
    output: &mut ferkit_core::ToolOutput,
    kind: PreviewKind,
    renderer: &SvgRenderer,
) -> Option<VisualPreview> {
    if let Some(png) = output.preview_png.take() {
        return build_image_preview(ImageFormat::Png, png, false, renderer);
    }
    if kind == PreviewKind::Image {
        if let Some(bin) = &output.binary {
            if let Some(format) = ImageFormat::from_mime_type(&bin.mime) {
                return build_image_preview(format, bin.bytes.clone(), true, renderer);
            }
        }
    }
    parse_visual_preview(kind, &output.text, renderer)
}

fn build_image_preview(
    format: ImageFormat,
    bytes: Vec<u8>,
    is_binary_exportable: bool,
    svg_renderer: &SvgRenderer,
) -> Option<VisualPreview> {
    let byte_len = bytes.len();
    let format_label = match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Webp => "WebP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Svg => "SVG",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Pnm => "PNM",
    };
    let image = Image::from_bytes(format, bytes);
    let render_image = image.to_image_data(svg_renderer.clone()).ok()?;
    let raw_size = render_image.size(0);
    if raw_size.width.0 <= 0 || raw_size.height.0 <= 0 {
        return None;
    }
    // `SvgRenderer::render_single_frame(..., 1.0)` rasterizes at 2x (`SMOOTH_SVG_SCALE_FACTOR`)
    // for Retina sharpness; divide by 2 to get logical SVG dimensions.
    let scale = if format == ImageFormat::Svg { 2 } else { 1 };
    let width_px = (raw_size.width.0 as u32 / scale).max(1);
    let height_px = (raw_size.height.0 as u32 / scale).max(1);
    Some(VisualPreview::Image {
        render_image,
        width_px,
        height_px,
        format_label,
        byte_len,
        is_binary_exportable,
    })
}

/// Builds a [`VisualPreview`] driven declaratively by `Tool::preview_kind` and output media detection.
pub fn parse_visual_preview(
    preview_kind: PreviewKind,
    output_text: &str,
    svg_renderer: &SvgRenderer,
) -> Option<VisualPreview> {
    let trimmed = output_text.trim();
    if trimmed.is_empty() {
        return None;
    }

    match preview_kind {
        PreviewKind::Color => {
            if let Some(color) = parse_color_preview(trimmed) {
                return Some(VisualPreview::Color(color));
            }
        }
        PreviewKind::Html if trimmed.len() <= 256 * 1024 && trimmed.starts_with('<') => {
            return Some(VisualPreview::Html(SharedString::from(trimmed.to_owned())));
        }
        PreviewKind::Markdown if trimmed.len() <= 256 * 1024 => {
            return Some(VisualPreview::Markdown(SharedString::from(
                trimmed.to_owned(),
            )));
        }
        _ => {}
    }

    // 1. Direct `data:image/*;base64,...` URI (qr-generate png-data-uri, image-inspect strip-to-*, barcode/svg data-uri)
    if let Some((format, bytes)) = decode_data_uri_image(trimmed) {
        return build_image_preview(format, bytes, true, svg_renderer);
    }

    // 2. HTML `<img src="data:image/...;base64,...">` wrapper (svg-placeholder html-img)
    if let Some(idx) = trimmed.find("data:image/") {
        let tail = &trimmed[idx..];
        let end = tail.find(['"', '\'', ')', ' ', '\n']).unwrap_or(tail.len());
        if let Some((format, bytes)) = decode_data_uri_image(&tail[..end]) {
            return build_image_preview(format, bytes, true, svg_renderer);
        }
    }

    // 3. Inline `<svg ...>...</svg>` markup (qr-generate svg, barcode-gen svg, svg-placeholder svg, xml-format svg)
    if let Some(svg_start) = trimmed.find("<svg") {
        if trimmed[svg_start..].contains("</svg>") {
            let svg_bytes = trimmed.as_bytes()[svg_start..].to_vec();
            return build_image_preview(ImageFormat::Svg, svg_bytes, false, svg_renderer);
        }
    }

    None
}

fn parse_color_preview(json_text: &str) -> Option<ColorPreviewData> {
    let v: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let ch = v.get("channels")?;
    let r = ch.get("r")?.as_u64()? as u8;
    let g = ch.get("g")?.as_u64()? as u8;
    let b = ch.get("b")?.as_u64()? as u8;
    let alpha = ch.get("alpha").and_then(|a| a.as_f64()).unwrap_or(1.0) as f32;
    let wcag = v.get("wcag")?;
    Some(ColorPreviewData {
        hex: v.get("hex")?.as_str()?.to_owned(),
        rgb_str: v.get("rgb")?.as_str()?.to_owned(),
        hsl_str: v.get("hsl")?.as_str()?.to_owned(),
        r,
        g,
        b,
        alpha,
        contrast_white: wcag
            .get("contrast_vs_white")
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0),
        contrast_black: wcag
            .get("contrast_vs_black")
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0),
        recommended_fg: wcag
            .get("recommended_foreground")
            .and_then(|x| x.as_str())
            .unwrap_or("#FFFFFF")
            .to_owned(),
    })
}

pub(crate) fn decode_base64_payload(input: &str) -> Option<Vec<u8>> {
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    use base64::Engine as _;

    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    STANDARD
        .decode(&cleaned)
        .or_else(|_| STANDARD_NO_PAD.decode(&cleaned))
        .or_else(|_| URL_SAFE.decode(&cleaned))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&cleaned))
        .ok()
}

fn rgba_to_hsla(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    let color = Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: a.clamp(0.0, 1.0),
    };
    color.into()
}

fn wcag_grade(ratio: f64) -> &'static str {
    if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA Large"
    } else {
        "Fail"
    }
}

/// Renders the visual preview pane (image canvas, color swatch + WCAG cards, or interactive file/image views).
pub fn render_visual_preview(
    preview: &VisualPreview,
    state: InteractivePreviewState<'_>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    match preview {
        VisualPreview::FileDoc(doc) => {
            return render_file_doc_preview(
                &FileDocViewProps {
                    preview: doc,
                    collapsed_dirs: state.collapsed_dirs,
                    selected_extract_paths: state.selected_extract_paths,
                    active_pdf_page: state.active_pdf_page,
                    active_md_chunk: state.active_md_chunk,
                    locale,
                },
                cx,
            );
        }
        VisualPreview::InteractiveImage(img_preview) => {
            return render_interactive_image_preview(
                &InteractiveImageProps {
                    preview: img_preview,
                    split_ratio: state.image_compare_split,
                    side_by_side: state.image_compare_side_by_side,
                    zoom_percent: state.image_preview_zoom,
                    crop_rect: state.crop_rect,
                    copied_swatch: state.copied_swatch,
                    watermark_position: state.watermark_position,
                    watermark_opacity: state.watermark_opacity,
                    watermark_margin: state.watermark_margin,
                    gradient_type: state.gradient_type,
                    gradient_angle: state.gradient_angle,
                    locale,
                },
                cx,
            );
        }
        VisualPreview::DevInteractive(dev_preview) => {
            return render_dev_interactive_preview(
                &DevViewProps {
                    preview: dev_preview,
                    breaking_only: state.breaking_only_filter,
                    active_hex_diff_index: state.active_hex_diff_index,
                    locale,
                },
                cx,
            );
        }
        _ => {}
    }
    let theme = cx.theme();
    match preview {
        VisualPreview::Image {
            render_image,
            width_px,
            height_px,
            format_label,
            byte_len,
            is_binary_exportable,
        } => {
            let img_arc = Arc::clone(render_image);
            let size_text = crate::theme::format_bytes(*byte_len);
            let dims_text = format!("{width_px} × {height_px}");
            let (nat_w, nat_h) = (*width_px as f32, *height_px as f32);
            let fit_scale = (440.0 / nat_w).min(340.0 / nat_h).min(1.0);
            let fit_w = (nat_w * fit_scale).max(48.0);
            let fit_h = (nat_h * fit_scale).max(48.0);
            let (cell_a, cell_b) = if theme.background.l < 0.5 {
                (hsla(0.0, 0.0, 0.22, 1.0), hsla(0.0, 0.0, 0.14, 1.0))
            } else {
                (hsla(0.0, 0.0, 0.96, 1.0), hsla(0.0, 0.0, 0.84, 1.0))
            };
            let checkerboard = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let tile = px(8.0);
                    let width = f32::from(bounds.size.width).max(0.0);
                    let height = f32::from(bounds.size.height).max(0.0);
                    let cols = (width / 8.0).ceil() as usize;
                    let rows = (height / 8.0).ceil() as usize;
                    for row in 0..rows {
                        let y = bounds.origin.y + tile * (row as f32);
                        let h = (bounds.origin.y + bounds.size.height - y).min(tile);
                        for col in 0..cols {
                            let x = bounds.origin.x + tile * (col as f32);
                            let w = (bounds.origin.x + bounds.size.width - x).min(tile);
                            let color = if ((row + col) & 1) == 0 {
                                cell_a
                            } else {
                                cell_b
                            };
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(x, y),
                                    size: size(w, h),
                                },
                                color,
                            ));
                        }
                    }
                },
            )
            .absolute()
            .inset_0();
            v_flex()
                .id("visual-preview-image-scroll")
                .size_full()
                .overflow_y_scroll()
                .items_center()
                .justify_center()
                .gap_4()
                .p_6()
                .bg(theme.background)
                .child(
                    div()
                        .relative()
                        .overflow_hidden()
                        .p_4()
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(theme.border)
                        .shadow_sm()
                        .child(checkerboard)
                        .child(
                            img(img_arc)
                                .relative()
                                .w(px(fit_w))
                                .h(px(fit_h))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(theme.secondary)
                                .text_color(theme.secondary_foreground)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(*format_label),
                        )
                        .child(dims_text)
                        .child("·")
                        .child(size_text),
                )
                .when(*is_binary_exportable, |col| {
                    col.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(locale.save_binary_hint()),
                    )
                })
                .into_any_element()
        }
        VisualPreview::Color(color) => {
            let swatch = rgba_to_hsla(color.r, color.g, color.b, color.alpha);
            let fg_on_swatch = if color.recommended_fg == "#000000" {
                gpui_kit::black()
            } else {
                gpui_kit::white()
            };
            let white_grade = wcag_grade(color.contrast_white);
            let black_grade = wcag_grade(color.contrast_black);

            v_flex()
                .id("visual-preview-color-scroll")
                .size_full()
                .overflow_y_scroll()
                .p_6()
                .gap_5()
                .bg(theme.background)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(locale.visual_preview_title()),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(120.0))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(swatch)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg_on_swatch)
                                .child(color.hex.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(fg_on_swatch)
                                .child(format!("{}  ·  {}", color.rgb_str, color.hsl_str)),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .p_3()
                                .gap_1()
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(theme.border)
                                .bg(gpui_kit::white())
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(swatch)
                                        .child(format!(
                                            "{}: {:.2}:1 ({white_grade})",
                                            locale.color_contrast_white(),
                                            color.contrast_white
                                        )),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(swatch)
                                        .child("Aa Bb 123 中文テスト"),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_3()
                                .gap_1()
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(theme.border)
                                .bg(gpui_kit::black())
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(swatch)
                                        .child(format!(
                                            "{}: {:.2}:1 ({black_grade})",
                                            locale.color_contrast_black(),
                                            color.contrast_black
                                        )),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(swatch)
                                        .child("Aa Bb 123 中文テスト"),
                                ),
                        ),
                )
                .into_any_element()
        }
        VisualPreview::Markdown(md) => v_flex()
            .id("visual-preview-markdown-scroll")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .bg(theme.background)
            .child(
                TextView::markdown("visual-preview-markdown-doc", md.clone())
                    .selectable(true)
                    .w_full(),
            )
            .into_any_element(),
        VisualPreview::Html(html) => v_flex()
            .id("visual-preview-html-scroll")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .bg(theme.background)
            .child(
                TextView::html("visual-preview-html-doc", html.clone())
                    .selectable(true)
                    .w_full(),
            )
            .into_any_element(),
        VisualPreview::FileDoc(_)
        | VisualPreview::InteractiveImage(_)
        | VisualPreview::DevInteractive(_) => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn svg_previews_rasterize_vector_shapes_and_text_labels() {
        use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

        let reg = ToolRegistry::with_builtin_tools();
        let renderer = SvgRenderer::new(Arc::new(gpui_kit::assets::Assets));

        // 1. barcode-gen: bars + bottom human-readable label text
        let bc_svg = reg
            .get("barcode-gen")
            .unwrap()
            .execute(
                &ToolInput::from_text("FERKIT-2026"),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap()
            .text;
        let Some(VisualPreview::Image {
            render_image: bc_img,
            width_px: bc_w,
            height_px: bc_h,
            format_label: "SVG",
            ..
        }) = parse_visual_preview(PreviewKind::Svg, &bc_svg, &renderer)
        else {
            panic!("barcode-gen must produce an SVG RenderImage preview");
        };
        assert!(bc_w >= 200 && bc_h >= 80);
        let bc_sz = bc_img.size(0);
        let bc_bytes = bc_img.as_bytes(0).unwrap();
        let (bw, bh) = (bc_sz.width.0 as usize, bc_sz.height.0 as usize);
        let label_dark_px = (bh * 80 / 100..bh)
            .flat_map(|y| (0..bw).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = (y * bw + x) * 4;
                bc_bytes[i] < 100 && bc_bytes[i + 1] < 100 && bc_bytes[i + 2] < 100
            })
            .count();
        assert!(
            label_dark_px > 50,
            "barcode-gen SVG preview must rasterize visible bottom label text (got {label_dark_px} px)"
        );

        // 2. svg-placeholder: dark background + centered light label text
        let ph_svg = reg
            .get("svg-placeholder")
            .unwrap()
            .execute(
                &ToolInput::from_text(""),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap()
            .text;
        let Some(VisualPreview::Image {
            render_image: ph_img,
            width_px: ph_w,
            height_px: ph_h,
            format_label: "SVG",
            ..
        }) = parse_visual_preview(PreviewKind::Svg, &ph_svg, &renderer)
        else {
            panic!("svg-placeholder must produce an SVG RenderImage preview");
        };
        assert_eq!((ph_w, ph_h), (640, 360));
        let ph_sz = ph_img.size(0);
        let ph_bytes = ph_img.as_bytes(0).unwrap();
        let (pw, ph) = (ph_sz.width.0 as usize, ph_sz.height.0 as usize);
        let center_light_px = (ph * 30 / 100..ph * 70 / 100)
            .flat_map(|y| (pw * 20 / 100..pw * 80 / 100).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = (y * pw + x) * 4;
                ph_bytes[i] > 180 && ph_bytes[i + 1] > 180 && ph_bytes[i + 2] > 180
            })
            .count();
        assert!(
            center_light_px > 500,
            "svg-placeholder SVG preview must rasterize visible centered text (got {center_light_px} px)"
        );
    }
}
