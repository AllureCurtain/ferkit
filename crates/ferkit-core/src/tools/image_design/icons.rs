use super::design::{invalid, png, report};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use image::{imageops, DynamicImage, RgbaImage};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub(super) fn generate(
    img: RgbaImage,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let sizes = o
        .get_str("sizes", "16,32,48,180,192,512")
        .split(',')
        .map(|s| s.trim().parse::<u32>().map_err(invalid))
        .collect::<ToolResult<BTreeSet<_>>>()?;
    if sizes.len() > 24
        || sizes.iter().any(|&s| !(1..=1024).contains(&s))
        || !sizes.iter().any(|&s| s <= 256)
    {
        return Err(invalid(
            "Choose up to 24 sizes between 1 and 1024, including one size up to 256 for ICO",
        ));
    }
    let img = DynamicImage::ImageRgba8(img);
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut files = Vec::new();
    let mut add = |name: &str, mime: &str, data: &[u8]| -> ToolResult<()> {
        let options = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
        zip.start_file(name, options).map_err(invalid)?;
        zip.write_all(data).map_err(invalid)?;
        files.push(json!({"name":name,"mime":mime,"byte_length":data.len()}));
        Ok(())
    };
    let mut icons = Vec::new();
    let mut html=String::from("<link rel=\"icon\" href=\"favicon.ico\">\n<link rel=\"manifest\" href=\"site.webmanifest\">\n");
    for size in sizes {
        cancel.check()?;
        let resized = img
            .resize(size, size, imageops::FilterType::Lanczos3)
            .into_rgba8();
        let mut icon = RgbaImage::new(size, size);
        imageops::replace(
            &mut icon,
            &resized,
            ((size - resized.width()) / 2).into(),
            ((size - resized.height()) / 2).into(),
        );
        let name = format!("icon-{size}.png");
        add(&name, "image/png", &png(&icon)?)?;
        if size <= 256 {
            let frame = ico::IconImage::from_rgba_data(size, size, icon.into_raw());
            dir.add_entry(ico::IconDirEntry::encode(&frame).map_err(invalid)?);
        }
        html.push_str(&format!(
            "<link rel=\"icon\" sizes=\"{size}x{size}\" type=\"image/png\" href=\"{name}\">\n"
        ));
        icons.push(json!({"src":name,"sizes":format!("{size}x{size}"),"type":"image/png"}));
    }
    let mut ico = Vec::new();
    dir.write(&mut ico).map_err(invalid)?;
    add("favicon.ico", "image/x-icon", &ico)?;
    add(
        "site.webmanifest",
        "application/manifest+json",
        &serde_json::to_vec_pretty(&json!({"icons":icons})).map_err(invalid)?,
    )?;
    add("index.html", "text/html", html.as_bytes())?;
    let bytes = zip.finish().map_err(invalid)?.into_inner();
    Ok(
        report(json!({"file_count":files.len(),"files":files,"html":html}))?
            .with_binary(bytes, "application/zip"),
    )
}
