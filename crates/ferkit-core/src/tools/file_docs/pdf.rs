use super::files::{inline, invalid, report, Bundle, LIMIT, MAX_ENTRIES};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
#[cfg(feature = "pdf-render")]
use hayro::hayro_syntax::Pdf;
#[cfg(feature = "pdf-render")]
use hayro::vello_cpu::color::palette::css::WHITE;
#[cfg(feature = "pdf-render")]
use hayro::RenderSettings;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::Deserialize;
use serde_json::json;
use std::io::Read;
#[cfg(feature = "pdf-render")]
use std::sync::Arc;

fn pages(expr: &str, count: usize) -> ToolResult<Vec<usize>> {
    if count == 0 || count > MAX_ENTRIES {
        return Err(invalid("Expected 1–10000 PDF pages"));
    }
    if expr.trim() == "all" {
        return Ok((1..=count).collect());
    }
    let parse = |s: &str| {
        s.trim()
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0 && n <= count)
            .ok_or_else(|| invalid(format!("Invalid page {s}, expected 1–{count}")))
    };
    let mut result = Vec::new();
    for group in expr.split(',') {
        let (a, b) = group.split_once('-').unwrap_or((group, group));
        let (a, b) = (parse(a)?, parse(b)?);
        if a > b || result.len() + b - a + 1 > MAX_ENTRIES {
            return Err(invalid("Invalid or excessive page range"));
        }
        result.extend(a..=b);
    }
    Ok(result)
}

// Inheritable entries must move with the leaf when its parent tree is replaced.
fn flattened(doc: &Document, id: ObjectId) -> ToolResult<Dictionary> {
    let mut leaf = doc.get_dictionary(id).map_err(invalid)?.clone();
    let mut node = doc.get_dictionary(id).map_err(invalid)?;
    for _ in 0..128 {
        let Ok(parent) = node.get(b"Parent") else {
            return Ok(leaf);
        };
        node = doc
            .get_dictionary(parent.as_reference().map_err(invalid)?)
            .map_err(invalid)?;
        for key in ["MediaBox", "CropBox", "Rotate", "Resources"] {
            if !leaf.has(key.as_bytes()) {
                if let Ok(value) = node.get(key.as_bytes()) {
                    leaf.set(key, value.clone());
                }
            }
        }
    }
    Err(invalid("Invalid PDF parent tree"))
}
fn write(mut doc: Document, root: ObjectId, kids: Vec<Object>) -> ToolResult<Vec<u8>> {
    doc.objects.insert(
        root,
        dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>root});
    doc.trailer.set("Root", catalog);
    doc.prune_objects();
    let mut data = Vec::new();
    doc.save_to(&mut data).map_err(invalid)?;
    Ok(data)
}
pub(super) fn sample() -> ToolResult<Vec<u8>> {
    let mut doc = Document::with_version("1.7");
    let root = doc.new_object_id();
    let contents = doc.add_object(Stream::new(
        dictionary! {},
        b"0 0.5 0.7 rg 12 12 48 120 re f".to_vec(),
    ));
    let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>root,"MediaBox"=>vec![0.into(),0.into(),72.into(),144.into()],"Resources"=>dictionary!{},"Contents"=>contents});
    write(doc, root, vec![page.into()])
}

#[derive(Deserialize)]
struct Selection {
    file: usize,
    pages: String,
}
#[derive(Deserialize)]
struct Source {
    data: String,
}
#[derive(Deserialize)]
struct Manifest {
    files: Vec<Source>,
}

