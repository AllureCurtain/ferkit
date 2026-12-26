use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ferkit_core::{
    CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult,
};
use lopdf::{dictionary, Document, Object, Stream};
use serde_json::json;
use std::io::{Cursor, Read, Write};

fn run(id: &str, input: &ToolInput, options: &[(&str, &str)]) -> ToolResult<ToolOutput> {
    let tool = ToolRegistry::with_builtin_tools().get(id).unwrap();
    let opts = ToolOptions::from_pairs(&tool.options_schema(), options.iter().copied())?;
    tool.execute(input, &opts, &CancellationToken::new())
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
        &ToolInput::from_text(input),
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
    let info = run("pdf-inspect", &ToolInput::Bytes(merged.clone()), &[])
        .unwrap()
        .structured
        .unwrap();
    assert_eq!(info["pages"][2]["fonts"], json!(["Helvetica"]));
    assert_eq!(info["pages"][1]["width"], 72.0);
    let png = run("pdf-to-image", &ToolInput::Bytes(merged), &[])
        .unwrap()
        .binary
        .unwrap()
        .bytes;
    let img = image::load_from_memory(&png).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (144, 288));
    assert_eq!(img.get_pixel(20, 20).0, [0, 0, 255]);
    let parts = run(
        "pdf-split",
        &ToolInput::Bytes(pdf("ABCDE")),
        &[("pages", "1-2;5,3")],
    )
    .unwrap()
    .binary
    .unwrap()
    .bytes;
    assert_eq!(contents(&extract(&parts, "part-001.pdf")), "AB");
    assert_eq!(contents(&extract(&parts, "part-002.pdf")), "EC");
    assert!(run("pdf-split", &ToolInput::Bytes(pdf("AB")), &[("pages", "0")]).is_err());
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
    let doc = run("docx-markdown", &ToolInput::from_text(md), &[])
        .unwrap()
        .binary
        .unwrap()
        .bytes;
    let xml = String::from_utf8(extract(&doc, "word/document.xml")).unwrap();
    assert!(xml.contains("w:tbl") && xml.contains("w:hyperlink") && xml.contains("w:drawing"));
    let back = run(
        "docx-markdown",
        &ToolInput::Bytes(doc),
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
        &ToolInput::from_text("# Intro\n\n<script>alert(1)</script>"),
        &[],
    )
    .unwrap()
    .text;
    assert!(html.contains("#intro") && !html.contains("<script>"));
    let info = run(
        "file-type",
        &ToolInput::from_text(image),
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
            &ToolInput::Bytes(data),
            &[("extract", r#"["a/b.txt"]"#)],
        )
        .unwrap()
        .binary
        .unwrap()
        .bytes;
        assert_eq!(extract(&archive, "a/b.txt"), b"hello");
        assert_eq!(
            run("archive-inspect", &ToolInput::Bytes(archive), &[])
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
        &ToolInput::from_pair(manifest("hello"), manifest("world")),
        &[],
    )
    .unwrap();
    assert_eq!(diff.structured.unwrap()["change_count"], 3);
    let dups = run(
        "duplicate-files",
        &ToolInput::from_text(manifest("hello")),
        &[],
    )
    .unwrap();
    assert_eq!(dups.structured.unwrap()["reclaimable_bytes"], 10);
}

struct TempDirGuard(std::path::PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(tag: &str) -> TempDirGuard {
    let unique = format!(
        "ferkit-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let path = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&path).unwrap();
    TempDirGuard(path)
}

#[test]
fn real_disk_directory_diff_and_duplicate_files_with_symlinks_and_prefix_prefilter() {
    let dir_a = make_temp_dir("dir-a");
    let dir_b = make_temp_dir("dir-b");

    let chunk_a = vec![0xaau8; 20 * 1024];
    let chunk_b = vec![0xbbu8; 20 * 1024];
    let mut same_prefix_diff_tail = vec![0xaau8; 16 * 1024];
    same_prefix_diff_tail.extend_from_slice(&vec![0xccu8; 4 * 1024]);

    std::fs::write(dir_a.0.join("same.bin"), &chunk_a).unwrap();
    std::fs::write(dir_a.0.join("dup_copy.bin"), &chunk_a).unwrap();
    std::fs::write(dir_a.0.join("same_size_diff_prefix.bin"), &chunk_b).unwrap();
    std::fs::write(
        dir_a.0.join("same_prefix_diff_tail.bin"),
        &same_prefix_diff_tail,
    )
    .unwrap();
    std::fs::write(dir_a.0.join("only_a.txt"), b"only-a").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(dir_a.0.join("same.bin"), dir_a.0.join("link_to_same.bin")).unwrap();

    std::fs::write(dir_b.0.join("same.bin"), &chunk_a).unwrap();
    std::fs::write(dir_b.0.join("only_b.txt"), b"only-b").unwrap();

    let diff = run(
        "directory-diff",
        &ToolInput::BinaryPair {
            left: ferkit_core::BinarySource::File(dir_a.0.clone()),
            right: ferkit_core::BinarySource::File(dir_b.0.clone()),
        },
        &[],
    )
    .unwrap()
    .structured
    .unwrap();
    #[cfg(unix)]
    assert_eq!(diff["change_count"], 6);
    #[cfg(not(unix))]
    assert_eq!(diff["change_count"], 5);

    let dups = run("duplicate-files", &ToolInput::File(dir_a.0.clone()), &[])
        .unwrap()
        .structured
        .unwrap();
    assert_eq!(dups["reclaimable_bytes"], (20 * 1024) as u64);
    assert_eq!(dups["groups"].as_array().unwrap().len(), 1);
}

#[test]
fn archive_inspect_rejects_path_traversal_absolute_and_nul() {
    for bad_name in ["../evil.txt", "/etc/passwd", "a\0b.txt"] {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            writer
                .start_file(bad_name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"payload").unwrap();
            writer.finish().unwrap();
        }
        let zip_bytes = cursor.into_inner();
        assert!(
            run("archive-inspect", &ToolInput::Bytes(zip_bytes), &[]).is_err(),
            "archive-inspect must reject unsafe entry name: {bad_name:?}"
        );
    }
}

#[test]
fn encrypted_pdf_rejected_by_split_and_merge() {
    let mut doc = Document::load_mem(&pdf("AB")).unwrap();
    let enc = doc.add_object(dictionary! {
        "Filter" => "Standard",
        "V" => 1,
        "R" => 2,
        "O" => Object::String(vec![0u8; 32], lopdf::StringFormat::Literal),
        "U" => Object::String(vec![0u8; 32], lopdf::StringFormat::Literal),
        "P" => -4
    });
    doc.trailer.set("Encrypt", enc);
    let mut encrypted = Vec::new();
    doc.save_to(&mut encrypted).unwrap();

    assert!(
        run(
            "pdf-split",
            &ToolInput::Bytes(encrypted.clone()),
            &[("pages", "1")]
        )
        .is_err(),
        "pdf-split must reject encrypted PDF"
    );
    let manifest = json!({
        "files": [{"data": format!("data:application/pdf;base64,{}", STANDARD.encode(&encrypted))}]
    })
    .to_string();
    assert!(
        run("pdf-merge", &ToolInput::from_text(manifest), &[]).is_err(),
        "pdf-merge must reject encrypted PDF"
    );
}

#[test]
fn input_encoding_data_uri_and_previous_binary_guards() {
    assert!(
        run(
            "file-type",
            &ToolInput::from_text("plain text without data uri"),
            &[("input_encoding", "data-uri")]
        )
        .is_err(),
        "data-uri mode must reject plain text"
    );
    assert!(
        run(
            "file-type",
            &ToolInput::Bytes(b"raw bytes not a data uri".to_vec()),
            &[("input_encoding", "data-uri")]
        )
        .is_err(),
        "data-uri mode must reject non-data-uri Bytes"
    );
    assert!(
        run(
            "file-type",
            &ToolInput::from_text("plain text"),
            &[("input_encoding", "previous-binary")]
        )
        .is_err(),
        "previous-binary mode must reject plain text"
    );
}

#[test]
fn pdf_split_all_pages_and_multipage_jpeg_preview_png() {
    let parts = run(
        "pdf-split",
        &ToolInput::Bytes(pdf("ABCD")),
        &[("pages", "all")],
    )
    .unwrap()
    .binary
    .unwrap()
    .bytes;
    for (idx, expected) in ["A", "B", "C", "D"].iter().enumerate() {
        let name = format!("part-{:03}.pdf", idx + 1);
        assert_eq!(contents(&extract(&parts, &name)), *expected);
    }

    let rendered = run(
        "pdf-to-image",
        &ToolInput::Bytes(pdf("AB")),
        &[("pages", "1-2"), ("format", "jpeg")],
    )
    .unwrap();
    let preview = rendered
        .preview_png
        .as_ref()
        .expect("multi-page JPEG ZIP must populate preview_png");
    let img = image::load_from_memory(preview).expect("preview_png must be valid PNG");
    assert_eq!((img.width(), img.height()), (144, 288));
}

#[test]
fn pdf_split_skips_unselected_page_referenced_by_annotation() {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let page1_contents = doc.add_object(Stream::new(
        dictionary! {},
        b"BT (PAGE_ONE_OK) Tj ET".to_vec(),
    ));
    let page2_contents = doc.add_object(Stream::new(
        dictionary! {},
        b"BT (PAGE_TWO_SECRET_MARKER) Tj ET".to_vec(),
    ));
    let page2_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => tree,
        "Contents" => page2_contents,
    });
    let link_annot = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Link",
        "Dest" => vec![page2_id.into(), Object::Name(b"Fit".to_vec())],
    });
    let page1_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => tree,
        "Contents" => page1_contents,
        "Annots" => vec![link_annot.into()],
    });
    doc.objects.insert(
        tree,
        dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page1_id.into(), page2_id.into()],
            "Count" => 2i64,
            "MediaBox" => vec![0.into(), 0.into(), 72.into(), 144.into()],
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => tree});
    doc.trailer.set("Root", catalog);
    let mut source_pdf = Vec::new();
    doc.save_to(&mut source_pdf).unwrap();

    let split_bytes = run(
        "pdf-split",
        &ToolInput::Bytes(source_pdf),
        &[("pages", "1")],
    )
    .unwrap()
    .binary
    .unwrap()
    .bytes;

    let marker = b"PAGE_TWO_SECRET_MARKER";
    assert!(
        !split_bytes.windows(marker.len()).any(|w| w == marker),
        "raw split PDF bytes must not contain unselected page 2 content"
    );

    let out_doc = Document::load_mem(&split_bytes).unwrap();
    assert_eq!(out_doc.get_pages().len(), 1);
    for obj in out_doc.objects.values() {
        if let Object::Stream(stream) = obj {
            assert!(
                !stream.content.windows(marker.len()).any(|w| w == marker),
                "raw stream in split PDF must not contain unselected page 2 content"
            );
            if let Ok(decompressed) = stream.decompressed_content() {
                assert!(
                    !decompressed.windows(marker.len()).any(|w| w == marker),
                    "decompressed stream in split PDF must not contain unselected page 2 content"
                );
            }
        }
    }
}
