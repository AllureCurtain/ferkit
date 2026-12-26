//! Dedicated interactive visual previews for `image-design` tools:
//! - `image-palette`: proportional color ribbon + click-to-copy swatch grid
//! - `image-diff` / `image-compress` / `color-blindness`: split slider & side-by-side compare with zoom
//! - `image-crop`: interactive drag selection box + aspect-ratio presets + live cropped preview
//! - `image-watermark`: anchor grid + tile/opacity/margin quick controls + live preview
//! - `gradient-gen` / `css-shadow`: live CSS design preview with type, angle & preset controls

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use ferkit_core::ToolOutput;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::workspace::FerKitWorkspace;

#[derive(Clone, Debug)]
pub enum InteractiveImagePreview {
    Palette {
        swatches: Vec<PaletteSwatch>,
        visible_pixels: u64,
    },
    Compare {
        before: Arc<RenderImage>,
        after: Arc<RenderImage>,
        width_px: u32,
        height_px: u32,
        before_label: &'static str,
        after_label: &'static str,
        before_bytes: usize,
        after_bytes: usize,
        format_label: &'static str,
    },
    Crop {
        source: Arc<RenderImage>,
        output: Arc<RenderImage>,
        source_width: u32,
        source_height: u32,
        output_width: u32,
        output_height: u32,
        format_label: &'static str,
        byte_len: usize,
    },
    Watermark {
        output: Arc<RenderImage>,
        width_px: u32,
        height_px: u32,
        format_label: &'static str,
        byte_len: usize,
    },
    CssDesign {
        tool_id: &'static str,
        preview: Arc<RenderImage>,
        width_px: u32,
        height_px: u32,
        css_snippet: String,
    },
}

#[derive(Clone, Debug)]
pub struct PaletteSwatch {
    pub hex: String,
    pub rgb: [u8; 3],
    pub ratio: f64,
    pub count: u64,
}

pub struct InteractiveImageProps<'a> {
    pub preview: &'a InteractiveImagePreview,
    pub split_ratio: f32,
    pub side_by_side: bool,
    pub zoom_percent: u16,
    pub crop_rect: (i64, i64, i64, i64),
    pub copied_swatch: Option<&'a str>,
    pub watermark_position: &'a str,
    pub watermark_opacity: i64,
    pub watermark_margin: i64,
    pub gradient_type: &'a str,
    pub gradient_angle: i64,
    pub locale: Locale,
}

pub fn parse_interactive_image_preview(
    tool_id: &str,
    output: &ToolOutput,
    source_image_bytes: Option<&[u8]>,
    svg_renderer: &SvgRenderer,
) -> Option<InteractiveImagePreview> {
    match tool_id {
        "image-palette" => parse_palette_preview(output),
        "image-diff" => {
            parse_compare_preview(output, source_image_bytes?, svg_renderer, "Before", "Diff")
        }
        "image-compress" => parse_compare_preview(
            output,
            source_image_bytes?,
            svg_renderer,
            "Original",
            "Compressed",
        ),
        "color-blindness" => parse_compare_preview(
            output,
            source_image_bytes?,
            svg_renderer,
            "Original",
            "Simulated",
        ),
        "image-crop" => parse_crop_preview(output, source_image_bytes?, svg_renderer),
        "image-watermark" => parse_watermark_preview(output, svg_renderer),
        "gradient-gen" => parse_css_design_preview("gradient-gen", output, svg_renderer),
        "css-shadow" => parse_css_design_preview("css-shadow", output, svg_renderer),
        _ => None,
    }
}

pub fn render_interactive_image_preview(
    props: &InteractiveImageProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    match props.preview {
        InteractiveImagePreview::Palette {
            swatches,
            visible_pixels,
        } => render_palette_preview(
            swatches,
            *visible_pixels,
            props.copied_swatch,
            props.locale,
            cx,
        ),
        InteractiveImagePreview::Compare {
            before,
            after,
            width_px,
            height_px,
            before_label,
            after_label,
            before_bytes,
            after_bytes,
            format_label,
        } => render_compare_preview(
            &ComparePreviewProps {
                before,
                after,
                width_px: *width_px,
                height_px: *height_px,
                before_label,
                after_label,
                before_bytes: *before_bytes,
                after_bytes: *after_bytes,
                format_label,
                split_ratio: props.split_ratio,
                side_by_side: props.side_by_side,
                zoom_percent: props.zoom_percent,
                locale: props.locale,
            },
            cx,
        ),
        InteractiveImagePreview::Crop {
            source,
            output,
            source_width,
            source_height,
            output_width,
            output_height,
            format_label,
            byte_len,
        } => render_crop_preview(
            &CropPreviewProps {
                source,
                output,
                source_width: *source_width,
                source_height: *source_height,
                output_width: *output_width,
                output_height: *output_height,
                format_label,
                byte_len: *byte_len,
                crop_rect: props.crop_rect,
                locale: props.locale,
            },
            cx,
        ),
        InteractiveImagePreview::Watermark {
            output,
            width_px,
            height_px,
            format_label,
            byte_len,
        } => render_watermark_preview(
            &WatermarkPreviewProps {
                output,
                width_px: *width_px,
                height_px: *height_px,
                format_label,
                byte_len: *byte_len,
                position: props.watermark_position,
                opacity: props.watermark_opacity,
                margin: props.watermark_margin,
                locale: props.locale,
            },
            cx,
        ),
        InteractiveImagePreview::CssDesign {
            tool_id,
            preview,
            width_px,
            height_px,
            css_snippet,
        } => render_css_design_preview(
            &CssDesignPreviewProps {
                tool_id,
                preview,
                width_px: *width_px,
                height_px: *height_px,
                css_snippet,
                gradient_type: props.gradient_type,
                gradient_angle: props.gradient_angle,
                locale: props.locale,
            },
            cx,
        ),
    }
}