fn assemble(
    mut docs: Vec<Document>,
    order: &[Selection],
    c: &CancellationToken,
) -> ToolResult<Vec<u8>> {
    let mut output = Document::with_version("1.7");
    let root = output.new_object_id();
    let mut sources = Vec::new();
    for doc in &mut docs {
        c.check()?;
        if doc.is_encrypted() {
            return Err(invalid("An unencrypted PDF is required"));
        }
        doc.renumber_objects_with(output.max_id + 1);
        output.max_id = doc.max_id;
        let mut leaves = Vec::new();
        for id in doc.get_pages().into_values() {
            c.check()?;
            let mut page = flattened(doc, id)?;
            page.set("Parent", root);
            leaves.push((id, page));
        }
        output.objects.append(&mut doc.objects);
        for (id, _) in &leaves {
            output.objects.remove(id);
        }
        sources.push(leaves);
    }
    let mut kids = Vec::new();
    for item in order {
        c.check()?;
        let src = sources
            .get(item.file.wrapping_sub(1))
            .ok_or_else(|| invalid("Invalid one-based file number"))?;
        for n in pages(&item.pages, src.len())? {
            if kids.len() >= MAX_ENTRIES {
                return Err(invalid("Too many output pages"));
            }
            let (id, page) = &src[n - 1];
            // Reuse original object IDs for annotation and internal destination references.
            let id = if output.objects.contains_key(id) {
                output.new_object_id()
            } else {
                *id
            };
            output.objects.insert(id, page.clone().into());
            kids.push(id.into());
        }
    }
    if kids.is_empty() {
        return Err(invalid("Select at least one PDF page"));
    }
    write(output, root, kids)
}
fn merge_docs(
    docs: Vec<Document>,
    o: &ToolOptions,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let order: Vec<Selection> = match o.get_str("order", "").trim() {
        "" => (1..=docs.len())
            .map(|file| Selection {
                file,
                pages: "all".into(),
            })
            .collect(),
        raw => serde_json::from_str(raw).map_err(invalid)?,
    };
    let count = docs.len();
    let data = assemble(docs, &order, c)?;
    Ok(
        report(json!({"source_count":count,"byte_length":data.len()}))?
            .with_binary(data, "application/pdf"),
    )
}
pub(super) fn merge(raw: &str, o: &ToolOptions, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let manifest: Manifest = serde_json::from_str(raw).map_err(invalid)?;
    let mut total = 0;
    let mut docs = Vec::new();
    for file in manifest.files {
        c.check()?;
        let data = inline(&file.data)?;
        total += data.len();
        if total > LIMIT || docs.len() >= 256 {
            return Err(invalid("Too many PDF inputs"));
        }
        docs.push(Document::load_mem(&data).map_err(invalid)?);
    }
    merge_docs(docs, o, c)
}
pub(super) fn merge_files(
    paths: &[std::path::PathBuf],
    o: &ToolOptions,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    if paths.is_empty() {
        return Err(invalid("Select at least one PDF file"));
    }
    if paths.len() > 256 {
        return Err(invalid("Too many PDF inputs"));
    }
    let mut total = 0usize;
    let mut docs = Vec::with_capacity(paths.len());
    for path in paths {
        c.check()?;
        let mut file = std::fs::File::open(path)
            .map_err(|e| invalid(format!("failed to open `{}`: {e}", path.display())))?;
        let mut data = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            c.check()?;
            let n = file
                .read(&mut buf)
                .map_err(|e| invalid(format!("failed to read `{}`: {e}", path.display())))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n);
            if total > LIMIT {
                return Err(invalid("PDF inputs exceed 128 MiB limit"));
            }
            data.extend_from_slice(&buf[..n]);
        }
        docs.push(Document::load_mem(&data).map_err(invalid)?);
    }
    merge_docs(docs, o, c)
}
fn collect_object_refs(root: &Object, queue: &mut Vec<ObjectId>) {
    let mut stack = vec![root];
    while let Some(obj) = stack.pop() {
        match obj {
            Object::Reference(id) => queue.push(*id),
            Object::Array(items) => stack.extend(items.iter()),
            Object::Dictionary(dict) => {
                for (key, val) in dict.iter() {
                    if key.as_slice() != b"Parent" {
                        stack.push(val);
                    }
                }
            }
            Object::Stream(stream) => {
                for (key, val) in stream.dict.iter() {
                    if key.as_slice() != b"Parent" {
                        stack.push(val);
                    }
                }
            }
            _ => {}
        }
    }
}

