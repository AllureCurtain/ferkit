//! Integration tests for `ferkit-core` v2 contracts:
//! - `ToolInput::MultiFile` & `ToolInput::Directory`
//! - `SmartDetector::detect_bytes` & `SmartDetector::detect_file`
//! - Automatic binary attachment chaining in `Pipeline`
//! - `RecipeOverride` & `Pipeline::with_option_overrides`
//! - Extended `ToolDescriptor` capability metadata

#![cfg(feature = "full")]

use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ferkit_core::{
    CancellationToken, OverrideTarget, Pipeline, PreviewKind, RecipeOverride, SmartDetector,
    ToolError, ToolInput, ToolOptions, ToolRegistry,
};
use lopdf::{dictionary, Document, Object, Stream};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(tag: &str) -> TempDirGuard {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let unique = format!("ferkit-v2-{tag}-{}-{seq}", std::process::id());
    let path = std::env::temp_dir().join(unique);
    fs::create_dir_all(&path).expect("create temp dir");
    TempDirGuard(path)
}

fn make_pdf(labels: &str) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let mut kids = Vec::<Object>::new();
    for label in labels.chars() {
        let contents = doc.add_object(Stream::new(
            dictionary! {},
            format!("BT /F1 12 Tf 10 50 Td ({label}) Tj ET").into_bytes(),
        ));
        kids.push(
            doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => tree,
                "Contents" => contents,
            })
            .into(),
        );
    }
    doc.objects.insert(
        tree,
        dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => labels.len() as i64,
            "MediaBox" => vec![0.into(), 0.into(), 72.into(), 144.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        }
        .into(),
    );
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", root);
    let mut data = Vec::new();
    doc.save_to(&mut data).expect("save pdf");
    data
}

