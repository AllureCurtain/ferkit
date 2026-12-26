use super::{archive, directory, document, pdf};
use crate::{
    CancellationToken, Confidence, OptionSpec, PreviewKind, Tool, ToolCategory, ToolError,
    ToolInput, ToolOptions, ToolOutput, ToolRegistry, ToolResult, ToolSample,
};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::io::{Cursor, Write};

pub(super) const LIMIT: usize = 128 * 1024 * 1024;
pub(super) const MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Copy)]
enum Files {
    Merge,
    Split,
    Inspect,
    #[cfg(feature = "pdf-render")]
    Render,
    Docx,
    Preview,
    Archive,
    Type,
    Diff,
    Duplicates,
}

pub(super) fn register(registry: &mut ToolRegistry) {
    for tool in [Files::Merge, Files::Split, Files::Inspect] {
        registry.register(tool);
    }
    #[cfg(feature = "pdf-render")]
    registry.register(Files::Render);
    for tool in [
        Files::Docx,
        Files::Preview,
        Files::Archive,
        Files::Type,
        Files::Diff,
        Files::Duplicates,
    ] {
        registry.register(tool);
    }
}

impl Tool for Files {
    fn id(&self) -> &'static str {
        match self {
            Self::Merge => "pdf-merge",
            Self::Split => "pdf-split",
            Self::Inspect => "pdf-inspect",
            #[cfg(feature = "pdf-render")]
            Self::Render => "pdf-to-image",
            Self::Docx => "docx-markdown",
            Self::Preview => "markdown-preview",
            Self::Archive => "archive-inspect",
            Self::Type => "file-type",
            Self::Diff => "directory-diff",
            Self::Duplicates => "duplicate-files",
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Merge => "Merge PDFs",
            Self::Split => "Split PDF",
            Self::Inspect => "PDF Inspector",
            #[cfg(feature = "pdf-render")]
            Self::Render => "PDF to Images",
            Self::Docx => "DOCX ↔ Markdown",
            Self::Preview => "Markdown Preview",
            Self::Archive => "Archive Inspector",
            Self::Type => "File Type",
            Self::Diff => "Directory Diff",
            Self::Duplicates => "Duplicate Files",
        }
    }
    fn summary(&self) -> &'static str {
        match self {
            Self::Merge => "Combine PDF files in a chosen page order",
            Self::Split => "Extract page ranges or group them into a ZIP",
            Self::Inspect => "Read page geometry, rotation, fonts and metadata",
            #[cfg(feature = "pdf-render")]
            Self::Render => "Render selected PDF pages to PNG or JPEG at a specified DPI",
            Self::Docx => "Convert Word documents to Markdown and back",
            Self::Preview => "Preview Markdown and export HTML with a table of contents",
            Self::Archive => "Inspect ZIP, TAR and TAR.GZ and extract selected files",
            Self::Type => "Identify file signatures and check filename extensions",
            Self::Diff => "Compare directories or file manifests by path, type and content",
            Self::Duplicates => "Find identical files and estimate reclaimable space",
        }
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FileDocs
    }
    fn is_two_pane(&self) -> bool {
        matches!(self, Self::Diff)
    }
    fn accepts_binary_pair(&self) -> bool {
        self.is_two_pane()
    }
    fn accepts_binary_input(&self) -> bool {
        let base = matches!(
            self,
            Self::Split | Self::Inspect | Self::Docx | Self::Archive | Self::Type
        );
        #[cfg(feature = "pdf-render")]
        let base = base || matches!(self, Self::Render);
        base
    }
    fn accepts_directory(&self) -> bool {
        matches!(self, Self::Diff | Self::Duplicates)
    }
    fn accepts_multi_file_manifest(&self) -> bool {
        matches!(self, Self::Merge)
    }
    fn detect_bytes(&self, header: &[u8]) -> Confidence {
        match self {
            Self::Inspect if header.starts_with(b"%PDF-") => Confidence::new(0.95),
            Self::Docx
                if header.starts_with(b"PK\x03\x04")
                    && header.windows(5).any(|w| w == b"word/") =>
            {
                Confidence::new(0.95)
            }
            Self::Archive if header.len() >= 262 && &header[257..262] == b"ustar" => {
                Confidence::new(0.92)
            }
            Self::Archive if header.starts_with(b"PK\x03\x04") => Confidence::new(0.90),
            Self::Type
                if header.len() >= 4
                    && (header.contains(&0)
                        || matches!(
                            std::str::from_utf8(header),
                            Err(e) if e.error_len().is_some()
                        )) =>
            {
                Confidence::new(0.60)
            }
            _ => Confidence::NONE,
        }
    }
    fn keywords(&self) -> &'static [&'static str] {
        match self {
            Self::Archive => &["zip", "tar", "gzip", "extract"],
            Self::Docx | Self::Preview => &["word", "markdown", "html", "gfm"],
            Self::Diff | Self::Duplicates => &["folder", "directory", "files", "compare"],
            Self::Type => &["mime", "magic", "signature"],
            _ => &["pdf", "pages", "document"],
        }
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        use OptionSpec as O;
        let mut specs = match self {
            Self::Merge => vec![O::text_opt(
                "order",
                "Page Order",
                "JSON array of file numbers and page ranges",
                "",
            )
            .as_wide()],
            Self::Split => vec![O::text_opt(
                "pages",
                "Pages",
                "One-based ranges, separate groups with semicolons or use all for individual pages",
                "all",
            )
            .as_wide()],
            #[cfg(feature = "pdf-render")]
            Self::Render => vec![
                O::text_opt(
                    "pages",
                    "Pages",
                    "One-based page ranges, e.g. 1,3-5 or all",
                    "1",
                ),
                O::int_opt(
                    "dpi",
                    "DPI",
                    "Resolution in dots per inch",
                    144,
                    Some(12),
                    Some(600),
                ),
                O::select_opt(
                    "format",
                    "Format",
                    "Image encoding",
                    vec!["png", "jpeg"],
                    "png",
                ),
            ],
            Self::Docx => vec![O::select_opt(
                "direction",
                "Direction",
                "Document conversion direction",
                vec!["markdown-to-docx", "docx-to-markdown"],
                "markdown-to-docx",
            )],
            Self::Archive => vec![O::text_opt(
                "extract",
                "Extract",
                "JSON array of entry paths to export as ZIP",
                "[]",
            )
            .as_wide()],
            Self::Type => vec![O::text_opt(
                "filename",
                "Filename",
                "Filename for extension comparison",
                "",
            )],
            Self::Preview => vec![O::bool_opt(
                "toc",
                "Table of Contents",
                "Include links to headings in HTML",
                true,
            )],
            _ => vec![],
        };
        let needs_input_encoding = matches!(
            self,
            Self::Inspect | Self::Split | Self::Docx | Self::Archive | Self::Type
        );
        #[cfg(feature = "pdf-render")]
        let needs_input_encoding = needs_input_encoding || matches!(self, Self::Render);
        if needs_input_encoding {
            specs.push(O::select_opt(
                "input_encoding",
                "Input Encoding",
                "File, data URI or preceding binary attachment",
                vec!["auto", "data-uri", "previous-binary"],
                "auto",
            ));
        }
        specs
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        match self {
            Self::Preview => (Some("markdown"), Some("html")),
            Self::Docx if to_word(o) => (Some("markdown"), Some("json")),
            Self::Docx => (None, Some("markdown")),
            Self::Merge | Self::Diff | Self::Duplicates => (Some("json"), Some("json")),
            _ => (None, Some("json")),
        }
    }
    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        match self {
            Self::Merge => "pdf",
            Self::Split
                if o.get_str("pages", "all") != "all" && !o.get_str("pages", "").contains(';') =>
            {
                "pdf"
            }
            Self::Split => "zip",
            #[cfg(feature = "pdf-render")]
            Self::Render if o.get_str("pages", "1").trim().parse::<usize>().is_err() => "zip",
            #[cfg(feature = "pdf-render")]
            Self::Render if o.get_str("format", "png") == "jpeg" => "jpg",
            #[cfg(feature = "pdf-render")]
            Self::Render => "png",
            Self::Docx if to_word(o) => "docx",
            Self::Docx => "md",
            Self::Preview => "html",
            Self::Archive if o.get_str("extract", "[]") != "[]" => "zip",
            _ => "json",
        }
    }
    fn preview_kind(&self, o: &ToolOptions) -> PreviewKind {
        match self {
            Self::Preview => PreviewKind::Html,
            Self::Docx if !to_word(o) => PreviewKind::Markdown,
            #[cfg(feature = "pdf-render")]
            Self::Render => PreviewKind::Image,
            _ => PreviewKind::None,
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        let sample = r#"{"entries":[{"path":"a","data":"data:;base64,YWJj"},{"path":"b","data":"data:;base64,YWJj"}]}"#;
        Some(match self {
            Self::Diff=>ToolSample::pair(sample,r#"{"entries":[{"path":"a","data":"data:;base64,ZGVm"}]}"#),
            Self::Duplicates=>ToolSample::single(sample),
            Self::Type=>ToolSample::single(super::super::samples::SAMPLE_QR_PNG_DATA_URI),
            Self::Docx|Self::Preview=>ToolSample::single("# FerKit\n\n## Offline\n\n- [x] **Markdown**\n- [ ] PDF\n\n|Format|Type|\n|---|---|\n|DOCX|Word|"),
            Self::Archive=>{
                let mut zip=Bundle::new();
                zip.add("hello.txt","text/plain",b"FerKit").ok()?;
                ToolSample::single(format!("data:application/zip;base64,{}", STANDARD.encode(zip.bytes().ok()?)))
            },
            _=>{
                let uri=format!("data:application/pdf;base64,{}",STANDARD.encode(pdf::sample().ok()?));
                if matches!(self,Self::Merge){
                    ToolSample::single(json!({"files":[{"name":"a.pdf","data":uri},{"name":"b.pdf","data":uri}]}).to_string())
                }else{ToolSample::single(uri)}
            }
        })
    }
    fn execute(
        &self,
        input: &ToolInput,
        o: &ToolOptions,
        c: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        c.check()?;
        let result = match self {
            Self::Merge => match input {
                ToolInput::MultiFile(paths) => pdf::merge_files(paths, o, c),
                _ => pdf::merge(&bounded_text(input, c)?, o, c),
            },
            Self::Split => pdf::split(&bytes(input, o, c)?, o, c),
            Self::Inspect => pdf::inspect(&bytes(input, o, c)?, c),
            #[cfg(feature = "pdf-render")]
            Self::Render => pdf::render(bytes(input, o, c)?, o, c),
            Self::Docx if to_word(o) => document::to_docx(&bounded_text(input, c)?, c),
            Self::Docx => document::from_docx(bytes(input, o, c)?, c),
            Self::Preview => document::preview(&bounded_text(input, c)?, o, c),
            Self::Archive => archive::inspect(&bytes(input, o, c)?, o, c),
            Self::Type => archive::identify(&bytes(input, o, c)?, input, o),
            Self::Diff => directory::diff(input, c),
            Self::Duplicates => directory::duplicates(input, c),
        }?;
        c.check()?;
        Ok(result)
    }
}

fn to_word(o: &ToolOptions) -> bool {
    o.get_str("direction", "markdown-to-docx") == "markdown-to-docx"
}

pub(super) fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}

