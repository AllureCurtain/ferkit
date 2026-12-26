use super::files::{inline, invalid, report, LIMIT, MAX_ENTRIES};
use crate::tools::markdown_shared::{
    collect_headings, parse_mdast, render_markdown_to_html, slugify_anchor,
};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use office_oxide::create::ir_to_docx;
use office_oxide::ir::{Element, Image, ImageFormat, InlineContent};
use office_oxide::ir_render::{ImageEmbed, MarkdownOptions};
use office_oxide::{Document, DocumentFormat, DocumentIR};
use serde_json::json;
use std::io::{Cursor, Read};

pub(super) fn preview(raw: &str, o: &ToolOptions, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let mut headings = Vec::new();
    collect_headings(&parse_mdast(raw)?, &mut headings, c)?;
    let mut html = String::new();
    if o.get_bool("toc", true) && !headings.is_empty() {
        html.push_str("<nav><ul>\n");
        for (depth, title) in &headings {
            let text = title
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            html.push_str(&format!(
                r##"<li data-depth="{depth}"><a href="#{}">{text}</a></li>"##,
                slugify_anchor(title)
            ));
        }
        html.push_str("</ul></nav>\n");
    }
    html.push_str(&render_markdown_to_html(raw)?);
    Ok(ToolOutput::with_structured(
        html,
        json!({"headings":headings}),
    ))
}

fn embedded_image(url: &str, alt: &str) -> ToolResult<Element> {
    let data = inline(url)?;
    let format = match image::guess_format(&data).map_err(invalid)? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::Gif => ImageFormat::Gif,
        _ => return Err(invalid("Use PNG, JPEG or GIF images")),
    };
    let (w, h) = image::ImageReader::new(Cursor::new(&data))
        .with_guessed_format()
        .map_err(invalid)?
        .into_dimensions()
        .map_err(invalid)?;
    Ok(Element::Image(Image {
        alt_text: Some(alt.into()),
        data: Some(data),
        format: Some(format),
        pixel_width: Some(w),
        pixel_height: Some(h),
        ..Default::default()
    }))
}

// Office parses inline images as an exclamation mark followed by a hyperlink.
// Upgrade embedded data to a Word drawing without resolving local or remote URLs.
fn enrich(mut element: Element, out: &mut Vec<Element>) -> ToolResult<()> {
    let Element::Paragraph(para) = &mut element else {
        out.push(element);
        return Ok(());
    };
    for span in std::mem::take(&mut para.content) {
        if let (InlineContent::Text(text), Some(InlineContent::Text(previous))) =
            (&span, para.content.last_mut())
        {
            if let Some(url) = text
                .hyperlink
                .as_deref()
                .filter(|u| u.starts_with("data:image/") && previous.text.ends_with('!'))
            {
                previous.text.pop();
                if previous.text.is_empty() {
                    para.content.pop();
                }
                if !para.content.is_empty() {
                    out.push(Element::Paragraph(para.clone()));
                    para.content.clear();
                }
                out.push(embedded_image(url, &text.text)?);
                continue;
            }
        }
        para.content.push(span);
    }
    if !para.content.is_empty() {
        out.push(element);
    }
    Ok(())
}
pub(super) fn to_docx(raw: &str, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let mut ir = DocumentIR::from_markdown(raw, DocumentFormat::Docx);
    for section in &mut ir.sections {
        for elem in std::mem::take(&mut section.elements) {
            c.check()?;
            enrich(elem, &mut section.elements)?;
        }
    }
    let mut buf = Cursor::new(Vec::new());
    ir_to_docx(&ir).write_to(&mut buf).map_err(invalid)?;
    Ok(
        report(json!({"sections":ir.sections.len(),"byte_length":buf.get_ref().len()}))?
            .with_binary(
                buf.into_inner(),
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ),
    )
}