fn format_label_for(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Webp => "WebP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Svg => "SVG",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Pnm => "PNM",
    }
}

fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if bytes.starts_with(b"BM") {
        Some(ImageFormat::Bmp)
    } else if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        Some(ImageFormat::Ico)
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        Some(ImageFormat::Tiff)
    } else {
        let trimmed = std::str::from_utf8(bytes).ok()?.trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            Some(ImageFormat::Svg)
        } else {
            None
        }
    }
}

fn decode_render_image(
    format: ImageFormat,
    bytes: Vec<u8>,
    svg_renderer: &SvgRenderer,
) -> Option<(Arc<RenderImage>, u32, u32)> {
    let image = Image::from_bytes(format, bytes);
    let render_image = image.to_image_data(svg_renderer.clone()).ok()?;
    let raw_size = render_image.size(0);
    if raw_size.width.0 <= 0 || raw_size.height.0 <= 0 {
        return None;
    }
    let scale = if format == ImageFormat::Svg { 2 } else { 1 };
    let width_px = (raw_size.width.0 as u32 / scale).max(1);
    let height_px = (raw_size.height.0 as u32 / scale).max(1);
    Some((render_image, width_px, height_px))
}

fn decode_output_image(
    output: &ToolOutput,
    svg_renderer: &SvgRenderer,
) -> Option<(Arc<RenderImage>, u32, u32, &'static str, usize)> {
    if let Some(bin) = &output.binary {
        if let Some(format) = ImageFormat::from_mime_type(&bin.mime) {
            let byte_len = bin.bytes.len();
            let (render_image, w, h) =
                decode_render_image(format, bin.bytes.clone(), svg_renderer)?;
            return Some((render_image, w, h, format_label_for(format), byte_len));
        }
    }
    if let Some(png) = &output.preview_png {
        let byte_len = png.len();
        let (render_image, w, h) =
            decode_render_image(ImageFormat::Png, png.clone(), svg_renderer)?;
        return Some((render_image, w, h, "PNG", byte_len));
    }
    None
}

fn parse_palette_preview(output: &ToolOutput) -> Option<InteractiveImagePreview> {
    let structured = output.structured.as_ref()?;
    let colors = structured.get("colors")?.as_array()?;
    let mut swatches = Vec::with_capacity(colors.len());

    for item in colors {
        let Some(hex) = item.get("hex").and_then(Value::as_str) else {
            continue;
        };
        let Some(rgb_arr) = item.get("rgb").and_then(Value::as_array) else {
            continue;
        };
        if rgb_arr.len() < 3 {
            continue;
        }
        let r = rgb_arr[0].as_u64()? as u8;
        let g = rgb_arr[1].as_u64()? as u8;
        let b = rgb_arr[2].as_u64()? as u8;
        let count = item.get("count").and_then(Value::as_u64).unwrap_or(0);
        let ratio = item.get("ratio").and_then(Value::as_f64).unwrap_or(0.0);
        swatches.push(PaletteSwatch {
            hex: hex.to_owned(),
            rgb: [r, g, b],
            ratio,
            count,
        });
    }

    if swatches.is_empty() {
        return None;
    }

    let visible_pixels = structured
        .get("visible_pixels")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| swatches.iter().map(|s| s.count).sum());

    Some(InteractiveImagePreview::Palette {
        swatches,
        visible_pixels,
    })
}

fn parse_compare_preview(
    output: &ToolOutput,
    source_bytes: &[u8],
    svg_renderer: &SvgRenderer,
    before_label: &'static str,
    after_label: &'static str,
) -> Option<InteractiveImagePreview> {
    let before_fmt = sniff_image_format(source_bytes)?;
    let (before, before_w, before_h) =
        decode_render_image(before_fmt, source_bytes.to_vec(), svg_renderer)?;
    let (after, after_w, after_h, format_label, after_bytes) =
        decode_output_image(output, svg_renderer)?;

    Some(InteractiveImagePreview::Compare {
        before,
        after,
        width_px: after_w.max(before_w),
        height_px: after_h.max(before_h),
        before_label,
        after_label,
        before_bytes: source_bytes.len(),
        after_bytes,
        format_label,
    })
}

fn parse_crop_preview(
    output: &ToolOutput,
    source_bytes: &[u8],
    svg_renderer: &SvgRenderer,
) -> Option<InteractiveImagePreview> {
    let source_fmt = sniff_image_format(source_bytes)?;
    let (source, source_width, source_height) =
        decode_render_image(source_fmt, source_bytes.to_vec(), svg_renderer)?;
    let (output_img, output_width, output_height, format_label, byte_len) =
        decode_output_image(output, svg_renderer)?;

    Some(InteractiveImagePreview::Crop {
        source,
        output: output_img,
        source_width,
        source_height,
        output_width,
        output_height,
        format_label,
        byte_len,
    })
}

