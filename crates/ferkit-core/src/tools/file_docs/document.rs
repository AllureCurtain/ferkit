use super::*;
use crate::tools::markdown::{
    collect_headings, parse_mdast, render_markdown_to_html, slugify_anchor,
};

use office_oxide::{
    create::ir_to_docx,
    ir::{Element, Image, ImageFormat, InlineContent},
    ir_render::{ImageEmbed, MarkdownOptions},
    Document, DocumentFormat, DocumentIR,
};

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

fn validate_docx_zip(data: &[u8], c: &CancellationToken) -> ToolResult<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(invalid)?;
    if archive.len() > MAX_ENTRIES {
        return Err(invalid("DOCX archive exceeds 10000 entries"));
    }
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        c.check()?;
        let entry = archive.by_index_raw(i).map_err(invalid)?;
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| invalid("DOCX uncompressed size overflow"))?;
        if total > LIMIT as u64 {
            return Err(invalid("DOCX uncompressed content exceeds 128 MiB"));
        }
    }
    Ok(())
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
