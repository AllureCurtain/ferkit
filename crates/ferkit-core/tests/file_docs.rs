use base64::{engine::general_purpose::STANDARD, Engine};
use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use lopdf::{dictionary, Document, Object, Stream};
use serde_json::json;
use std::io::{Cursor, Read, Write};

fn run(id: &str, input: ToolInput, options: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = ToolRegistry::with_builtin_tools().get(id).unwrap();
    let opts = ToolOptions::from_pairs(&tool.options_schema(), options.iter().copied())?;
    tool.execute(&input, &opts, &CancellationToken::new())
}
fn pdf(labels: &str) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let mut kids = Vec::<Object>::new();
    for label in labels.chars() {
        let contents = doc.add_object(Stream::new(
            dictionary! {},
            format!("0 0 1 rg 0 0 72 144 re f BT /F1 12 Tf 10 50 Td ({label}) Tj ET").into_bytes(),
        ));
        kids.push(
            doc.add_object(dictionary! {"Type"=>"Page","Parent"=>tree,"Contents"=>contents})
                .into(),
        );
    }
    doc.objects.insert(tree,dictionary!{"Type"=>"Pages","Kids"=>kids,"Count"=>labels.len() as i64,"MediaBox"=>vec![0.into(),0.into(),72.into(),144.into()],"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}}}.into());
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>tree});
    doc.trailer.set("Root", root);
    let mut data = Vec::new();
    doc.save_to(&mut data).unwrap();
    data
}
fn contents(data: &[u8]) -> String {
    let doc = Document::load_mem(data).unwrap();
    doc.get_pages()
        .into_values()
        .map(|id| {
            assert!(doc
                .get_page_fonts(id)
                .unwrap()
                .contains_key(b"F1".as_slice()));
            let stream = doc.get_page_content(id);
            stream[stream.iter().position(|&b| b == b'(').unwrap() + 1] as char
        })
        .collect()
}
fn extract(data: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}
#[test]
fn pdf_page_order_inheritance_ranges_and_real_pixels() {
    let source =
        |s| json!({"data":format!("data:application/pdf;base64,{}",STANDARD.encode(pdf(s)))});
    let input = json!({"files":[source("AB"),source("C")]}).to_string();
    let merged = run(
        "pdf-merge",
        ToolInput::from_text(input),
        &[(
            "order",
            r#"[{"file":1,"pages":"2,1"},{"file":2,"pages":"1"}]"#,
        )],
    )
    .unwrap()
    .binary
    .unwrap()
    .bytes;
    assert_eq!(contents(&merged), "BAC");
    let info = run("pdf-inspect", ToolInput::Bytes(merged.clone()), &[])
        .unwrap()
        .structured
        .unwrap();
    assert_eq!(info["pages"][2]["fonts"], json!(["Helvetica"]));
    assert_eq!(info["pages"][1]["width"], 72.0);
    let png = run("pdf-to-image", ToolInput::Bytes(merged), &[])
        .unwrap()
        .binary
        .unwrap()
        .bytes;
    let img = image::load_from_memory(&png).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (144, 288));
    assert_eq!(img.get_pixel(20, 20).0, [0, 0, 255]);
    let parts = run(
        "pdf-split",
        ToolInput::Bytes(pdf("ABCDE")),
        &[("pages", "1-2;5,3")],
    )
    .unwrap()
    .binary
    .unwrap()
    .bytes;
    assert_eq!(contents(&extract(&parts, "part-001.pdf")), "AB");
    assert_eq!(contents(&extract(&parts, "part-002.pdf")), "EC");
    assert!(run("pdf-split", ToolInput::Bytes(pdf("AB")), &[("pages", "0")]).is_err());
}
#[test]
fn docx_markdown_round_trip_and_sanitized_preview() {
    let image = ToolRegistry::with_builtin_tools()
        .get("file-type")
        .unwrap()
        .sample_input()
        .unwrap()
        .left;
    let md=format!("# Heading\n\n[Example](https://example.org)\n\n- apple\n- pear\n\n| item | count |\n|---|---|\n| test | 2 |\n\n![logo]({image})");
    let doc = run("docx-markdown", ToolInput::from_text(md), &[])
        .unwrap()
        .binary
        .unwrap()
        .bytes;
    let xml = String::from_utf8(extract(&doc, "word/document.xml")).unwrap();
    assert!(xml.contains("w:tbl") && xml.contains("w:hyperlink") && xml.contains("w:drawing"));
    let back = run(
        "docx-markdown",
        ToolInput::Bytes(doc),
        &[("direction", "docx-to-markdown")],
    )
    .unwrap()
    .text;
    for part in [
        "Heading",
        "apple",
        "pear",
        "test",
        "https://example.org",
        "data:image/png;base64,",
    ] {
        assert!(back.contains(part), "missing {part}: {back}");
    }
    let html = run(
        "markdown-preview",
        ToolInput::from_text("# Intro\n\n<script>alert(1)</script>"),
        &[],
    )
    .unwrap()
    .text;
    assert!(html.contains("#intro") && !html.contains("<script>"));
    let info = run(
        "file-type",
        ToolInput::from_text(image),
        &[("filename", "wrong.jpg")],
    )
    .unwrap()
    .structured
    .unwrap();
    assert_eq!(info["extension_matches"], false);
}
#[test]
fn files_archives_and_manifest_comparison() {
    let mut tar = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_gnu();
    h.set_size(5);
    h.set_cksum();
    tar.append_data(&mut h, "a/b.txt", &b"hello"[..]).unwrap();
    let tar = tar.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&tar).unwrap();
    for data in [tar, gz.finish().unwrap()] {
        let archive = run(
            "archive-inspect",
            ToolInput::Bytes(data),
            &[("extract", r#"["a/b.txt"]"#)],
        )
        .unwrap()
        .binary
        .unwrap()
        .bytes;
        assert_eq!(extract(&archive, "a/b.txt"), b"hello");
        assert_eq!(
            run("archive-inspect", ToolInput::Bytes(archive), &[])
                .unwrap()
                .structured
                .unwrap()["entry_count"],
            1
        );
    }
    let manifest = |s: &str| {
        json!({"entries":(["a","b","c"].map(|path|json!({"path":path,"size":5,"data":format!("data:;base64,{}",STANDARD.encode(s))})))}).to_string()
    };
    let diff = run(
        "directory-diff",
        ToolInput::from_pair(manifest("hello"), manifest("world")),
        &[],
    )
    .unwrap();
    assert_eq!(diff.structured.unwrap()["change_count"], 3);
    let dups = run(
        "duplicate-files",
        ToolInput::from_text(manifest("hello")),
        &[],
    )
    .unwrap();
    assert_eq!(dups.structured.unwrap()["reclaimable_bytes"], 10);
}