fn parse_watermark_preview(
    output: &ToolOutput,
    svg_renderer: &SvgRenderer,
) -> Option<InteractiveImagePreview> {
    let (output_img, width_px, height_px, format_label, byte_len) =
        decode_output_image(output, svg_renderer)?;
    Some(InteractiveImagePreview::Watermark {
        output: output_img,
        width_px,
        height_px,
        format_label,
        byte_len,
    })
}

fn parse_css_design_preview(
    tool_id: &'static str,
    output: &ToolOutput,
    svg_renderer: &SvgRenderer,
) -> Option<InteractiveImagePreview> {
    let (preview, width_px, height_px, _, _) = decode_output_image(output, svg_renderer)?;
    Some(InteractiveImagePreview::CssDesign {
        tool_id,
        preview,
        width_px,
        height_px,
        css_snippet: output.text.trim().to_owned(),
    })
}

fn with_alpha(c: Hsla, a: f32) -> Hsla {
    hsla(c.h, c.s, c.l, a)
}

fn rgb_to_hsla(rgb: [u8; 3]) -> Hsla {
    Rgba {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a: 1.0,
    }
    .into()
}

fn readable_fg(rgb: [u8; 3]) -> Hsla {
    let luma = 0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2]);
    if luma >= 150.0 {
        gpui_kit::black()
    } else {
        gpui_kit::white()
    }
}

fn checkerboard_layer(is_dark: bool) -> AnyElement {
    let (cell_a, cell_b) = if is_dark {
        (hsla(0.0, 0.0, 0.22, 1.0), hsla(0.0, 0.0, 0.14, 1.0))
    } else {
        (hsla(0.0, 0.0, 0.96, 1.0), hsla(0.0, 0.0, 0.84, 1.0))
    };
    canvas(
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
    .inset_0()
    .into_any_element()
}

fn render_palette_preview(
    swatches: &[PaletteSwatch],
    visible_pixels: u64,
    copied_swatch: Option<&str>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();

    let mut ribbon = h_flex()
        .w_full()
        .h(px(40.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border);

    let total_ratio: f64 = swatches.iter().map(|s| s.ratio.max(0.0)).sum();
    let fallback_share = if swatches.is_empty() {
        1.0
    } else {
        1.0 / (swatches.len() as f32)
    };
    for (idx, swatch) in swatches.iter().enumerate() {
        let color = rgb_to_hsla(swatch.rgb);
        let pct = if total_ratio > f64::EPSILON {
            (swatch.ratio.max(0.0) / total_ratio).clamp(0.01, 1.0) as f32
        } else {
            fallback_share
        };
        let hex_for_click = swatch.hex.clone();
        ribbon = ribbon.child(
            div()
                .id(("palette-ribbon-seg", idx))
                .h_full()
                .w(relative(pct))
                .bg(color)
                .cursor_pointer()
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.copy_palette_swatch(hex_for_click.clone(), cx);
                })),
        );
    }

    let mut grid = h_flex().w_full().flex_wrap().gap_3();
    for (idx, swatch) in swatches.iter().enumerate() {
        let color = rgb_to_hsla(swatch.rgb);
        let fg = readable_fg(swatch.rgb);
        let is_copied = copied_swatch.is_some_and(|c| c.eq_ignore_ascii_case(&swatch.hex));
        let [r, g, b] = swatch.rgb;
        let hex_for_click = swatch.hex.clone();

        grid = grid.child(
            v_flex()
                .id(("palette-swatch-card", idx))
                .w(px(156.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if is_copied {
                    theme.primary
                } else {
                    theme.border
                })
                .bg(theme.secondary)
                .overflow_hidden()
                .cursor_pointer()
                .hover(|h| h.border_color(theme.primary))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.copy_palette_swatch(hex_for_click.clone(), cx);
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(64.0))
                        .bg(color)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(is_copied, |el| {
                            el.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(hsla(0.0, 0.0, 0.0, 0.35))
                                    .text_color(fg)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("✓ {}", locale.ui("copied_status"))),
                            )
                        }),
                )
                .child(
                    v_flex()
                        .p_2()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.foreground)
                                        .child(swatch.hex.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.primary)
                                        .child(format!("{:.1}%", swatch.ratio * 100.0)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("rgb({r}, {g}, {b})")),
                        ),
                ),
        );
    }

    v_flex()
        .id("palette-preview-scroll")
        .size_full()
        .overflow_y_scroll()
        .p_5()
        .gap_4()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(format!("{} swatches", swatches.len())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{visible_pixels} visible pixels")),
                ),
        )
        .child(ribbon)
        .child(grid)
        .into_any_element()
}

fn compute_display_size(
    width_px: u32,
    height_px: u32,
    zoom_percent: u16,
    max_w: f32,
    max_h: f32,
) -> (f32, f32) {
    let nat_w = (width_px.max(1)) as f32;
    let nat_h = (height_px.max(1)) as f32;
    if zoom_percent == 0 {
        let scale = (max_w / nat_w).min(max_h / nat_h).min(1.0);
        ((nat_w * scale).max(48.0), (nat_h * scale).max(48.0))
    } else {
        let factor = f32::from(zoom_percent) / 100.0;
        (
            (nat_w * factor).clamp(32.0, 2400.0),
            (nat_h * factor).clamp(32.0, 2400.0),
        )
    }
}

struct ComparePreviewProps<'a> {
    before: &'a Arc<RenderImage>,
    after: &'a Arc<RenderImage>,
    width_px: u32,
    height_px: u32,
    before_label: &'static str,
    after_label: &'static str,
    before_bytes: usize,
    after_bytes: usize,
    format_label: &'static str,
    split_ratio: f32,
    side_by_side: bool,
    zoom_percent: u16,
    locale: Locale,
}

