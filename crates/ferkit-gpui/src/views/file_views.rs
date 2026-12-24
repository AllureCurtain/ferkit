//! Dedicated interactive visual previews for `file-docs` tools:
//! - `archive-inspect`: collapsible directory tree + file extraction checkboxes
//! - `directory-diff`: collapsible change tree with colored status badges
//! - `duplicate-files`: collapsible duplicate groups with reclaimable size totals
//! - `pdf-to-image`: multi-page pager & quick jump strip decoded from ZIP bundles
//! - `markdown-preview`: chunked large-document preview with interactive TOC sidebar

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read};
use std::sync::Arc;

use ferkit_core::ToolOutput;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::workspace::FerKitWorkspace;

const MAX_PDF_PAGES: usize = 50;
const MAX_PDF_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const MD_LARGE_DOC_THRESHOLD: usize = 256 * 1024;
const MD_CHUNK_TARGET_BYTES: usize = 32 * 1024;
const MD_CHUNK_MAX_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub enum FileDocPreview {
    ArchiveTree(Arc<ArchiveTreeData>),
    DirectoryDiffTree(Arc<DirectoryDiffData>),
    DuplicateGroups(Arc<DuplicateGroupsData>),
    PdfPages(Arc<PdfPagesData>),
    MarkdownChunks(Arc<MarkdownChunksData>),
}