fn extract_subset(
    doc: &Document,
    page_ids: &[ObjectId],
    selected: &[usize],
    c: &CancellationToken,
) -> ToolResult<Vec<u8>> {
    if selected.is_empty() {
        return Err(invalid("Select at least one PDF page"));
    }
    if selected.len() > MAX_ENTRIES {
        return Err(invalid("Too many output pages"));
    }
    let mut output = Document::with_version("1.7");
    output.max_id = doc.max_id;
    let root = output.new_object_id();
    let mut kids = Vec::with_capacity(selected.len());
    let mut visited = std::collections::HashSet::new();
    let mut queue = Vec::new();

    for &n in selected {
        c.check()?;
        let orig_id = page_ids[n - 1];
        let mut page = flattened(doc, orig_id)?;
        page.set("Parent", root);
        let page_obj: Object = page.into();
        collect_object_refs(&page_obj, &mut queue);
        let id = if output.objects.contains_key(&orig_id) {
            output.new_object_id()
        } else {
            orig_id
        };
        visited.insert(orig_id);
        output.objects.insert(id, page_obj);
        kids.push(id.into());
    }

    while let Some(id) = queue.pop() {
        c.check()?;
        if !visited.insert(id) {
            continue;
        }
        let Ok(obj) = doc.get_object(id) else {
            continue;
        };
        if let Object::Dictionary(dict) = obj {
            if matches!(
                dict.get(b"Type").and_then(Object::as_name).ok(),
                Some(t) if t == b"Pages" || t == b"Page"
            ) {
                continue;
            }
        }
        collect_object_refs(obj, &mut queue);
        output.objects.insert(id, obj.clone());
    }

    write(output, root, kids)
}

pub(super) fn split(data: &[u8], o: &ToolOptions, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let doc = Document::load_mem(data).map_err(invalid)?;
    if doc.is_encrypted() {
        return Err(invalid("An unencrypted PDF is required"));
    }
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let spec = o.get_str("pages", "all");
    let groups: Vec<String> = if spec == "all" {
        pages(spec, page_ids.len())?
            .into_iter()
            .map(|n| n.to_string())
            .collect()
    } else {
        spec.split(';').map(str::to_owned).collect()
    };
    let mut zip = Bundle::new();
    for (i, expr) in groups.iter().enumerate() {
        c.check()?;
        let selected = pages(expr, page_ids.len())?;
        let part = extract_subset(&doc, &page_ids, &selected, c)?;
        if groups.len() == 1 && spec != "all" {
            return Ok(report(json!({"pages":expr}))?.with_binary(part, "application/pdf"));
        }
        zip.add(&format!("part-{:03}.pdf", i + 1), "application/pdf", &part)?;
    }
    zip.finish(json!({"groups":groups}))
}