fn render_compare_preview(
    props: &ComparePreviewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &ComparePreviewProps {
        before,
        after,
        width_px,
        height_px,
        before_label,
        after_label,
        before_bytes,
        after_bytes,
        format_label,
        split_ratio,
        side_by_side,
        zoom_percent,
        locale,
    } = props;
    let theme = cx.theme().clone();
    let is_dark = theme.background.l < 0.5;
    let ratio = split_ratio.clamp(0.0, 1.0);

    let delta_pct = if before_bytes > 0 {
        ((after_bytes as f64 - before_bytes as f64) / before_bytes as f64) * 100.0
    } else {
        0.0
    };
    let size_summary = format!(
        "{format_label} · {} → {} ({:+.1}%)",
        format_bytes(before_bytes),
        format_bytes(after_bytes),
        delta_pct
    );

    let mode_label = if side_by_side {
        locale.ui("preview_split_view")
    } else {
        locale.ui("preview_side_by_side")
    };

    let mut zoom_bar = h_flex().items_center().gap_1();
    for (idx, (z, label)) in [
        (0u16, locale.ui("preview_zoom_fit")),
        (50u16, "50%"),
        (100u16, "100%"),
        (200u16, "200%"),
    ]
    .into_iter()
    .enumerate()
    {
        let btn = Button::new(("compare-zoom-btn", idx))
            .xsmall()
            .label(label)
            .on_click(cx.listener(move |ws, _, _, cx| {
                ws.set_image_preview_zoom(z, cx);
            }));
        let btn = if zoom_percent == z {
            btn.primary()
        } else {
            btn.ghost()
        };
        zoom_bar = zoom_bar.child(btn);
    }

    let toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("compare-mode-toggle")
                        .xsmall()
                        .ghost()
                        .label(mode_label)
                        .on_click(cx.listener(|ws, _, _, cx| {
                            ws.toggle_image_compare_side_by_side(cx);
                        })),
                )
                .child(zoom_bar),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(size_summary),
        );

    let body = if side_by_side {
        let (disp_w, disp_h) =
            compute_display_size(width_px, height_px, zoom_percent, 320.0, 320.0);
        h_flex()
            .id("compare-side-by-side-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .items_start()
            .justify_center()
            .flex_wrap()
            .gap_4()
            .p_4()
            .child(compare_card(
                Arc::clone(before),
                before_label,
                before_bytes,
                disp_w,
                disp_h,
                is_dark,
                &theme,
            ))
            .child(compare_card(
                Arc::clone(after),
                after_label,
                after_bytes,
                disp_w,
                disp_h,
                is_dark,
                &theme,
            ))
            .into_any_element()
    } else {
        let (disp_w, disp_h) =
            compute_display_size(width_px, height_px, zoom_percent, 480.0, 360.0);
        let split_x = disp_w * ratio;

        let track_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let bounds_for_canvas = Rc::clone(&track_bounds);
        let bounds_for_down = Rc::clone(&track_bounds);
        let bounds_for_move = Rc::clone(&track_bounds);

        let track_canvas = canvas(
            move |bounds, _, _| {
                bounds_for_canvas.set(Some(bounds));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();

        let track_w = disp_w.max(220.0);
        let thumb_left = (track_w * ratio - 7.0).clamp(0.0, (track_w - 14.0).max(0.0));
        let slider_track = div()
            .id("compare-slider-track")
            .relative()
            .w(px(track_w))
            .h(px(22.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, event: &MouseDownEvent, _, cx| {
                    if let Some(bounds) = bounds_for_down.get() {
                        let w = f32::from(bounds.size.width).max(1.0);
                        let rel = ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / w)
                            .clamp(0.0, 1.0);
                        ws.set_image_compare_split(rel, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |ws, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    if let Some(bounds) = bounds_for_move.get() {
                        let w = f32::from(bounds.size.width).max(1.0);
                        let rel = ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / w)
                            .clamp(0.0, 1.0);
                        ws.set_image_compare_split(rel, cx);
                    }
                }
            }))
            .child(track_canvas)
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(theme.border)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(ratio)).bg(theme.primary)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(thumb_left))
                    .size(px(14.0))
                    .rounded(px(7.0))
                    .bg(theme.primary)
                    .border_1()
                    .border_color(theme.background),
            );

        let mut presets = h_flex().items_center().gap_1();
        for (idx, (pct_val, label)) in [
            (0.0f32, "0%"),
            (0.25f32, "25%"),
            (0.5f32, "50%"),
            (0.75f32, "75%"),
            (1.0f32, "100%"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = (ratio - pct_val).abs() < 0.02;
            let btn = Button::new(("compare-split-preset", idx))
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.set_image_compare_split(pct_val, cx);
                }));
            let btn = if active { btn.primary() } else { btn.ghost() };
            presets = presets.child(btn);
        }

        v_flex()
            .id("compare-split-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .gap_3()
            .p_4()
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .p_3()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(theme.border)
                    .shadow_sm()
                    .child(checkerboard_layer(is_dark))
                    .child(
                        div()
                            .relative()
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .child(
                                img(Arc::clone(before))
                                    .w(px(disp_w))
                                    .h(px(disp_h))
                                    .object_fit(ObjectFit::Contain),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .w(px(split_x))
                                    .h(px(disp_h))
                                    .overflow_hidden()
                                    .child(
                                        img(Arc::clone(after))
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .w(px(disp_w))
                                            .h(px(disp_h))
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(px((split_x - 1.0).max(0.0)))
                                    .w(px(2.0))
                                    .h_full()
                                    .bg(theme.primary),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{after_label} ({:.0}%)", ratio * 100.0))
                    .child("|")
                    .child(format!("{before_label} ({:.0}%)", (1.0 - ratio) * 100.0)),
            )
            .child(slider_track)
            .child(presets)
            .into_any_element()
    };

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(toolbar)
        .child(body)
        .into_any_element()
}

fn compare_card(
    image: Arc<RenderImage>,
    label: &'static str,
    byte_len: usize,
    disp_w: f32,
    disp_h: f32,
    is_dark: bool,
    theme: &gpui_kit::component::theme::Theme,
) -> impl IntoElement {
    v_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .relative()
                .overflow_hidden()
                .p_3()
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .child(checkerboard_layer(is_dark))
                .child(
                    img(image)
                        .relative()
                        .w(px(disp_w))
                        .h(px(disp_h))
                        .object_fit(ObjectFit::Contain),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{label} · {}", format_bytes(byte_len))),
        )
}

fn centered_aspect_crop(src_w: u32, src_h: u32, num: u32, den: u32) -> (i64, i64, i64, i64) {
    let sw = src_w.max(1) as f64;
    let sh = src_h.max(1) as f64;
    let target = (num as f64) / (den.max(1) as f64);
    let (cw, ch) = if sw / sh > target {
        ((sh * target).round() as i64, sh as i64)
    } else {
        (sw as i64, (sw / target).round() as i64)
    };
    let cw = cw.clamp(1, src_w.max(1) as i64);
    let ch = ch.clamp(1, src_h.max(1) as i64);
    let x = ((src_w as i64 - cw) / 2).max(0);
    let y = ((src_h as i64 - ch) / 2).max(0);
    (x, y, cw, ch)
}

struct CropPreviewProps<'a> {
    source: &'a Arc<RenderImage>,
    output: &'a Arc<RenderImage>,
    source_width: u32,
    source_height: u32,
    output_width: u32,
    output_height: u32,
    format_label: &'static str,
    byte_len: usize,
    crop_rect: (i64, i64, i64, i64),
    locale: Locale,
}