#[derive(Clone, Debug)]
pub struct ArchiveTreeData {
    pub format: String,
    pub entries: Vec<ArchiveEntryRow>,
    pub total_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ArchiveEntryRow {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct DirectoryDiffData {
    pub changes: Vec<DirectoryChangeRow>,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub type_changed: usize,
}

#[derive(Clone, Debug)]
pub struct DirectoryChangeRow {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub change: String,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroupsData {
    pub groups: Vec<DuplicateGroup>,
    pub reclaimable_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub size: u64,
    pub reclaimable_bytes: u64,
    pub files: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct PdfPagesData {
    pub pages: Vec<PdfPageSlide>,
    pub dpi: u64,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct PdfPageSlide {
    pub label: String,
    pub render_image: Arc<RenderImage>,
    pub width_px: u32,
    pub height_px: u32,
    pub byte_len: usize,
}

#[derive(Clone, Debug)]
pub struct MarkdownChunksData {
    pub headings: Vec<(u8, String, usize)>,
    pub chunks: Vec<SharedString>,
    pub total_bytes: usize,
}

pub struct FileDocViewProps<'a> {
    pub preview: &'a FileDocPreview,
    pub collapsed_dirs: &'a HashSet<String>,
    pub selected_extract_paths: &'a HashSet<String>,
    pub active_pdf_page: usize,
    pub active_md_chunk: usize,
    pub locale: Locale,
}

pub fn parse_file_doc_preview(
    tool_id: &str,
    output: &ToolOutput,
    svg_renderer: &SvgRenderer,
) -> Option<FileDocPreview> {
    match tool_id {
        "archive-inspect" => parse_archive_tree(output).map(FileDocPreview::ArchiveTree),
        "directory-diff" => parse_directory_diff(output).map(FileDocPreview::DirectoryDiffTree),
        "duplicate-files" => parse_duplicate_groups(output).map(FileDocPreview::DuplicateGroups),
        "pdf-to-image" => parse_pdf_pages(output, svg_renderer).map(FileDocPreview::PdfPages),
        "markdown-preview" => parse_markdown_chunks(output).map(FileDocPreview::MarkdownChunks),
        _ => None,
    }
}

pub fn render_file_doc_preview(
    props: FileDocViewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    match props.preview {
        FileDocPreview::ArchiveTree(data) => render_archive_tree(
            data,
            props.collapsed_dirs,
            props.selected_extract_paths,
            props.locale,
            cx,
        ),
        FileDocPreview::DirectoryDiffTree(data) => {
            render_directory_diff_tree(data, props.collapsed_dirs, cx)
        }
        FileDocPreview::DuplicateGroups(data) => {
            render_duplicate_groups(data, props.collapsed_dirs, cx)
        }
        FileDocPreview::PdfPages(data) => {
            render_pdf_pages(data, props.active_pdf_page, props.locale, cx)
        }
        FileDocPreview::MarkdownChunks(data) => {
            render_markdown_chunks(data, props.active_md_chunk, props.locale, cx)
        }
    }
}

fn format_bytes_u64(bytes: u64) -> String {
    format_bytes(usize::try_from(bytes).unwrap_or(usize::MAX))
}

fn with_alpha(c: Hsla, a: f32) -> Hsla {
    hsla(c.h, c.s, c.l, a)
}

fn normalize_rel_path(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn compare_tree_paths(a_path: &str, a_dir: bool, b_path: &str, b_dir: bool) -> Ordering {
    let a_parts: Vec<&str> = a_path.split('/').collect();
    let b_parts: Vec<&str> = b_path.split('/').collect();
    let shared = a_parts.len().min(b_parts.len());

    for idx in 0..shared {
        if a_parts[idx] != b_parts[idx] {
            let a_seg_is_dir = idx + 1 < a_parts.len() || a_dir;
            let b_seg_is_dir = idx + 1 < b_parts.len() || b_dir;
            return b_seg_is_dir
                .cmp(&a_seg_is_dir)
                .then_with(|| a_parts[idx].cmp(b_parts[idx]));
        }
    }

    a_parts
        .len()
        .cmp(&b_parts.len())
        .then_with(|| b_dir.cmp(&a_dir))
}

fn has_collapsed_ancestor(path: &str, collapsed_dirs: &HashSet<String>) -> bool {
    if collapsed_dirs.is_empty() {
        return false;
    }
    let mut cursor = path;
    while let Some((parent, _)) = cursor.rsplit_once('/') {
        if collapsed_dirs.contains(parent) {
            return true;
        }
        cursor = parent;
    }
    false
}

fn parse_archive_tree(output: &ToolOutput) -> Option<Arc<ArchiveTreeData>> {
    let structured = output.structured.as_ref()?;
    let raw_entries = structured.get("entries")?.as_array()?;
    let format = structured
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("archive")
        .to_owned();

    let mut map: BTreeMap<String, (u64, bool)> = BTreeMap::new();
    let mut computed_total = 0u64;

    for item in raw_entries {
        let Some(raw_path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(path) = normalize_rel_path(raw_path) else {
            continue;
        };
        let is_dir = item
            .get("directory")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let size = item.get("size").and_then(Value::as_u64).unwrap_or(0);
        if !is_dir {
            computed_total = computed_total.saturating_add(size);
        }

        // Insert implicit ancestor directories so nested paths always have collapsible parents.
        let mut prefix = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            map.entry(prefix.clone()).or_insert((0, true));
        }
        map.insert(path, (size, is_dir));
    }

    let mut entries: Vec<ArchiveEntryRow> = map
        .into_iter()
        .map(|(path, (size, is_dir))| {
            let depth = path.matches('/').count();
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            ArchiveEntryRow {
                path,
                name,
                depth,
                size,
                is_dir,
            }
        })
        .collect();

    entries.sort_by(|a, b| compare_tree_paths(&a.path, a.is_dir, &b.path, b.is_dir));

    let total_bytes = structured
        .get("uncompressed_bytes")
        .and_then(Value::as_u64)
        .unwrap_or(computed_total);

    Some(Arc::new(ArchiveTreeData {
        format,
        entries,
        total_bytes,
    }))
}

fn parse_directory_diff(output: &ToolOutput) -> Option<Arc<DirectoryDiffData>> {
    let structured = output.structured.as_ref()?;
    let raw_changes = structured.get("changes")?.as_array()?;

    let mut added = 0usize;
    let mut removed = 0usize;
    let mut modified = 0usize;
    let mut type_changed = 0usize;
    let mut map: BTreeMap<String, (String, bool)> = BTreeMap::new();

    for item in raw_changes {
        let Some(raw_path) = item.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(path) = normalize_rel_path(raw_path) else {
            continue;
        };
        let change = item
            .get("change")
            .and_then(Value::as_str)
            .unwrap_or("modified")
            .to_owned();
        match change.as_str() {
            "added" => added += 1,
            "removed" => removed += 1,
            "modified" => modified += 1,
            "type_changed" => type_changed += 1,
            _ => {}
        }

        let mut prefix = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            map.entry(prefix.clone())
                .or_insert_with(|| (String::new(), true));
        }

        map.entry(path)
            .and_modify(|(existing_change, _)| {
                *existing_change = change.clone();
            })
            .or_insert((change, false));
    }

    let mut changes: Vec<DirectoryChangeRow> = map
        .into_iter()
        .map(|(path, (change, is_dir))| {
            let depth = path.matches('/').count();
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            DirectoryChangeRow {
                path,
                name,
                depth,
                change,
                is_dir,
            }
        })
        .collect();

    changes.sort_by(|a, b| compare_tree_paths(&a.path, a.is_dir, &b.path, b.is_dir));

    Some(Arc::new(DirectoryDiffData {
        changes,
        added,
        removed,
        modified,
        type_changed,
    }))
}

fn parse_duplicate_groups(output: &ToolOutput) -> Option<Arc<DuplicateGroupsData>> {
    let structured = output.structured.as_ref()?;
    let raw_groups = structured.get("groups")?.as_array()?;

    let mut groups = Vec::with_capacity(raw_groups.len());
    let mut sum_reclaimable = 0u64;

    for item in raw_groups {
        let size = item.get("size").and_then(Value::as_u64).unwrap_or(0);
        let files: Vec<String> = item
            .get("files")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if files.is_empty() {
            continue;
        }
        let group_reclaimable = item
            .get("reclaimable_bytes")
            .and_then(Value::as_u64)
            .unwrap_or_else(|| size.saturating_mul(files.len().saturating_sub(1) as u64));
        sum_reclaimable = sum_reclaimable.saturating_add(group_reclaimable);
        groups.push(DuplicateGroup {
            size,
            reclaimable_bytes: group_reclaimable,
            files,
        });
    }

    let reclaimable_bytes = structured
        .get("reclaimable_bytes")
        .and_then(Value::as_u64)
        .unwrap_or(sum_reclaimable);

    Some(Arc::new(DuplicateGroupsData {
        groups,
        reclaimable_bytes,
    }))
}

fn parse_pdf_pages(output: &ToolOutput, svg_renderer: &SvgRenderer) -> Option<Arc<PdfPagesData>> {
    let bin = output.binary.as_ref()?;
    if bin.mime != "application/zip" {
        return None;
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(&bin.bytes)).ok()?;
    let mut candidates: Vec<(String, usize, ImageFormat)> = Vec::new();

    for idx in 0..archive.len() {
        let Ok(entry) = archive.by_index(idx) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let name = raw_name.into_owned();
        let lower = name.to_ascii_lowercase();
        let format = if lower.ends_with(".png") {
            ImageFormat::Png
        } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            ImageFormat::Jpeg
        } else {
            continue;
        };
        candidates.push((name, idx, format));
    }

    if candidates.is_empty() {
        return None;
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    let mut pages = Vec::new();
    let mut total_bytes = 0usize;
    let mut truncated = false;

    for (name, idx, format) in candidates {
        if pages.len() >= MAX_PDF_PAGES {
            truncated = true;
            break;
        }
        let Ok(entry) = archive.by_index(idx) else {
            continue;
        };
        let remaining = MAX_PDF_TOTAL_BYTES.saturating_sub(total_bytes);
        if remaining == 0 {
            truncated = true;
            break;
        }
        let mut buf = Vec::new();
        let mut limited = entry.take((remaining as u64).saturating_add(1));
        if limited.read_to_end(&mut buf).is_err() {
            continue;
        }
        if buf.len() > remaining {
            truncated = true;
            break;
        }
        let byte_len = buf.len();
        let image = Image::from_bytes(format, buf);
        let Ok(render_image) = image.to_image_data(svg_renderer.clone()) else {
            continue;
        };
        let raw_size = render_image.size(0);
        if raw_size.width.0 <= 0 || raw_size.height.0 <= 0 {
            continue;
        }
        total_bytes = total_bytes.saturating_add(byte_len);
        let label = name.rsplit('/').next().unwrap_or(&name).to_owned();
        pages.push(PdfPageSlide {
            label,
            render_image,
            width_px: raw_size.width.0 as u32,
            height_px: raw_size.height.0 as u32,
            byte_len,
        });
    }

    if pages.is_empty() {
        return None;
    }

    let dpi = output
        .structured
        .as_ref()
        .and_then(|v| v.get("dpi"))
        .and_then(Value::as_u64)
        .unwrap_or(144);

    Some(Arc::new(PdfPagesData {
        pages,
        dpi,
        truncated,
    }))
}

fn floor_char_boundary(s: &str, mut index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn find_heading_boundary(slice: &str, min_offset: usize) -> Option<usize> {
    let start = floor_char_boundary(slice, min_offset.min(slice.len()));
    let tail = &slice[start..];
    let mut best: Option<usize> = None;
    for marker in ["<h1", "<h2", "<h3"] {
        if let Some(pos) = tail.find(marker) {
            let abs = start + pos;
            let bytes = slice.as_bytes();
            if abs + 3 < bytes.len() && matches!(bytes[abs + 3], b'>' | b' ') {
                best = Some(best.map_or(abs, |cur| cur.min(abs)));
            }
        }
    }
    best
}

fn split_html_chunks(html: &str) -> Vec<SharedString> {
    if html.len() <= MD_CHUNK_MAX_BYTES {
        return vec![SharedString::from(html.to_owned())];
    }

    let mut chunks = Vec::new();
    let mut offset = 0usize;

    while offset < html.len() {
        let remaining = html.len() - offset;
        if remaining <= MD_CHUNK_MAX_BYTES {
            chunks.push(SharedString::from(html[offset..].to_owned()));
            break;
        }

        let window_end = floor_char_boundary(html, offset + MD_CHUNK_MAX_BYTES);
        let window = &html[offset..window_end];

        let split_rel = find_heading_boundary(window, MD_CHUNK_TARGET_BYTES / 2)
            .or_else(|| {
                let target = floor_char_boundary(window, MD_CHUNK_TARGET_BYTES);
                window[target..]
                    .find('\n')
                    .map(|p| target + p + 1)
                    .or_else(|| window[..target].rfind('\n').map(|p| p + 1))
            })
            .filter(|&rel| rel > 0 && rel <= window.len())
            .unwrap_or_else(|| floor_char_boundary(window, MD_CHUNK_TARGET_BYTES).max(1));

        let next_offset = offset + split_rel;
        chunks.push(SharedString::from(html[offset..next_offset].to_owned()));
        offset = next_offset;
    }

    if chunks.is_empty() {
        chunks.push(SharedString::from(String::new()));
    }
    chunks
}

fn escape_html_text(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn chunk_contains_heading(chunk: &str, depth: u8, title: &str, escaped_title: &str) -> bool {
    let open = format!("<h{depth}");
    let close = format!("</h{depth}>");
    let mut cursor = 0usize;
    while let Some(rel) = chunk[cursor..].find(&open) {
        let start = cursor + rel;
        let after_tag = start + open.len();
        if after_tag < chunk.len() && matches!(chunk.as_bytes()[after_tag], b'>' | b' ') {
            if let Some(gt_rel) = chunk[after_tag..].find('>') {
                let body_start = after_tag + gt_rel + 1;
                if let Some(close_rel) = chunk[body_start..].find(&close) {
                    let body = &chunk[body_start..body_start + close_rel];
                    if title.is_empty() || body.contains(escaped_title) || body.contains(title) {
                        return true;
                    }
                    cursor = body_start + close_rel + close.len();
                    continue;
                }
            }
        }
        cursor = after_tag;
    }
    false
}

fn parse_markdown_chunks(output: &ToolOutput) -> Option<Arc<MarkdownChunksData>> {
    let raw_headings: Vec<(u8, String)> = output
        .structured
        .as_ref()
        .and_then(|v| v.get("headings"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let pair = item.as_array()?;
                    let depth = pair.first()?.as_u64()? as u8;
                    let title = pair.get(1)?.as_str()?.to_owned();
                    Some((depth, title))
                })
                .collect()
        })
        .unwrap_or_default();

    let is_large = output.text.len() > MD_LARGE_DOC_THRESHOLD;
    if !is_large && raw_headings.is_empty() {
        return None;
    }

    let chunks = split_html_chunks(&output.text);

    // Map each heading to the chunk that actually renders its `<h{depth}>...</h{depth}>` element
    // (avoiding false positives inside a leading `<nav>` TOC list in chunk 0).
    let mut headings = Vec::with_capacity(raw_headings.len());
    let mut search_chunk = 0usize;
    for (depth, title) in raw_headings {
        let escaped_title = escape_html_text(&title);
        let mut matched_chunk = search_chunk.min(chunks.len().saturating_sub(1));
        let mut found = false;
        for (idx, chunk) in chunks.iter().enumerate().skip(search_chunk) {
            if chunk_contains_heading(chunk.as_ref(), depth, &title, &escaped_title) {
                matched_chunk = idx;
                found = true;
                break;
            }
        }
        if !found {
            let tag_prefix = format!("<h{depth}");
            for (idx, chunk) in chunks.iter().enumerate().skip(search_chunk) {
                if chunk.contains(&tag_prefix) {
                    matched_chunk = idx;
                    found = true;
                    break;
                }
            }
        }
        if found {
            search_chunk = matched_chunk;
        }
        headings.push((depth, title, matched_chunk));
    }

    Some(Arc::new(MarkdownChunksData {
        headings,
        chunks,
        total_bytes: output.text.len(),
    }))
}

fn render_archive_tree(
    data: &Arc<ArchiveTreeData>,
    collapsed_dirs: &HashSet<String>,
    selected_extract_paths: &HashSet<String>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let ws = cx.weak_entity();
    let visible: Arc<Vec<ArchiveEntryRow>> = Arc::new(
        data.entries
            .iter()
            .filter(|row| !has_collapsed_ancestor(&row.path, collapsed_dirs))
            .cloned()
            .collect(),
    );
    let collapsed_snapshot = Arc::new(collapsed_dirs.clone());
    let selected_snapshot = Arc::new(selected_extract_paths.clone());

    let entry_count = data.entries.len();
    let total_size = format_bytes_u64(data.total_bytes);
    let selected_count = selected_extract_paths.len();
    let format_badge = data.format.to_ascii_uppercase();

    let rows_for_list = Arc::clone(&visible);
    let collapsed_for_list = Arc::clone(&collapsed_snapshot);
    let selected_for_list = Arc::clone(&selected_snapshot);
    let theme_for_list = theme.clone();

    let list = uniform_list("archive-tree-list", visible.len(), move |range, _, _| {
        range
            .map(|idx| {
                let row = &rows_for_list[idx];
                let indent = (row.depth.min(20) * 14) as f32;
                let ws_click = ws.clone();
                let path_for_click = row.path.clone();

                if row.is_dir {
                    let is_collapsed = collapsed_for_list.contains(&row.path);
                    let marker = if is_collapsed { "▸" } else { "▾" };
                    h_flex()
                        .id(("archive-dir-row", idx))
                        .h(px(28.0))
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .pl(px(12.0 + indent))
                        .cursor_pointer()
                        .hover(|h| h.bg(theme_for_list.list_hover))
                        .on_click(move |_, _, cx| {
                            let p = path_for_click.clone();
                            let _ = ws_click.update(cx, |ws, cx| {
                                ws.toggle_preview_dir(p, cx);
                            });
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme_for_list.muted_foreground)
                                .child(marker),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme_for_list.foreground)
                                .child(format!("{}/", row.name)),
                        )
                        .into_any_element()
                } else {
                    let is_selected = selected_for_list.contains(&row.path);
                    let check_label = if is_selected { "☑" } else { "☐" };
                    h_flex()
                        .id(("archive-file-row", idx))
                        .h(px(28.0))
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .pl(px(12.0 + indent))
                        .cursor_pointer()
                        .when(is_selected, |el| el.bg(theme_for_list.list_active))
                        .hover(|h| h.bg(theme_for_list.list_hover))
                        .on_click(move |_, window, cx| {
                            let p = path_for_click.clone();
                            let _ = ws_click.update(cx, |ws, cx| {
                                ws.toggle_archive_extract_path(p, window, cx);
                            });
                        })
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if is_selected {
                                            theme_for_list.primary
                                        } else {
                                            theme_for_list.muted_foreground
                                        })
                                        .child(check_label),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme_for_list.foreground)
                                        .child(row.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(theme_for_list.muted_foreground)
                                .child(format_bytes_u64(row.size)),
                        )
                        .into_any_element()
                }
            })
            .collect::<Vec<_>>()
    });

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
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
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(theme.primary)
                                .text_color(theme.primary_foreground)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format_badge),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(format!("{entry_count} entries · {total_size}")),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if selected_count > 0 {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        })
                        .child(format!(
                            "{}: {selected_count}",
                            locale.ui("preview_extract_selected")
                        )),
                ),
        )
        .child(div().flex_1().min_h_0().w_full().child(list.size_full()))
        .into_any_element()
}