pub(super) fn report(data: Value) -> ToolResult<ToolOutput> {
    Ok(ToolOutput::with_structured(
        serde_json::to_string_pretty(&data).map_err(invalid)?,
        data,
    ))
}

pub(super) fn inline(s: &str) -> ToolResult<Vec<u8>> {
    let (_, payload) = super::super::util::strip_data_uri(s.trim())
        .ok_or_else(|| invalid("Expected a base64 data URI"))?;
    if payload.len() > LIMIT * 2 {
        return Err(invalid("Input exceeds size limit"));
    }
    let decoded = super::super::util::decode_base64_auto(payload).map_err(invalid)?;
    if decoded.len() > LIMIT {
        return Err(invalid("Input exceeds 128 MiB"));
    }
    Ok(decoded)
}

fn read_bounded(input: &ToolInput, max_bytes: usize, c: &CancellationToken) -> ToolResult<Vec<u8>> {
    let mut data = Vec::new();
    input.for_each_chunk(|chunk| {
        c.check()?;
        if data.len().saturating_add(chunk.len()) > max_bytes {
            return Err(invalid(format!(
                "Input exceeds {} MiB",
                max_bytes / (1024 * 1024)
            )));
        }
        data.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(data)
}

fn bounded_text(input: &ToolInput, c: &CancellationToken) -> ToolResult<String> {
    let data = read_bounded(input, LIMIT, c)?;
    String::from_utf8(data).map_err(|e| invalid(format!("input bytes are not valid UTF-8: {e}")))
}

fn bytes(input: &ToolInput, o: &ToolOptions, c: &CancellationToken) -> ToolResult<Vec<u8>> {
    match o.get_str("input_encoding", "auto") {
        "previous-binary" => {
            if !matches!(
                input,
                ToolInput::Bytes(_) | ToolInput::File(_) | ToolInput::Stdin
            ) {
                return Err(invalid(
                    "Expected binary input when input_encoding is `previous-binary`",
                ));
            }
            read_bounded(input, LIMIT, c)
        }
        "data-uri" => {
            let data = read_bounded(input, LIMIT * 2, c)?;
            let text = std::str::from_utf8(&data)
                .map_err(|_| invalid("Expected a UTF-8 base64 data URI"))?;
            inline(text)
        }
        _ => {
            if matches!(input, ToolInput::Text(_) | ToolInput::Rope(_)) {
                let data = read_bounded(input, LIMIT * 2, c)?;
                if data.trim_ascii_start().starts_with(b"data:") {
                    return inline(std::str::from_utf8(&data).map_err(invalid)?);
                }
                if data.len() > LIMIT {
                    return Err(invalid("Input exceeds 128 MiB"));
                }
                Ok(data)
            } else {
                read_bounded(input, LIMIT, c)
            }
        }
    }
}

pub(super) struct Bundle {
    zip: zip::ZipWriter<Cursor<Vec<u8>>>,
    files: Vec<Value>,
    total: usize,
}

impl Bundle {
    pub(super) fn new() -> Self {
        Self {
            zip: zip::ZipWriter::new(Cursor::new(Vec::new())),
            files: Vec::new(),
            total: 0,
        }
    }
    pub(super) fn add(&mut self, name: &str, mime: &str, data: &[u8]) -> ToolResult<()> {
        self.total += data.len();
        if self.total > LIMIT || self.files.len() >= MAX_ENTRIES {
            return Err(invalid("Archive output limit exceeded"));
        }
        let opts =
            zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
        self.zip.start_file(name, opts).map_err(invalid)?;
        self.zip.write_all(data).map_err(invalid)?;
        self.files
            .push(json!({"name":name,"mime":mime,"byte_length":data.len()}));
        Ok(())
    }
    fn bytes(self) -> ToolResult<Vec<u8>> {
        Ok(self.zip.finish().map_err(invalid)?.into_inner())
    }
    pub(super) fn finish(self, mut data: Value) -> ToolResult<ToolOutput> {
        data["file_count"] = json!(self.files.len());
        data["files"] = json!(self.files);
        Ok(report(data)?.with_binary(self.bytes()?, "application/zip"))
    }
}