pub(super) fn inspect(data: &[u8], c: &CancellationToken) -> ToolResult<ToolOutput> {
    let doc = Document::load_mem(data).map_err(invalid)?;
    let mut metadata = json!({});
    if let Ok(info) = doc
        .trailer
        .get_deref(b"Info", &doc)
        .and_then(Object::as_dict)
    {
        for (key, val) in info.iter() {
            if let Ok(s) = lopdf::decode_text_string(val) {
                metadata[String::from_utf8_lossy(key).as_ref()] = json!(s);
            }
        }
    }
    let mut details = Vec::new();
    for (number, id) in doc.get_pages() {
        c.check()?;
        let page = flattened(&doc, id)?;
        let bbox = page
            .get_deref(b"MediaBox", &doc)
            .and_then(Object::as_array)
            .map_err(invalid)?;
        let [x, y, right, top] = bbox.as_slice() else {
            return Err(invalid("Invalid MediaBox"));
        };
        let number_value = |v: &Object| {
            doc.dereference(v)
                .and_then(|(_, v)| v.as_float())
                .map_err(invalid)
        };
        let width = (number_value(right)? - number_value(x)?).abs();
        let height = (number_value(top)? - number_value(y)?).abs();
        let rotation = page
            .get_deref(b"Rotate", &doc)
            .and_then(Object::as_i64)
            .unwrap_or_default()
            .rem_euclid(360);
        let mut fonts = Vec::new();
        if let Ok(dict) = page
            .get_deref(b"Resources", &doc)
            .and_then(Object::as_dict)
            .and_then(|r| r.get_deref(b"Font", &doc))
            .and_then(Object::as_dict)
        {
            for (key, font) in dict.iter() {
                let name = doc
                    .dereference(font)
                    .and_then(|(_, f)| f.as_dict())
                    .and_then(|f| f.get(b"BaseFont"))
                    .and_then(Object::as_name)
                    .unwrap_or(key);
                fonts.push(String::from_utf8_lossy(name).into_owned());
            }
        }
        details.push(
            json!({"page":number,"width":width,"height":height,"rotation":rotation,"fonts":fonts}),
        );
    }
    report(
        json!({"page_count":details.len(),"pages":details,"metadata":metadata,"encrypted":doc.is_encrypted(),"version":doc.version}),
    )
}
#[cfg(feature = "pdf-render")]
pub(super) fn render(
    data: Vec<u8>,
    o: &ToolOptions,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let pdf = Pdf::new(Arc::new(data)).map_err(|e| invalid(format!("PDF: {e:?}")))?;
    let expr = o.get_str("pages", "1");
    let selected = pages(expr, pdf.pages().len())?;
    let dpi = o.get_i64("dpi", 144);
    let scale = dpi as f32 / 72.;
    let jpeg = o.get_str("format", "png") == "jpeg";
    let (mime, ext) = if jpeg {
        ("image/jpeg", "jpg")
    } else {
        ("image/png", "png")
    };
    let mut zip = Bundle::new();
    let mut preview = None;
    for (i, n) in selected.iter().enumerate() {
        c.check()?;
        let page = &pdf.pages()[n - 1];
        let (w, h) = page.render_dimensions();
        let (width, height) = ((w * scale).round() as u32, (h * scale).round() as u32);
        if !(1..=16384).contains(&width)
            || !(1..=16384).contains(&height)
            || width * height > 24_000_000
        {
            return Err(invalid("PDF render exceeds pixel budget, reduce DPI"));
        }
        let pix = hayro::render(
            page,
            &Default::default(),
            &RenderSettings {
                x_scale: scale,
                y_scale: scale,
                width: Some(width as u16),
                height: Some(height as u16),
                bg_color: WHITE,
            },
        );
        c.check()?;
        let single_page = expr.trim().parse::<usize>().is_ok();
        let (bytes, page_preview) = if jpeg {
            let rgb: Vec<_> = pix
                .data_as_u8_slice()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| p[..3].iter().copied())
                .collect();
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
                .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
                .map_err(invalid)?;
            let page_preview = if !single_page && i == 0 {
                Some(pix.into_png().map_err(invalid)?)
            } else {
                None
            };
            (bytes, page_preview)
        } else {
            let bytes = pix.into_png().map_err(invalid)?;
            (bytes, None)
        };
        if single_page {
            return Ok(
                report(json!({"page":n,"width":width,"height":height,"dpi":dpi}))?
                    .with_binary(bytes, mime),
            );
        }
        let name = if selected[..i].contains(n) {
            format!("page-{n:03}-{}.{}", i + 1, ext)
        } else {
            format!("page-{n:03}.{ext}")
        };
        zip.add(&name, mime, &bytes)?;
        if i == 0 {
            preview = Some(page_preview.unwrap_or(bytes));
        }
    }
    let mut out = zip.finish(json!({"pages":selected,"dpi":dpi}))?;
    out.preview_png = preview;
    Ok(out)
}