fn change_badge_style(change: &str) -> (&'static str, Hsla) {
    match change {
        "added" => ("+", hsla(142.0 / 360.0, 0.70, 0.42, 1.0)),
        "removed" => ("-", hsla(0.0, 0.72, 0.52, 1.0)),
        "type_changed" => ("T", hsla(262.0 / 360.0, 0.70, 0.58, 1.0)),
        _ => ("~", hsla(38.0 / 360.0, 0.90, 0.48, 1.0)),
    }
}

fn render_directory_diff_tree(
    data: &Arc<DirectoryDiffData>,
    collapsed_dirs: &HashSet<String>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let ws = cx.weak_entity();
    let visible: Arc<Vec<DirectoryChangeRow>> = Arc::new(
        data.changes
            .iter()
            .filter(|row| !has_collapsed_ancestor(&row.path, collapsed_dirs))
            .cloned()
            .collect(),
    );
    let collapsed_snapshot = Arc::new(collapsed_dirs.clone());
    let rows_for_list = Arc::clone(&visible);
    let collapsed_for_list = Arc::clone(&collapsed_snapshot);
    let theme_for_list = theme.clone();

    let list = uniform_list("dir-diff-tree-list", visible.len(), move |range, _, _| {
        range
            .map(|idx| {
                let row = &rows_for_list[idx];
                let indent = (row.depth.min(20) * 14) as f32;
                let ws_click = ws.clone();
                let path_for_click = row.path.clone();

                if row.is_dir {
                    let is_collapsed = collapsed_for_list.contains(&row.path);
                    let marker = if is_collapsed { "▸" } else { "▾" };
                    let badge = if row.change.is_empty() {
                        None
                    } else {
                        Some(change_badge_style(&row.change))
                    };
                    h_flex()
                        .id(("dir-diff-dir-row", idx))
                        .h(px(28.0))
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .pl(px(12.0 + indent))
                        .cursor_pointer()
                        .hover(|h| h.bg(theme_for_list.list_hover))
                        .on_click(move |_, _, cx| {
                            let p = path_for_click.clone();
                            let _ = ws_click.update(cx, |ws, cx| {
                                ws.toggle_preview_dir(p, cx);
                            });
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme_for_list.muted_foreground)
                                .child(marker),
                        )
                        .when_some(badge, |el, (sym, color)| {
                            el.child(
                                div()
                                    .w(px(18.0))
                                    .text_center()
                                    .rounded(px(4.0))
                                    .bg(with_alpha(color, 0.18))
                                    .text_color(color)
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .child(sym),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme_for_list.foreground)
                                .child(format!("{}/", row.name)),
                        )
                        .into_any_element()
                } else {
                    let (sym, color) = change_badge_style(&row.change);
                    h_flex()
                        .id(("dir-diff-file-row", idx))
                        .h(px(28.0))
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .pl(px(12.0 + indent))
                        .hover(|h| h.bg(theme_for_list.list_hover))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .text_center()
                                        .rounded(px(4.0))
                                        .bg(with_alpha(color, 0.18))
                                        .text_color(color)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child(sym),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme_for_list.foreground)
                                        .child(row.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(color)
                                .child(row.change.clone()),
                        )
                        .into_any_element()
                }
            })
            .collect::<Vec<_>>()
    });

    let (_, add_color) = change_badge_style("added");
    let (_, rem_color) = change_badge_style("removed");
    let (_, mod_color) = change_badge_style("modified");
    let (_, type_color) = change_badge_style("type_changed");

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(stat_pill(format!("+{}", data.added), add_color))
                .child(stat_pill(format!("-{}", data.removed), rem_color))
                .child(stat_pill(format!("~{}", data.modified), mod_color))
                .when(data.type_changed > 0, |el| {
                    el.child(stat_pill(format!("T {}", data.type_changed), type_color))
                }),
        )
        .child(div().flex_1().min_h_0().w_full().child(list.size_full()))
        .into_any_element()
}

