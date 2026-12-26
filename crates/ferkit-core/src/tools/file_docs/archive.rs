use super::files::{invalid, report, Bundle, LIMIT, MAX_ENTRIES};
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use file_format::FileFormat;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::path::Path;

pub(super) fn identify(data: &[u8], input: &ToolInput, o: &ToolOptions) -> ToolResult<ToolOutput> {
    let f = FileFormat::from_bytes(data);
    let name = o.get_str("filename", "");
    let path = match input {
        ToolInput::File(p) if name.is_empty() => p.as_path(),
        _ => Path::new(name),
    };
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let matches = extension.as_deref().map(|e| {
        e == f.extension()
            || matches!(
                (f.media_type(), e),
                ("image/jpeg", "jpeg" | "jpg")
                    | ("image/tiff", "tif" | "tiff")
                    | ("application/gzip", "tgz")
                    | ("application/zstd", "zst" | "tzst")
            )
    });
    report(
        json!({"format":f.name(),"mime":f.media_type(),"extension":f.extension(),"given_extension":extension,"extension_matches":matches,"byte_length":data.len()}),
    )
}

pub(super) fn safe_path(raw: &str) -> ToolResult<String> {
    let path = raw.replace('\\', "/");
    let path = path.trim_start_matches("./").trim_end_matches('/');
    if path.is_empty()
        || path.contains([':', '\0'])
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(invalid(format!("Invalid relative path: {raw}")));
    }
    Ok(path.to_owned())
}

pub(super) fn inspect(
    data: &[u8],
    o: &ToolOptions,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let mut wanted: BTreeSet<String> =
        serde_json::from_str(o.get_str("extract", "[]")).map_err(invalid)?;
    let extract = !wanted.is_empty();
    let mut bundle = Bundle::new();
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let mut visit = |raw: &str, dir: bool, size: u64, reader: &mut dyn Read| -> ToolResult<()> {
        c.check()?;
        if entries.len() >= MAX_ENTRIES || size > (LIMIT - total) as u64 {
            return Err(invalid("Archive exceeds 10000 entries or 128 MiB"));
        }
        let name = safe_path(raw)?;
        if !seen.insert(name.clone()) {
            return Err(invalid(format!("Duplicate archive entry: {name}")));
        }
        let selected = !dir && wanted.remove(&name);
        let mut bytes = Vec::new();
        let mut buf = [0; 32768];
        let mut length = 0;
        loop {
            c.check()?;
            let n = reader
                .read(&mut buf)
                .map_err(|e| invalid(format!("{name}: {e}")))?;
            if n == 0 {
                break;
            }
            total += n;
            length += n as u64;
            if total > LIMIT || length > size {
                return Err(invalid(format!("Excess data in {name}")));
            }
            if selected {
                bytes.extend_from_slice(&buf[..n]);
            }
        }
        if length != size {
            return Err(invalid(format!("Truncated entry: {name}")));
        }
        if selected {
            bundle.add(&name, FileFormat::from_bytes(&bytes).media_type(), &bytes)?;
        }
        entries.push(json!({"path":name,"size":size,"directory":dir}));
        Ok(())
    };
    let format = if data.starts_with(b"PK") {
        let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(invalid)?;
        if archive.len() > MAX_ENTRIES {
            return Err(invalid("Too many ZIP entries"));
        }
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(invalid)?;
            if entry.is_symlink() {
                return Err(invalid("Archive links are unsupported"));
            }
            let name = entry.name().map_err(invalid)?.into_owned();
            visit(&name, entry.is_dir(), entry.size(), &mut entry)?;
        }
        "zip"
    } else {
        let gzip = data.starts_with(&[31, 139]);
        let zstd = data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]);
        let reader: Box<dyn Read + '_> = if gzip {
            Box::new(flate2::read::MultiGzDecoder::new(data))
        } else if zstd {
            Box::new(zstd::stream::read::Decoder::new(data).map_err(invalid)?)
        } else {
            Box::new(data)
        };
        let bound = LIMIT as u64 + 16 * 1024 * 1024;
        let mut archive = tar::Archive::new(reader.take(bound));
        let mut count = 0;
        for entry in archive.entries().map_err(invalid)? {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(invalid("Too many TAR entries"));
            }
            let mut entry = entry.map_err(invalid)?;
            let kind = entry.header().entry_type();
            if !(kind.is_file() || kind.is_dir()) {
                return Err(invalid("Only regular files and directories are supported"));
            }
            let name = entry
                .path()
                .map_err(invalid)?
                .to_str()
                .ok_or_else(|| invalid("Expected UTF-8 path"))?
                .to_owned();
            if kind.is_dir() && matches!(name.as_str(), "." | "./") {
                continue;
            }
            visit(&name, kind.is_dir(), entry.size(), &mut entry)?;
        }
        let mut rest = archive.into_inner();
        let mut buf = [0; 32768];
        while rest.read(&mut buf).map_err(invalid)? > 0 {
            c.check()?;
        }
        if rest.limit() == 0 || (count == 0 && (data.len() < 1024 || data.iter().any(|&b| b != 0)))
        {
            return Err(invalid("Invalid or oversized TAR archive"));
        }
        if gzip {
            "tar.gz"
        } else if zstd {
            "tar.zst"
        } else {
            "tar"
        }
    };
    if !wanted.is_empty() {
        return Err(invalid(format!("Files not found: {wanted:?}")));
    }
    let data = json!({"format":format,"entry_count":entries.len(),"entries":entries,"uncompressed_bytes":total});
    if extract {
        bundle.finish(data)
    } else {
        report(data)
    }
}
