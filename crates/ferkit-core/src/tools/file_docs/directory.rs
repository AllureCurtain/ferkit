use super::files::{inline, invalid, report, LIMIT};
use crate::{BinarySource, CancellationToken, ToolInput, ToolOutput, ToolResult};
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Tree = BTreeMap<String, Entry>;
enum Entry {
    Directory,
    Link(PathBuf),
    Inline(Vec<u8>),
    File {
        path: PathBuf,
        size: u64,
        modified: SystemTime,
    },
}
impl Entry {
    fn kind(&self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::Link(_) => "symlink",
            _ => "file",
        }
    }
    fn size(&self) -> u64 {
        match self {
            Self::Inline(data) => data.len() as u64,
            Self::File { size, .. } => *size,
            _ => 0,
        }
    }
    fn check(&self) -> ToolResult<()> {
        if let Self::File {
            path,
            size,
            modified,
        } = self
        {
            let meta = fs::symlink_metadata(path).map_err(invalid)?;
            if !meta.is_file()
                || meta.len() != *size
                || meta.modified().map_err(invalid)? != *modified
            {
                return Err(invalid(format!(
                    "File changed during scan: {}",
                    path.display()
                )));
            }
        }
        Ok(())
    }
    fn reader(&self) -> ToolResult<Box<dyn Read + '_>> {
        self.check()?;
        match self {
            Self::Inline(data) => Ok(Box::new(data.as_slice())),
            Self::File { path, .. } => Ok(Box::new(BufReader::new(
                fs::File::open(path).map_err(invalid)?,
            ))),
            _ => Err(invalid("Expected a regular file")),
        }
    }
    fn prefix_hash(&self, c: &CancellationToken) -> ToolResult<blake3::Hash> {
        let mut reader = self.reader()?;
        let mut hash = blake3::Hasher::new();
        let mut buf = [0u8; 16 * 1024];
        let mut remaining = buf.len();
        while remaining > 0 {
            c.check()?;
            let n = reader.read(&mut buf[..remaining]).map_err(invalid)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            remaining -= n;
        }
        self.check()?;
        Ok(hash.finalize())
    }
    fn hash(&self, c: &CancellationToken) -> ToolResult<blake3::Hash> {
        let mut reader = self.reader()?;
        let mut hash = blake3::Hasher::new();
        let mut buf = [0; 65536];
        loop {
            c.check()?;
            let n = reader.read(&mut buf).map_err(invalid)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        self.check()?;
        Ok(hash.finalize())
    }
    fn same(&self, other: &Entry, c: &CancellationToken) -> ToolResult<bool> {
        match (self, other) {
            (Self::Link(a), Self::Link(b)) => return Ok(a == b),
            (Self::Directory, Self::Directory) => return Ok(true),
            _ if self.size() != other.size() => return Ok(false),
            _ => {}
        }
        let mut a = self.reader()?;
        let mut b = other.reader()?;
        let mut left = [0; 32768];
        let mut right = [0; 32768];
        let mut remaining = self.size();
        let mut equal = true;
        while remaining > 0 {
            c.check()?;
            let n = remaining.min(left.len() as u64) as usize;
            a.read_exact(&mut left[..n]).map_err(invalid)?;
            b.read_exact(&mut right[..n]).map_err(invalid)?;
            if left[..n] != right[..n] {
                equal = false;
                break;
            }
            remaining -= n as u64;
        }
        self.check()?;
        other.check()?;
        Ok(equal)
    }
}
fn scan(root: &Path, c: &CancellationToken) -> ToolResult<Tree> {
    if !root.is_dir() {
        let mut file = BufReader::new(fs::File::open(root).map_err(invalid)?);
        let mut raw = Vec::new();
        let mut buf = [0u8; 65536];
        loop {
            c.check()?;
            let n = file.read(&mut buf).map_err(invalid)?;
            if n == 0 {
                break;
            }
            if raw.len().saturating_add(n) > LIMIT {
                return Err(invalid("Input exceeds 128 MiB"));
            }
            raw.extend_from_slice(&buf[..n]);
        }
        return manifest(&raw, c);
    }
    let mut result = Tree::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        c.check()?;
        for item in fs::read_dir(&dir).map_err(|e| invalid(format!("{}: {e}", dir.display())))? {
            c.check()?;
            if result.len() >= 500_000 {
                return Err(invalid("Directory entry limit exceeded"));
            }
            let path = item.map_err(invalid)?.path();
            let relative = path
                .strip_prefix(root)
                .map_err(invalid)?
                .to_str()
                .ok_or_else(|| invalid("Expected UTF-8 path"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let meta = fs::symlink_metadata(&path).map_err(invalid)?;
            let entry = if meta.is_dir() {
                pending.push(path);
                Entry::Directory
            } else if meta.is_symlink() {
                Entry::Link(fs::read_link(path).map_err(invalid)?)
            } else if meta.is_file() {
                Entry::File {
                    path,
                    size: meta.len(),
                    modified: meta.modified().map_err(invalid)?,
                }
            } else {
                continue;
            };
            result.insert(relative, entry);
        }
    }
    Ok(result)
}
#[derive(Deserialize)]
struct Manifest {
    entries: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    path: String,
    kind: Option<String>,
    size: Option<u64>,
    data: Option<String>,
    target: Option<PathBuf>,
}
fn manifest(raw: &[u8], c: &CancellationToken) -> ToolResult<Tree> {
    let m: Manifest = serde_json::from_slice(raw).map_err(invalid)?;
    if m.entries.len() > 500_000 {
        return Err(invalid("Directory entry limit exceeded"));
    }
    let mut result = Tree::new();
    let mut total_bytes: usize = 0;
    for item in m.entries {
        c.check()?;
        let path = super::archive::safe_path(&item.path)?;
        let entry = match item.kind.as_deref().unwrap_or("file") {
            "dir" | "directory" => Entry::Directory,
            "symlink" => Entry::Link(item.target.ok_or_else(|| invalid("Missing link target"))?),
            "file" => {
                let data = inline(
                    item.data
                        .as_deref()
                        .ok_or_else(|| invalid(format!("Missing data for {path}")))?,
                )?;
                if item.size.is_some_and(|n| n != data.len() as u64) {
                    return Err(invalid(format!("Size mismatch: {path}")));
                }
                total_bytes = total_bytes.saturating_add(data.len());
                if total_bytes > LIMIT {
                    return Err(invalid("Manifest decoded size exceeds 128 MiB"));
                }
                Entry::Inline(data)
            }
            _ => return Err(invalid("Invalid entry kind")),
        };
        if result.insert(path, entry).is_some() {
            return Err(invalid("Duplicate manifest path"));
        }
    }
    Ok(result)
}
fn source(source: &BinarySource, c: &CancellationToken) -> ToolResult<Tree> {
    match source {
        BinarySource::File(path) => scan(path, c),
        BinarySource::Bytes(bytes) => manifest(bytes, c),
    }
}
pub(super) fn diff(input: &ToolInput, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let (left, right) = if let ToolInput::BinaryPair { left, right } = input {
        (source(left, c)?, source(right, c)?)
    } else {
        let (l, r) = input
            .try_borrow_pair()?
            .ok_or_else(|| invalid("Expected two directory manifests"))?;
        (manifest(l.as_bytes(), c)?, manifest(r.as_bytes(), c)?)
    };
    let mut changes = Vec::new();
    for path in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        c.check()?;
        let kind = match (left.get(path), right.get(path)) {
            (None, Some(_)) => "added",
            (Some(_), None) => "removed",
            (Some(a), Some(b)) if a.kind() != b.kind() => "type_changed",
            (Some(a), Some(b)) if !a.same(b, c)? => "modified",
            _ => continue,
        };
        changes.push(json!({"path":path,"change":kind}));
    }
    report(json!({"change_count":changes.len(),"changes":changes}))
}
pub(super) fn duplicates(input: &ToolInput, c: &CancellationToken) -> ToolResult<ToolOutput> {
    let tree = match input {
        ToolInput::File(path) | ToolInput::Directory(path) => scan(path, c)?,
        _ => manifest(input.try_borrow_text()?.as_bytes(), c)?,
    };
    let mut sizes = BTreeMap::<u64, Vec<&String>>::new();
    for (path, entry) in &tree {
        if entry.kind() == "file" {
            sizes.entry(entry.size()).or_default().push(path);
        }
    }
    let mut groups = Vec::new();
    let mut recover = 0u64;
    for (size, names) in sizes.into_iter().filter(|(_, v)| v.len() > 1) {
        let mut prefix_buckets = BTreeMap::<[u8; 32], Vec<&String>>::new();
        for name in names {
            c.check()?;
            let h = *tree[name].prefix_hash(c)?.as_bytes();
            prefix_buckets.entry(h).or_default().push(name);
        }
        let mut hashes = BTreeMap::<[u8; 32], Vec<Vec<&String>>>::new();
        for bucket in prefix_buckets.into_values().filter(|v| v.len() > 1) {
            for name in bucket {
                c.check()?;
                let entry = &tree[name];
                let candidates = hashes.entry(*entry.hash(c)?.as_bytes()).or_default();
                let mut matched = false;
                for group in candidates.iter_mut() {
                    if entry.same(&tree[group[0]], c)? {
                        let mut alias = false;
                        if let Entry::File { path, .. } = entry {
                            for other in group.iter() {
                                c.check()?;
                                if let Entry::File { path: p, .. } = &tree[*other] {
                                    if same_file::is_same_file(path, p).map_err(invalid)? {
                                        alias = true;
                                        break;
                                    }
                                }
                            }
                        }
                        if !alias {
                            group.push(name);
                        }
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    candidates.push(vec![name]);
                }
            }
        }
        for files in hashes.into_values().flatten().filter(|g| g.len() > 1) {
            let saved = size * (files.len() - 1) as u64;
            recover += saved;
            groups.push(json!({"files":files,"size":size,"reclaimable_bytes":saved}));
        }
    }
    report(json!({"group_count":groups.len(),"groups":groups,"reclaimable_bytes":recover}))
}