fn stat_pill(label: String, color: Hsla) -> impl IntoElement {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .bg(with_alpha(color, 0.18))
        .text_color(color)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn render_duplicate_groups(
    data: &Arc<DuplicateGroupsData>,
    collapsed_dirs: &HashSet<String>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let total_reclaimable = format_bytes_u64(data.reclaimable_bytes);
    let group_count = data.groups.len();

    let mut groups_col = v_flex()
        .id("duplicate-groups-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .p_3()
        .gap_2();

    for (idx, group) in data.groups.iter().enumerate() {
        let group_key = format!("dup-group-{idx}");
        let is_collapsed = collapsed_dirs.contains(&group_key);
        let marker = if is_collapsed { "▸" } else { "▾" };
        let file_size = format_bytes_u64(group.size);
        let group_saved = format_bytes_u64(group.reclaimable_bytes);
        let file_count = group.files.len();

        let key_for_click = group_key.clone();
        let mut card = v_flex()
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .overflow_hidden()
            .child(
                h_flex()
                    .id(("dup-group-header", idx))
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .hover(|h| h.bg(theme.list_hover))
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        ws.toggle_preview_dir(key_for_click.clone(), cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(marker),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(format!(
                                        "Group #{} · {file_count} files ({file_size} each)",
                                        idx + 1
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.primary)
                            .child(format!("Save {group_saved}")),
                    ),
            );

        if !is_collapsed {
            let mut list_body = v_flex()
                .w_full()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.background)
                .py_1();
            for file_path in &group.files {
                list_body = list_body.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(file_path.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(file_size.clone()),
                        ),
                );
            }
            card = card.child(list_body);
        }

        groups_col = groups_col.child(card);
    }

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(format!("{group_count} duplicate groups")),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(with_alpha(theme.primary, 0.16))
                        .text_color(theme.primary)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Reclaimable: {total_reclaimable}")),
                ),
        )
        .child(groups_col)
        .into_any_element()
}