fn pdf_labels(data: &[u8]) -> String {
    let doc = Document::load_mem(data).expect("load merged pdf");
    doc.get_pages()
        .into_values()
        .map(|id| {
            let stream = doc.get_page_content(id);
            let pos = stream.iter().position(|&b| b == b'(').expect("label paren");
            stream[pos + 1] as char
        })
        .collect()
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        for &(name, body) in entries {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .expect("start zip entry");
            writer.write_all(body).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

#[test]
fn multi_file_and_directory_tool_input_guards_and_execution() {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();
    let dir = make_temp_dir("inputs");

    // ToolInput::MultiFile with pdf-merge
    let pdf1 = dir.0.join("part1.pdf");
    let pdf2 = dir.0.join("part2.pdf");
    fs::write(&pdf1, make_pdf("AB")).expect("write part1.pdf");
    fs::write(&pdf2, make_pdf("C")).expect("write part2.pdf");

    let multi = ToolInput::from_multi_file(vec![pdf1, pdf2]);
    assert_eq!(multi.as_str_opt(), None);
    assert!(matches!(
        multi.try_borrow_text(),
        Err(ToolError::InvalidInput(_))
    ));
    assert!(matches!(
        multi.try_to_bytes(),
        Err(ToolError::InvalidInput(_))
    ));
    assert!(matches!(
        multi.try_to_rope(),
        Err(ToolError::InvalidInput(_))
    ));
    assert!(matches!(
        multi.try_borrow_pair(),
        Err(ToolError::InvalidInput(_))
    ));
    assert!(matches!(
        multi.for_each_chunk(|_| Ok(())),
        Err(ToolError::InvalidInput(_))
    ));

    let pdf_merge = reg.get("pdf-merge").expect("pdf-merge tool");
    let merge_opts = ToolOptions::from_defaults(&pdf_merge.options_schema());
    let merged = pdf_merge
        .execute(&multi, &merge_opts, &cancel)
        .expect("pdf-merge succeeds on MultiFile");
    let merged_bytes = merged.binary.expect("merged pdf binary").bytes;
    assert_eq!(pdf_labels(&merged_bytes), "ABC");

    // ToolInput::Directory with duplicate-files
    let dup_dir = make_temp_dir("dup-dir");
    let payload = vec![0x5au8; 4096];
    fs::write(dup_dir.0.join("alpha.bin"), &payload).expect("write alpha");
    fs::write(dup_dir.0.join("beta.bin"), &payload).expect("write beta");
    fs::write(dup_dir.0.join("unique.bin"), b"different").expect("write unique");

    let dir_input = ToolInput::from_directory(&dup_dir.0);
    assert_eq!(dir_input.as_str_opt(), None);
    assert!(matches!(
        dir_input.try_borrow_text(),
        Err(ToolError::InvalidInput(_))
    ));
    assert!(matches!(
        dir_input.try_to_bytes(),
        Err(ToolError::InvalidInput(_))
    ));

    let dup_tool = reg.get("duplicate-files").expect("duplicate-files tool");
    let dup_opts = ToolOptions::from_defaults(&dup_tool.options_schema());
    let dup_out = dup_tool
        .execute(&dir_input, &dup_opts, &cancel)
        .expect("duplicate-files succeeds on Directory");
    let structured = dup_out.structured.expect("structured output");
    assert_eq!(structured["reclaimable_bytes"], 4096);
    assert_eq!(structured["groups"].as_array().expect("groups").len(), 1);
}

#[test]
fn smart_detector_detect_bytes_and_detect_file_across_formats() {
    let reg = ToolRegistry::with_builtin_tools();
    let dir = make_temp_dir("detect");

    // Empty input returns empty results
    assert!(SmartDetector::detect_bytes(&reg, &[]).is_empty());
    assert!(SmartDetector::detect_bytes_best(&reg, &[]).is_none());

    let pdf_bytes = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n";
    let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    let zip_bytes = make_zip(&[("notes.txt", b"hello archive")]);
    let docx_bytes = make_zip(&[("word/document.xml", b"<w:document/>")]);
    let xlsx_bytes = make_zip(&[("xl/workbook.xml", b"<workbook/>")]);
    let parquet_bytes = b"PAR1\x00\x00\x00\x00PAR1";
    let gzip_bytes: &[u8] = &[0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00];
    let zstd_bytes: &[u8] = &[0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x58, 0x00, 0x00];
    let mut tar_bytes = vec![0u8; 512];
    tar_bytes[257..262].copy_from_slice(b"ustar");
    let mut der_bytes = vec![0u8; 72];
    der_bytes[0] = 0x30;
    der_bytes[1] = 0x82;
    der_bytes[2] = 0x00;
    der_bytes[3] = 0x44;
    let unknown_bin: &[u8] = &[0x00, 0xff, 0x01, 0x02, 0x03, 0x04];
    let utf8_json = br#"{"service":"ferkit","version":2,"ok":true}"#;

    let cases: &[(&str, &[u8], &str)] = &[
        ("pdf", pdf_bytes, "pdf-inspect"),
        ("png", png_bytes, "image-inspect"),
        ("zip", &zip_bytes, "archive-inspect"),
        ("docx", &docx_bytes, "docx-markdown"),
        ("xlsx", &xlsx_bytes, "excel-convert"),
        ("parquet", parquet_bytes, "parquet-viewer"),
        ("gzip", gzip_bytes, "gzip-decompress"),
        ("zstd", zstd_bytes, "gzip-decompress"),
        ("tar", &tar_bytes, "archive-inspect"),
        ("der", &der_bytes, "x509-decode"),
        ("unknown-binary", unknown_bin, "file-type"),
        ("utf8-json", utf8_json, "json-format"),
    ];

    for &(label, bytes, expected_tool) in cases {
        let best = SmartDetector::detect_bytes_best(&reg, bytes);
        assert_eq!(
            best.as_ref().map(|m| m.tool_id),
            Some(expected_tool),
            "detect_bytes_best mismatch for `{label}`: got {best:?}"
        );

        let file_path = dir.0.join(format!("{label}.bin"));
        fs::write(&file_path, bytes).expect("write detect fixture");
        let file_best =
            SmartDetector::detect_file_best(&reg, &file_path).expect("detect_file_best succeeds");
        assert_eq!(
            file_best.as_ref().map(|m| m.tool_id),
            Some(expected_tool),
            "detect_file_best mismatch for `{label}`: got {file_best:?}"
        );
    }

    // Truncated trailing UTF-8 sequence still detects valid UTF-8 prefix
    let mut truncated_utf8 = br#"{"hello":"world","tag":"ok"}"#.to_vec();
    truncated_utf8.extend_from_slice(&[0xe4, 0xb8]); // incomplete 3-byte UTF-8 char
    assert_eq!(
        SmartDetector::detect_bytes_best(&reg, &truncated_utf8).map(|m| m.tool_id),
        Some("json-format")
    );

    // Empty file yields empty match list
    let empty_file = dir.0.join("empty.bin");
    fs::write(&empty_file, []).expect("write empty file");
    assert!(SmartDetector::detect_file(&reg, &empty_file)
        .expect("detect empty file")
        .is_empty());
}

#[test]
fn pipeline_auto_chains_binary_attachments_between_binary_tools() {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    // 1. qr-generate render=png-data-uri | qr-decode
    let qr_pipe =
        Pipeline::parse("qr-generate render=png-data-uri | qr-decode").expect("parse qr pipeline");
    let qr_report = qr_pipe
        .execute(&reg, &ToolInput::from_text("ferkit-v2-qr-payload"), &cancel)
        .expect("qr auto-binary pipeline succeeds");
    assert_eq!(qr_report.final_output.text.trim(), "ferkit-v2-qr-payload");

    // 2. image-crop | image-compress (image-crop emits JSON text + PNG binary;
    //    auto binary chaining passes the PNG bytes to image-compress)
    let sample_uri = reg
        .get("image-crop")
        .expect("image-crop")
        .sample_input()
        .expect("image-crop sample")
        .left;
    let img_pipe = Pipeline::parse("image-crop width=32 height=32 | image-compress format=webp")
        .expect("parse image pipeline");
    let img_report = img_pipe
        .execute(&reg, &ToolInput::from_text(sample_uri), &cancel)
        .expect("image auto-binary pipeline succeeds");
    let out_bin = img_report
        .final_output
        .binary
        .as_ref()
        .expect("image-compress emits binary");
    assert_eq!(out_bin.mime, "image/webp");
    assert!(!out_bin.bytes.is_empty());
    let structured = img_report
        .final_output
        .structured
        .as_ref()
        .expect("image-compress structured output");
    assert_eq!(structured["width"], 32);
    assert_eq!(structured["height"], 32);

    // 3. Explicit input_encoding=previous-binary still fails when previous step has no binary
    let bad_pipe = Pipeline::parse("base64-encode | file-type input_encoding=previous-binary")
        .expect("parse bad binary pipeline");
    let err = bad_pipe
        .execute(&reg, &ToolInput::from_text("hello"), &cancel)
        .expect_err("previous-binary without attachment must fail");
    assert!(err.to_string().contains("binary attachment"));
}

#[test]
fn recipe_override_parsing_application_and_validation() {
    let reg = ToolRegistry::with_builtin_tools();
    let cancel = CancellationToken::new();

    // Parse forms
    assert_eq!(
        RecipeOverride::parse("indent=4").expect("parse unique"),
        RecipeOverride {
            target: OverrideTarget::AnyUnique,
            key: "indent".to_owned(),
            value: "4".to_owned(),
        }
    );
    assert_eq!(
        RecipeOverride::parse("2.indent=4").expect("parse step index"),
        RecipeOverride {
            target: OverrideTarget::StepIndex(2),
            key: "indent".to_owned(),
            value: "4".to_owned(),
        }
    );
    assert_eq!(
        RecipeOverride::parse("json-format.sort_keys=true").expect("parse tool id"),
        RecipeOverride {
            target: OverrideTarget::ToolId("json-format".to_owned()),
            key: "sort_keys".to_owned(),
            value: "true".to_owned(),
        }
    );

    // Malformed override specs rejected
    for bad in [
        "missing-equals",
        "=value",
        "0.indent=2",
        ".indent=2",
        "1.=2",
    ] {
        assert!(
            RecipeOverride::parse(bad).is_err(),
            "expected parse error for `{bad}`"
        );
    }

    // Unique key + ToolId overrides on `url-decode | json-format`
    let base = Pipeline::parse("url-decode | json-format indent=2").expect("parse base");
    let overrides = vec![
        RecipeOverride::parse("sort_keys=true").expect("unique key"),
        RecipeOverride::parse("json-format.indent=4").expect("tool id override"),
    ];
    let updated = base
        .with_option_overrides(&reg, &overrides)
        .expect("apply overrides");
    let report = updated
        .execute(
            &reg,
            &ToolInput::from_text("%7B%22b%22%3A1%2C%22a%22%3A2%7D"),
            &cancel,
        )
        .expect("execute overridden pipeline");
    let text = &report.final_output.text;
    assert!(text.contains("    \"a\": 2"));
    assert!(text.find("\"a\"").expect("a") < text.find("\"b\"").expect("b"));

    // StepIndex override disambiguates duplicate tools
    let dup_pipe =
        Pipeline::parse("json-format indent=2 | json-format indent=2").expect("parse dup pipeline");
    let step_override = vec![RecipeOverride::parse("2.indent=4").expect("step 2 override")];
    let updated_dup = dup_pipe
        .with_option_overrides(&reg, &step_override)
        .expect("apply step index override");
    assert_eq!(
        updated_dup.steps()[0].raw_options,
        vec![("indent".to_owned(), "2".to_owned())]
    );
    assert_eq!(
        updated_dup.steps()[1].raw_options,
        vec![("indent".to_owned(), "4".to_owned())]
    );

    // Ambiguous AnyUnique override rejected when >1 step declares the key
    let ambiguous = vec![RecipeOverride::parse("indent=4").expect("ambiguous spec")];
    let err = dup_pipe
        .with_option_overrides(&reg, &ambiguous)
        .expect_err("ambiguous unique override must fail");
    assert!(err.to_string().contains("ambiguous"));

    // Unknown option rejected across all target forms
    for spec in ["bogus=1", "1.bogus=1", "json-format.bogus=1"] {
        let ov = vec![RecipeOverride::parse(spec).expect("parse unknown spec")];
        assert!(
            base.with_option_overrides(&reg, &ov).is_err(),
            "unknown option `{spec}` must fail"
        );
    }

    // Out-of-range step index and unmatched tool ID rejected
    let out_of_range = vec![RecipeOverride::parse("3.indent=4").expect("step 3")];
    assert!(base.with_option_overrides(&reg, &out_of_range).is_err());

    let missing_tool = vec![RecipeOverride::parse("hash.algorithm=sha256").expect("missing tool")];
    assert!(base.with_option_overrides(&reg, &missing_tool).is_err());
}

#[test]
fn tool_descriptor_exposes_v2_capability_fields_and_serialization() {
    let reg = ToolRegistry::with_builtin_tools();

    let hash_desc = reg.get("hash").expect("hash").descriptor();
    assert!(hash_desc.accepts_binary_input);
    assert!(hash_desc.supports_streaming_stdin);
    assert!(hash_desc.is_deterministic);
    assert!(!hash_desc.accepts_binary_pair);
    assert!(!hash_desc.accepts_directory);
    assert!(!hash_desc.accepts_multi_file_manifest);
    assert_eq!(hash_desc.inverse_tool_id, None);
    assert_eq!(hash_desc.two_pane_labels, None);

    let hash_json = serde_json::to_value(&hash_desc).expect("serialize hash descriptor");
    assert_eq!(hash_json["accepts_binary_input"], true);
    assert_eq!(hash_json["supports_streaming_stdin"], true);
    assert_eq!(hash_json["is_deterministic"], true);
    assert!(hash_json.get("inverse_tool_id").is_none());
    assert!(hash_json.get("two_pane_labels").is_none());

    let b64_desc = reg
        .get("base64-encode")
        .expect("base64-encode")
        .descriptor();
    assert!(b64_desc.accepts_binary_input);
    assert!(b64_desc.supports_streaming_stdin);
    assert_eq!(b64_desc.inverse_tool_id, Some("base64-decode"));

    let merge_desc = reg.get("pdf-merge").expect("pdf-merge").descriptor();
    assert!(merge_desc.accepts_multi_file_manifest);
    assert!(!merge_desc.accepts_binary_input);

    let dup_desc = reg
        .get("duplicate-files")
        .expect("duplicate-files")
        .descriptor();
    assert!(dup_desc.accepts_directory);

    let diff_desc = reg.get("image-diff").expect("image-diff").descriptor();
    assert!(diff_desc.accepts_binary_pair);
    assert!(diff_desc.accepts_binary_input);
    assert_eq!(diff_desc.preview_kind, PreviewKind::Image);
    assert!(diff_desc.two_pane_labels.is_some());

    let diff_json = serde_json::to_value(&diff_desc).expect("serialize image-diff descriptor");
    assert_eq!(diff_json["accepts_binary_pair"], true);
    assert!(diff_json.get("two_pane_labels").is_some());
}