fn render_crop_preview(
    props: &CropPreviewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &CropPreviewProps {
        source,
        output,
        source_width,
        source_height,
        output_width,
        output_height,
        format_label,
        byte_len,
        crop_rect,
        locale,
    } = props;
    let theme = cx.theme().clone();
    let is_dark = theme.background.l < 0.5;

    let sw_i = i64::from(source_width.max(1));
    let sh_i = i64::from(source_height.max(1));
    let eff_x = crop_rect.0.clamp(0, sw_i.saturating_sub(1));
    let eff_y = crop_rect.1.clamp(0, sh_i.saturating_sub(1));
    let eff_w = if crop_rect.2 <= 0 {
        sw_i - eff_x
    } else {
        crop_rect.2.clamp(1, sw_i - eff_x)
    };
    let eff_h = if crop_rect.3 <= 0 {
        sh_i - eff_y
    } else {
        crop_rect.3.clamp(1, sh_i - eff_y)
    };

    let (src_disp_w, src_disp_h) =
        compute_display_size(source_width, source_height, 0, 340.0, 320.0);
    let (out_disp_w, out_disp_h) =
        compute_display_size(output_width, output_height, 0, 340.0, 320.0);

    let sel_left = (eff_x as f32 / sw_i as f32) * src_disp_w;
    let sel_top = (eff_y as f32 / sh_i as f32) * src_disp_h;
    let sel_w = ((eff_w as f32 / sw_i as f32) * src_disp_w).max(2.0);
    let sel_h = ((eff_h as f32 / sh_i as f32) * src_disp_h).max(2.0);

    let img_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));

    let bounds_for_canvas = Rc::clone(&img_bounds);
    let bounds_for_up = Rc::clone(&img_bounds);

    let bounds_tracker = canvas(
        move |bounds, _, _| {
            bounds_for_canvas.set(Some(bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();

    let (sq_x, sq_y, sq_w, sq_h) = centered_aspect_crop(source_width, source_height, 1, 1);
    let (wide_x, wide_y, wide_w, wide_h) = centered_aspect_crop(source_width, source_height, 16, 9);
    let (std_x, std_y, std_w, std_h) = centered_aspect_crop(source_width, source_height, 4, 3);
    let c50_w = (sw_i / 2).max(1);
    let c50_h = (sh_i / 2).max(1);
    let c50_x = (sw_i - c50_w) / 2;
    let c50_y = (sh_i - c50_h) / 2;

    let toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .child(
                    Button::new("crop-preset-1-1")
                        .xsmall()
                        .ghost()
                        .label("1:1")
                        .on_click(cx.listener(move |ws, _, window, cx| {
                            ws.apply_interactive_crop_rect(sq_x, sq_y, sq_w, sq_h, window, cx);
                        })),
                )
                .child(
                    Button::new("crop-preset-16-9")
                        .xsmall()
                        .ghost()
                        .label("16:9")
                        .on_click(cx.listener(move |ws, _, window, cx| {
                            ws.apply_interactive_crop_rect(
                                wide_x, wide_y, wide_w, wide_h, window, cx,
                            );
                        })),
                )
                .child(
                    Button::new("crop-preset-4-3")
                        .xsmall()
                        .ghost()
                        .label("4:3")
                        .on_click(cx.listener(move |ws, _, window, cx| {
                            ws.apply_interactive_crop_rect(std_x, std_y, std_w, std_h, window, cx);
                        })),
                )
                .child(
                    Button::new("crop-preset-center-50")
                        .xsmall()
                        .ghost()
                        .label("Center 50%")
                        .on_click(cx.listener(move |ws, _, window, cx| {
                            ws.apply_interactive_crop_rect(c50_x, c50_y, c50_w, c50_h, window, cx);
                        })),
                )
                .child(
                    Button::new("crop-preset-reset")
                        .xsmall()
                        .ghost()
                        .label(locale.ui("preview_reset_crop"))
                        .on_click(cx.listener(|ws, _, window, cx| {
                            ws.apply_interactive_crop_rect(0, 0, 0, 0, window, cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(with_alpha(theme.primary, 0.16))
                        .text_color(theme.primary)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{eff_x}, {eff_y} · {eff_w} × {eff_h}")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(locale.ui("preview_crop_hint")),
                ),
        );

    let source_pane = v_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .relative()
                .overflow_hidden()
                .p_3()
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .child(checkerboard_layer(is_dark))
                .child(
                    div()
                        .id("crop-source-canvas")
                        .relative()
                        .w(px(src_disp_w))
                        .h(px(src_disp_h))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|ws, event: &MouseDownEvent, _, _| {
                                ws.set_crop_drag_start(Some(event.position));
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |ws, event: &MouseUpEvent, window, cx| {
                                let Some(start) = ws.take_crop_drag_start() else {
                                    return;
                                };
                                let Some(bounds) = bounds_for_up.get() else {
                                    return;
                                };
                                let bw = f32::from(bounds.size.width).max(1.0);
                                let bh = f32::from(bounds.size.height).max(1.0);
                                let sx0 = ((f32::from(start.x) - f32::from(bounds.origin.x)) / bw)
                                    .clamp(0.0, 1.0);
                                let sy0 = ((f32::from(start.y) - f32::from(bounds.origin.y)) / bh)
                                    .clamp(0.0, 1.0);
                                let sx1 = ((f32::from(event.position.x)
                                    - f32::from(bounds.origin.x))
                                    / bw)
                                    .clamp(0.0, 1.0);
                                let sy1 = ((f32::from(event.position.y)
                                    - f32::from(bounds.origin.y))
                                    / bh)
                                    .clamp(0.0, 1.0);

                                let dx = (sx1 - sx0).abs() * bw;
                                let dy = (sy1 - sy0).abs() * bh;
                                if dx < 4.0 || dy < 4.0 {
                                    return;
                                }

                                let x0 = (sx0.min(sx1) * (sw_i as f32)).round() as i64;
                                let y0 = (sy0.min(sy1) * (sh_i as f32)).round() as i64;
                                let x1 = (sx0.max(sx1) * (sw_i as f32)).round() as i64;
                                let y1 = (sy0.max(sy1) * (sh_i as f32)).round() as i64;

                                let rx = x0.clamp(0, sw_i.saturating_sub(1));
                                let ry = y0.clamp(0, sh_i.saturating_sub(1));
                                let rw = (x1 - rx).clamp(1, sw_i - rx);
                                let rh = (y1 - ry).clamp(1, sh_i - ry);
                                ws.apply_interactive_crop_rect(rx, ry, rw, rh, window, cx);
                            }),
                        )
                        .child(bounds_tracker)
                        .child(
                            img(Arc::clone(source))
                                .w(px(src_disp_w))
                                .h(px(src_disp_h))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(sel_left))
                                .top(px(sel_top))
                                .w(px(sel_w))
                                .h(px(sel_h))
                                .border_1()
                                .border_color(theme.primary)
                                .bg(with_alpha(theme.primary, 0.18)),
                        ),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("Source · {source_width} × {source_height}")),
        );

    let output_pane = v_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .relative()
                .overflow_hidden()
                .p_3()
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .child(checkerboard_layer(is_dark))
                .child(
                    img(Arc::clone(output))
                        .relative()
                        .w(px(out_disp_w))
                        .h(px(out_disp_h))
                        .object_fit(ObjectFit::Contain),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "{output_width} × {output_height} · {format_label} · {}",
                    format_bytes(byte_len)
                )),
        );

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(toolbar)
        .child(
            h_flex()
                .id("crop-preview-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .items_start()
                .justify_center()
                .flex_wrap()
                .gap_5()
                .p_4()
                .child(source_pane)
                .child(output_pane),
        )
        .into_any_element()
}

struct WatermarkPreviewProps<'a> {
    output: &'a Arc<RenderImage>,
    width_px: u32,
    height_px: u32,
    format_label: &'static str,
    byte_len: usize,
    position: &'a str,
    opacity: i64,
    margin: i64,
    locale: Locale,
}

fn render_watermark_preview(
    props: &WatermarkPreviewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &WatermarkPreviewProps {
        output,
        width_px,
        height_px,
        format_label,
        byte_len,
        position,
        opacity,
        margin,
        locale,
    } = props;
    let theme = cx.theme().clone();
    let is_dark = theme.background.l < 0.5;
    let (disp_w, disp_h) = compute_display_size(width_px, height_px, 0, 440.0, 320.0);

    // Only emit valid `image-watermark` schema choices: top-left, top-right, center, bottom-left, bottom-right, tile.
    let grid_rows: [[Option<(&'static str, &'static str)>; 3]; 3] = [
        [Some(("top-left", "↖")), None, Some(("top-right", "↗"))],
        [None, Some(("center", "●")), None],
        [
            Some(("bottom-left", "↙")),
            None,
            Some(("bottom-right", "↘")),
        ],
    ];

    let mut anchor_grid = v_flex().gap_1();
    for (r_idx, row) in grid_rows.into_iter().enumerate() {
        let mut row_el = h_flex().gap_1();
        for (c_idx, cell) in row.into_iter().enumerate() {
            if let Some((pos_val, glyph)) = cell {
                let active = position == pos_val;
                let btn = Button::new(("watermark-pos-btn", r_idx * 3 + c_idx))
                    .xsmall()
                    .label(glyph)
                    .on_click(cx.listener(move |ws, _, window, cx| {
                        ws.apply_active_str_option("position", pos_val.to_owned(), window, cx);
                    }));
                let btn = if active { btn.primary() } else { btn.ghost() };
                row_el = row_el.child(btn);
            } else {
                row_el = row_el.child(
                    div()
                        .w(px(24.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(with_alpha(theme.muted_foreground, 0.35))
                        .child("·"),
                );
            }
        }
        anchor_grid = anchor_grid.child(row_el);
    }

    let tile_btn = Button::new("watermark-pos-tile")
        .xsmall()
        .label("Tile")
        .on_click(cx.listener(|ws, _, window, cx| {
            ws.apply_active_str_option("position", "tile".to_owned(), window, cx);
        }));
    let tile_btn = if position == "tile" {
        tile_btn.primary()
    } else {
        tile_btn.ghost()
    };

    let mut opacity_row = h_flex().items_center().gap_1();
    for (idx, val) in [20i64, 50, 80, 100].into_iter().enumerate() {
        let btn = Button::new(("watermark-opacity-btn", idx))
            .xsmall()
            .label(format!("{val}%"))
            .on_click(cx.listener(move |ws, _, window, cx| {
                ws.apply_active_int_option("opacity", val, window, cx);
            }));
        let btn = if opacity == val {
            btn.primary()
        } else {
            btn.ghost()
        };
        opacity_row = opacity_row.child(btn);
    }

    let mut margin_row = h_flex().items_center().gap_1();
    for (idx, val) in [0i64, 8, 24, 48].into_iter().enumerate() {
        let btn = Button::new(("watermark-margin-btn", idx))
            .xsmall()
            .label(format!("{val}px"))
            .on_click(cx.listener(move |ws, _, window, cx| {
                ws.apply_active_int_option("margin", val, window, cx);
            }));
        let btn = if margin == val {
            btn.primary()
        } else {
            btn.ghost()
        };
        margin_row = margin_row.child(btn);
    }

    let controls = h_flex()
        .w_full()
        .items_start()
        .justify_between()
        .flex_wrap()
        .gap_4()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex().items_center().gap_3().child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(locale.ui("watermark_position")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(anchor_grid)
                            .child(tile_btn),
                    ),
            ),
        )
        .child(
            v_flex()
                .gap_1p5()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child(locale.ui("watermark_opacity")),
                        )
                        .child(opacity_row),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child(locale.ui("watermark_margin")),
                        )
                        .child(margin_row),
                ),
        );

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(controls)
        .child(
            v_flex()
                .id("watermark-preview-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .items_center()
                .justify_center()
                .gap_3()
                .p_4()
                .child(
                    div()
                        .relative()
                        .overflow_hidden()
                        .p_3()
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(theme.border)
                        .shadow_sm()
                        .child(checkerboard_layer(is_dark))
                        .child(
                            img(Arc::clone(output))
                                .relative()
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{width_px} × {height_px} · {format_label} · {}",
                            format_bytes(byte_len)
                        )),
                ),
        )
        .into_any_element()
}