fn validate_zip_bounds(
    data: &[u8],
    max_entries: usize,
    max_bytes: u64,
    c: &CancellationToken,
) -> ToolResult<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(invalid)?;
    if archive.len() > max_entries {
        return Err(invalid(format!(
            "DOCX archive exceeds {max_entries} entries"
        )));
    }
    let mut declared_total: u64 = 0;
    for i in 0..archive.len() {
        c.check()?;
        let entry = archive.by_index_raw(i).map_err(invalid)?;
        declared_total = declared_total
            .checked_add(entry.size())
            .ok_or_else(|| invalid("DOCX uncompressed size overflow"))?;
        if declared_total > max_bytes {
            return Err(invalid("DOCX uncompressed content exceeds limit"));
        }
    }
    let mut actual_total: u64 = 0;
    let mut buf = [0u8; 32 * 1024];
    for i in 0..archive.len() {
        c.check()?;
        let mut entry = archive.by_index(i).map_err(invalid)?;
        loop {
            c.check()?;
            let n = entry.read(&mut buf).map_err(invalid)?;
            if n == 0 {
                break;
            }
            actual_total = actual_total
                .checked_add(n as u64)
                .ok_or_else(|| invalid("DOCX uncompressed size overflow"))?;
            if actual_total > max_bytes {
                return Err(invalid("DOCX uncompressed content exceeds limit"));
            }
        }
    }
    Ok(())
}

fn validate_docx_zip(data: &[u8], c: &CancellationToken) -> ToolResult<()> {
    validate_zip_bounds(data, MAX_ENTRIES, LIMIT as u64, c)
}

pub(super) fn from_docx(data: Vec<u8>, c: &CancellationToken) -> ToolResult<ToolOutput> {
    c.check()?;
    validate_docx_zip(&data, c)?;
    c.check()?;
    let doc = Document::from_reader(Cursor::new(data), DocumentFormat::Docx).map_err(invalid)?;
    c.check()?;
    let text = doc.to_markdown_with(MarkdownOptions {
        image_embed: ImageEmbed::Base64,
    });
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some((before, after)) = rest.split_once("[image-base64:") {
        c.check()?;
        out.push_str(before);
        let Some((encoded, tail)) = after.split_once(']') else {
            out.push_str("[image-base64:");
            rest = after;
            break;
        };
        let mime = STANDARD
            .decode(encoded)
            .ok()
            .map(file_format::FileFormat::from_bytes);
        if let Some(f) = mime.filter(|f| f.media_type().starts_with("image/")) {
            out.push_str(&format!("![](data:{};base64,{encoded})", f.media_type()));
        } else {
            out.push_str(&format!("[image-base64:{encoded}]"));
        }
        rest = tail;
    }
    out.push_str(rest);
    Ok(ToolOutput::text(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_deflated_zip(payload: &[u8]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file("word/document.xml", opts).unwrap();
        writer.write_all(payload).unwrap();
        writer.finish().unwrap().into_inner()
    }

    fn spoof_declared_uncompressed_size(zip_bytes: &mut [u8], fake_size: u32) {
        let le = fake_size.to_le_bytes();
        if let Some(pos) = zip_bytes.windows(4).position(|w| w == b"PK\x03\x04") {
            if pos + 26 <= zip_bytes.len() {
                zip_bytes[pos + 22..pos + 26].copy_from_slice(&le);
            }
        }
        if let Some(pos) = zip_bytes.windows(4).position(|w| w == b"PK\x01\x02") {
            if pos + 28 <= zip_bytes.len() {
                zip_bytes[pos + 24..pos + 28].copy_from_slice(&le);
            }
        }
    }

    #[test]
    fn validate_zip_bounds_rejects_streaming_decompression_and_spoofed_headers() {
        let ok_zip = make_deflated_zip(&vec![0u8; 2048]);
        assert!(validate_zip_bounds(&ok_zip, 10, 4096, &CancellationToken::new()).is_ok());

        let bomb_zip = make_deflated_zip(&vec![0u8; 64 * 1024]);
        assert!(validate_zip_bounds(&bomb_zip, 10, 4096, &CancellationToken::new()).is_err());

        let mut spoofed_zip = make_deflated_zip(&vec![0u8; 64 * 1024]);
        spoof_declared_uncompressed_size(&mut spoofed_zip, 16);
        assert!(validate_zip_bounds(&spoofed_zip, 10, 4096, &CancellationToken::new()).is_err());
    }
}
