use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::io::optional_string_arg_opt;

/// `--allow-write-dir` (atomic write) roots.
#[derive(Debug, Clone, Default)]
pub struct PathSandbox {
    read_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
}

impl PathSandbox {
    /// Canonicalizes and validates all configured read and write directories up front.
    pub fn from_dirs(allow_dirs: &[PathBuf], allow_write_dirs: &[PathBuf]) -> Result<Self> {
        let mut read_roots = Vec::with_capacity(allow_dirs.len());
        for dir in allow_dirs {
            let canonical = fs::canonicalize(dir).with_context(|| {
                format!(
                    "--allow-dir `{}` does not exist or cannot be canonicalized",
                    dir.display()
                )
            })?;
            if !canonical.is_dir() {
                anyhow::bail!("--allow-dir `{}` is not a directory", dir.display());
            }
            if !read_roots.contains(&canonical) {
                read_roots.push(canonical);
            }
        }

        let mut write_roots = Vec::with_capacity(allow_write_dirs.len());
        for dir in allow_write_dirs {
            let canonical = fs::canonicalize(dir).with_context(|| {
                format!(
                    "--allow-write-dir `{}` does not exist or cannot be canonicalized",
                    dir.display()
                )
            })?;
            if !canonical.is_dir() {
                anyhow::bail!("--allow-write-dir `{}` is not a directory", dir.display());
            }
            if !write_roots.contains(&canonical) {
                write_roots.push(canonical);
            }
        }

        Ok(Self {
            read_roots,
            write_roots,
        })
    }

    pub fn has_read_access(&self) -> bool {
        !self.read_roots.is_empty()
    }

    pub fn has_write_access(&self) -> bool {
        !self.write_roots.is_empty()
    }

    /// Resolves a read path, following symlinks and verifying the canonical target resides
    /// inside at least one configured `--allow-dir` root.
    pub fn resolve_read_path(&self, raw: &str) -> Result<PathBuf, String> {
        if self.read_roots.is_empty() {
            return Err(
                "Local file read access is disabled (start server with --allow-dir)".to_owned(),
            );
        }
        validate_raw_path(raw)?;
        let canonical = fs::canonicalize(Path::new(raw))
            .map_err(|err| format!("Read path `{raw}` cannot be resolved: {err}"))?;
        if self
            .read_roots
            .iter()
            .any(|root| canonical.starts_with(root))
        {
            Ok(canonical)
        } else {
            Err(format!(
                "Read path `{raw}` escapes allowed --allow-dir roots"
            ))
        }
    }

    /// Resolves a write path, verifying its canonical parent resides inside a configured
    /// `--allow-write-dir` root and rejecting any symlink target escaping the root.
    pub fn resolve_write_path(&self, raw: &str) -> Result<PathBuf, String> {
        if self.write_roots.is_empty() {
            return Err(
                "Local file write access is disabled (start server with --allow-write-dir)"
                    .to_owned(),
            );
        }
        validate_raw_path(raw)?;
        let candidate = Path::new(raw);
        let file_name = candidate
            .file_name()
            .ok_or_else(|| format!("Write path `{raw}` must specify a file name"))?;
        if file_name == "." || file_name == ".." {
            return Err(format!("Write path `{raw}` must specify a valid file name"));
        }

        let parent = match candidate.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let canonical_parent = fs::canonicalize(parent).map_err(|err| {
            format!("Write parent directory for `{raw}` cannot be resolved: {err}")
        })?;
        if !canonical_parent.is_dir() {
            return Err(format!("Write parent path for `{raw}` is not a directory"));
        }
        if !self
            .write_roots
            .iter()
            .any(|root| canonical_parent.starts_with(root))
        {
            return Err(format!(
                "Write path `{raw}` escapes allowed --allow-write-dir roots"
            ));
        }

        let target = canonical_parent.join(file_name);
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                match fs::canonicalize(&target) {
                    Ok(resolved)
                        if self
                            .write_roots
                            .iter()
                            .any(|root| resolved.starts_with(root)) => {}
                    _ => {
                        return Err(format!(
                            "Write path `{raw}` is a symlink escaping allowed --allow-write-dir roots"
                        ));
                    }
                }
            } else if meta.is_dir() {
                return Err(format!(
                    "Write path `{raw}` points to an existing directory"
                ));
            }
        }

        Ok(target)
    }
}

fn validate_raw_path(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Invalid params: path must not be empty".to_owned());
    }
    if raw.contains('\0') {
        return Err("Invalid params: path must not contain NUL bytes".to_owned());
    }
    Ok(())
}

pub(super) fn write_atomic_with_summary(
    target: &Path,
    bytes: &[u8],
    mime_type: &str,
) -> Result<Value, String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Target output path has no parent directory".to_owned())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|err| {
        format!(
            "Failed to create temporary output file in `{}`: {err}",
            parent.display()
        )
    })?;
    tmp.write_all(bytes)
        .map_err(|err| format!("Failed to write output bytes: {err}"))?;
    tmp.flush()
        .map_err(|err| format!("Failed to flush output bytes: {err}"))?;
    tmp.persist(target).map_err(|err| {
        format!(
            "Failed to atomically persist output file `{}`: {}",
            target.display(),
            err.error
        )
    })?;

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut sha256, "{b:02x}");
    }

    Ok(json!({
        "written_to": target.display().to_string(),
        "byte_len": bytes.len(),
        "mime_type": mime_type,
        "sha256": sha256,
    }))
}

pub(super) fn resolve_optional_output_path(
    args: &Map<String, Value>,
    sandbox: &PathSandbox,
) -> Result<Option<PathBuf>, String> {
    match optional_string_arg_opt(args, "output_path")? {
        None => Ok(None),
        Some(raw) => sandbox.resolve_write_path(raw).map(Some),
    }
}