struct CssDesignPreviewProps<'a> {
    tool_id: &'static str,
    preview: &'a Arc<RenderImage>,
    width_px: u32,
    height_px: u32,
    css_snippet: &'a str,
    gradient_type: &'a str,
    gradient_angle: i64,
    locale: Locale,
}

fn render_css_design_preview(
    props: &CssDesignPreviewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &CssDesignPreviewProps {
        tool_id,
        preview,
        width_px,
        height_px,
        css_snippet,
        gradient_type,
        gradient_angle,
        locale,
    } = props;
    let theme = cx.theme().clone();
    let is_dark = theme.background.l < 0.5;
    let (disp_w, disp_h) = compute_display_size(width_px, height_px, 0, 440.0, 260.0);

    let mut toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary);

    if tool_id == "gradient-gen" {
        let mut type_bar = h_flex().items_center().gap_1();
        for (idx, kind) in ["linear", "radial", "conic"].into_iter().enumerate() {
            let btn = Button::new(("gradient-type-btn", idx))
                .xsmall()
                .label(kind)
                .on_click(cx.listener(move |ws, _, window, cx| {
                    ws.apply_active_str_option("gradient_type", kind.to_owned(), window, cx);
                }));
            let btn = if gradient_type == kind {
                btn.primary()
            } else {
                btn.ghost()
            };
            type_bar = type_bar.child(btn);
        }

        let mut angle_bar = h_flex().items_center().gap_1();
        for (idx, deg) in [0i64, 45, 90, 135, 180].into_iter().enumerate() {
            let btn = Button::new(("gradient-angle-btn", idx))
                .xsmall()
                .label(format!("{deg}°"))
                .on_click(cx.listener(move |ws, _, window, cx| {
                    ws.apply_active_int_option("angle", deg, window, cx);
                }));
            let btn = if gradient_angle == deg {
                btn.primary()
            } else {
                btn.ghost()
            };
            angle_bar = angle_bar.child(btn);
        }

        let presets: [(&'static str, &'static str); 3] = [
            (
                "Ocean",
                r##"[{"color":"#154b70","position":0},{"color":"#36cab4","position":100}]"##,
            ),
            (
                "Sunset",
                r##"[{"color":"#ff5f6d","position":0},{"color":"#ffc371","position":100}]"##,
            ),
            (
                "Aurora",
                r##"[{"color":"#6366f1","position":0},{"color":"#a855f7","position":50},{"color":"#ec4899","position":100}]"##,
            ),
        ];
        let mut preset_bar = h_flex().items_center().gap_1().child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(locale.ui("css_presets")),
        );
        for (idx, (label, json_val)) in presets.into_iter().enumerate() {
            preset_bar = preset_bar.child(
                Button::new(("gradient-preset-btn", idx))
                    .xsmall()
                    .ghost()
                    .label(label)
                    .on_click(cx.listener(move |ws, _, window, cx| {
                        ws.apply_primary_input_text(json_val.to_owned(), window, cx);
                    })),
            );
        }

        toolbar = toolbar
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(type_bar)
                    .child(angle_bar),
            )
            .child(preset_bar);
    } else {
        let presets: [(&'static str, &'static str); 4] = [
            (
                "Subtle",
                r#"[{"x":0,"y":2,"blur":6,"spread":0,"color":"rgba(15,23,42,0.14)"}]"#,
            ),
            (
                "Card",
                r#"[{"x":0,"y":6,"blur":14,"spread":1,"color":"rgba(32,55,90,0.3)"}]"#,
            ),
            (
                "Floating",
                r#"[{"x":0,"y":16,"blur":32,"spread":-4,"color":"rgba(15,23,42,0.35)"}]"#,
            ),
            (
                "Glow",
                r#"[{"x":0,"y":0,"blur":20,"spread":2,"color":"rgba(56,189,248,0.45)"}]"#,
            ),
        ];
        let mut preset_bar = h_flex().items_center().gap_1().child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(locale.ui("css_presets")),
        );
        for (idx, (label, json_val)) in presets.into_iter().enumerate() {
            preset_bar = preset_bar.child(
                Button::new(("shadow-preset-btn", idx))
                    .xsmall()
                    .ghost()
                    .label(label)
                    .on_click(cx.listener(move |ws, _, window, cx| {
                        ws.apply_primary_input_text(json_val.to_owned(), window, cx);
                    })),
            );
        }
        toolbar = toolbar.child(preset_bar);
    }

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(toolbar)
        .child(
            v_flex()
                .id("css-design-preview-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .items_center()
                .justify_center()
                .gap_4()
                .p_4()
                .child(
                    div()
                        .relative()
                        .overflow_hidden()
                        .p_3()
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(theme.border)
                        .shadow_sm()
                        .child(checkerboard_layer(is_dark))
                        .child(
                            img(Arc::clone(preview))
                                .relative()
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .when(!css_snippet.is_empty(), |el| {
                    el.child(
                        div()
                            .w_full()
                            .max_w(px(520.0))
                            .px_3()
                            .py_2()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary)
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(css_snippet.to_owned()),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

    #[std::prelude::v1::test]
    fn parses_watermark_gradient_and_shadow_previews() {
        let reg = ToolRegistry::with_builtin_tools();
        let renderer = SvgRenderer::new(Arc::new(gpui_kit::assets::Assets));

        let wm_tool = reg.get("image-watermark").unwrap();
        let wm_sample = wm_tool.sample_input().unwrap();
        let wm_out = wm_tool
            .execute(
                &ToolInput::from_pair(wm_sample.left, wm_sample.right),
                &ToolOptions::from_defaults(&wm_tool.options_schema()),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(matches!(
            parse_interactive_image_preview("image-watermark", &wm_out, None, &renderer),
            Some(InteractiveImagePreview::Watermark { .. })
        ));

        let grad_tool = reg.get("gradient-gen").unwrap();
        let grad_sample = grad_tool.sample_input().unwrap();
        let grad_out = grad_tool
            .execute(
                &ToolInput::from_text(grad_sample.left),
                &ToolOptions::from_defaults(&grad_tool.options_schema()),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(matches!(
            parse_interactive_image_preview("gradient-gen", &grad_out, None, &renderer),
            Some(InteractiveImagePreview::CssDesign {
                tool_id: "gradient-gen",
                ..
            })
        ));

        let shadow_tool = reg.get("css-shadow").unwrap();
        let shadow_sample = shadow_tool.sample_input().unwrap();
        let shadow_out = shadow_tool
            .execute(
                &ToolInput::from_text(shadow_sample.left),
                &ToolOptions::from_defaults(&shadow_tool.options_schema()),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(matches!(
            parse_interactive_image_preview("css-shadow", &shadow_out, None, &renderer),
            Some(InteractiveImagePreview::CssDesign {
                tool_id: "css-shadow",
                ..
            })
        ));
    }
}