fn render_pdf_pages(
    data: &Arc<PdfPagesData>,
    active_pdf_page: usize,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let total = data.pages.len();
    let active_idx = active_pdf_page.min(total.saturating_sub(1));
    let Some(slide) = data.pages.get(active_idx) else {
        return div().into_any_element();
    };

    let prev_target = active_idx.saturating_sub(1);
    let next_target = (active_idx + 1).min(total.saturating_sub(1));

    // Up to 12 nearby page jump buttons centered around `active_idx`.
    let window_size = 12usize;
    let half = window_size / 2;
    let start_page = if total <= window_size || active_idx <= half {
        0
    } else if active_idx + (window_size - half) >= total {
        total - window_size
    } else {
        active_idx - half
    };
    let end_page = (start_page + window_size).min(total);

    let mut page_strip = h_flex().items_center().gap_1().flex_wrap();
    for page_idx in start_page..end_page {
        let is_current = page_idx == active_idx;
        let btn = Button::new(("pdf-page-jump", page_idx))
            .xsmall()
            .label(format!("{}", page_idx + 1))
            .on_click(cx.listener(move |ws, _, _, cx| {
                ws.set_active_pdf_page(page_idx, cx);
            }));
        let btn = if is_current {
            btn.primary()
        } else {
            btn.ghost()
        };
        page_strip = page_strip.child(btn);
    }

    let (nat_w, nat_h) = (slide.width_px as f32, slide.height_px as f32);
    let fit_scale = (560.0 / nat_w).min(460.0 / nat_h).min(1.0);
    let fit_w = (nat_w * fit_scale).max(64.0);
    let fit_h = (nat_h * fit_scale).max(64.0);

    let meta_text = format!(
        "{} · {} × {} · {} DPI · {}",
        slide.label,
        slide.width_px,
        slide.height_px,
        data.dpi,
        format_bytes(slide.byte_len)
    );

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            v_flex()
                .w_full()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("pdf-prev-page")
                                        .xsmall()
                                        .ghost()
                                        .disabled(active_idx == 0)
                                        .label(locale.ui("preview_prev_page"))
                                        .on_click(cx.listener(move |ws, _, _, cx| {
                                            ws.set_active_pdf_page(prev_target, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(format!("{} / {total}", active_idx + 1)),
                                )
                                .child(
                                    Button::new("pdf-next-page")
                                        .xsmall()
                                        .ghost()
                                        .disabled(active_idx + 1 >= total)
                                        .label(locale.ui("preview_next_page"))
                                        .on_click(cx.listener(move |ws, _, _, cx| {
                                            ws.set_active_pdf_page(next_target, cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(meta_text),
                                )
                                .when(data.truncated, |el| {
                                    el.child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(4.0))
                                            .bg(hsla(38.0 / 360.0, 0.90, 0.48, 0.2))
                                            .text_color(hsla(38.0 / 360.0, 0.90, 0.48, 1.0))
                                            .text_xs()
                                            .child(format!("Truncated ({total} pages)")),
                                    )
                                }),
                        ),
                )
                .when(total > 1, |el| el.child(page_strip)),
        )
        .child(
            v_flex()
                .id("pdf-page-viewer-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .p_3()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(gpui_kit::white())
                        .shadow_sm()
                        .child(
                            img(slide.render_image.clone())
                                .w(px(fit_w))
                                .h(px(fit_h))
                                .object_fit(ObjectFit::Contain),
                        ),
                ),
        )
        .into_any_element()
}

fn render_markdown_chunks(
    data: &Arc<MarkdownChunksData>,
    active_md_chunk: usize,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let total_chunks = data.chunks.len();
    let active_idx = active_md_chunk.min(total_chunks.saturating_sub(1));
    let Some(chunk_html) = data.chunks.get(active_idx) else {
        return div().into_any_element();
    };

    let prev_chunk = active_idx.saturating_sub(1);
    let next_chunk = (active_idx + 1).min(total_chunks.saturating_sub(1));

    let toc_sidebar = if data.headings.is_empty() {
        None
    } else {
        let mut toc_list = v_flex()
            .id("md-toc-sidebar-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_0p5();

        for (idx, (depth, title, chunk_idx)) in data.headings.iter().enumerate() {
            let is_active = *chunk_idx == active_idx;
            let indent = (depth.saturating_sub(1).min(5) as f32) * 10.0;
            let target_chunk = *chunk_idx;
            toc_list = toc_list.child(
                div()
                    .id(("md-toc-item", idx))
                    .w_full()
                    .px_2()
                    .py_1()
                    .pl(px(8.0 + indent))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .truncate()
                    .text_xs()
                    .when(is_active, |el| {
                        el.bg(theme.list_active)
                            .text_color(theme.foreground)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!is_active, |el| {
                        el.text_color(theme.muted_foreground)
                            .hover(|h| h.bg(theme.list_hover).text_color(theme.foreground))
                    })
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        ws.set_active_md_chunk(target_chunk, cx);
                    }))
                    .child(title.clone()),
            );
        }

        Some(
            v_flex()
                .w(px(210.0))
                .flex_shrink_0()
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(locale.ui("preview_toc")),
                )
                .child(toc_list),
        )
    };

    let right_pane = v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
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
                            Button::new("md-prev-chunk")
                                .xsmall()
                                .ghost()
                                .disabled(active_idx == 0)
                                .label(locale.ui("preview_prev_page"))
                                .on_click(cx.listener(move |ws, _, _, cx| {
                                    ws.set_active_md_chunk(prev_chunk, cx);
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(format!("{} / {total_chunks}", active_idx + 1)),
                        )
                        .child(
                            Button::new("md-next-chunk")
                                .xsmall()
                                .ghost()
                                .disabled(active_idx + 1 >= total_chunks)
                                .label(locale.ui("preview_next_page"))
                                .on_click(cx.listener(move |ws, _, _, cx| {
                                    ws.set_active_md_chunk(next_chunk, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format_bytes(data.total_bytes)),
                ),
        )
        .child(
            v_flex()
                .id("md-chunk-html-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .p_5()
                .child(
                    TextView::html(
                        SharedString::from(format!("md-chunk-doc-{active_idx}")),
                        chunk_html.clone(),
                    )
                    .selectable(true)
                    .w_full(),
                ),
        );

    h_flex()
        .size_full()
        .overflow_hidden()
        .bg(theme.background)
        .when_some(toc_sidebar, |row, toc| row.child(toc))
        .child(right_pane)
        .into_any_element()
}
