//! Offline Reversible Privacy Airlock CLI commands (`ferkit airlock seal|unseal|inspect|purge`).
//!
//! Stores per-session encrypted vaults (`<session_id>.vault` + optional `<session_id>.key`) under
//! the local airlock directory using AES-256-GCM and `0o600` / `0o700` Unix permissions.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ferkit_core::{AirlockOptions, AirlockVault, CancellationToken};
use serde_json::json;
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

/// Environment variable overriding the default local Airlock vault directory.
pub const AIRLOCK_DIR_ENV: &str = "FERKIT_AIRLOCK_DIR";

/// Returns the local directory used to store encrypted Airlock session vaults.
///
/// Honors `FERKIT_AIRLOCK_DIR` when set and non-empty; otherwise falls back to
/// `<data_local_dir>/ferkit/airlock`.
pub fn default_airlock_dir() -> PathBuf {
    if let Some(raw) = std::env::var_os(AIRLOCK_DIR_ENV) {
        if !raw.is_empty() {
            return PathBuf::from(raw);
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ferkit")
        .join("airlock")
}

/// Validates that a session ID is safe for filesystem paths: ASCII `[A-Za-z0-9_-]`, length `1..=64`.
pub fn validate_session_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 {
        anyhow::bail!(
            "invalid airlock session ID `{id}`: length must be between 1 and 64 characters"
        );
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        anyhow::bail!(
            "invalid airlock session ID `{id}`: only ASCII letters, digits, `_`, and `-` are allowed"
        );
    }
    Ok(())
}

/// Generates a random session ID (`al_<16 hex chars>`) derived from a CSPRNG key.
pub fn generate_session_id() -> String {
    let key = AirlockVault::generate_key();
    format!("al_{}", hex::encode(&key[..8]))
}

/// Saves an [`AirlockVault`] atomically to `<dir>/<session_id>.vault`.
///
/// - When `passphrase` is `Some(p)`, encrypts with PBKDF2-HMAC-SHA256 + AES-256-GCM.
/// - When `passphrase` is `None`, reuses or creates `<dir>/<session_id>.key` (`0o600` on Unix)
///   containing a 64-char hex-encoded 256-bit key.
pub fn save_session_vault(
    dir: &Path,
    session_id: &str,
    vault: &AirlockVault,
    passphrase: Option<&str>,
) -> Result<PathBuf> {
    validate_session_id(session_id)?;
    ensure_private_dir(dir)?;

    let vault_path = session_vault_path(dir, session_id);
    let encrypted_json = if let Some(pass) = passphrase {
        vault
            .to_passphrase_encrypted_json(pass)
            .map_err(|e| anyhow::anyhow!("failed to encrypt airlock vault with passphrase: {e}"))?
    } else {
        let key_path = session_key_path(dir, session_id);
        let key = if key_path.exists() {
            read_key_file(&key_path)?
        } else {
            let generated = AirlockVault::generate_key();
            let hex_key = Zeroizing::new(hex::encode(generated.as_slice()));
            write_atomic_private_file(dir, &key_path, hex_key.as_bytes())?;
            generated
        };
        vault
            .to_encrypted_json(&key)
            .map_err(|e| anyhow::anyhow!("failed to encrypt airlock vault: {e}"))?
    };

    write_atomic_private_file(dir, &vault_path, encrypted_json.as_bytes())?;
    Ok(vault_path)
}

/// Loads and decrypts an [`AirlockVault`] from `<dir>/<session_id>.vault`.
pub fn load_session_vault(
    dir: &Path,
    session_id: &str,
    passphrase: Option<&str>,
) -> Result<AirlockVault> {
    validate_session_id(session_id)?;
    let vault_path = session_vault_path(dir, session_id);
    let raw = fs::read_to_string(&vault_path).with_context(|| {
        format!(
            "failed to read airlock session `{session_id}` at `{}`",
            vault_path.display()
        )
    })?;

    if let Some(pass) = passphrase {
        AirlockVault::from_passphrase_encrypted_json(&raw, pass)
            .map_err(|e| anyhow::anyhow!("failed to decrypt airlock vault `{session_id}`: {e}"))
    } else {
        let key_path = session_key_path(dir, session_id);
        let key = read_key_file(&key_path)?;
        AirlockVault::from_encrypted_json(&raw, &key)
            .map_err(|e| anyhow::anyhow!("failed to decrypt airlock vault `{session_id}`: {e}"))
    }
}

/// Parameters for [`run_seal`].
pub struct SealRequest<'a> {
    pub input: Option<&'a str>,
    pub file: Option<&'a Path>,
    pub session_id: Option<&'a str>,
    pub key_env: Option<&'a str>,
    pub include_pii: bool,
    pub include_dotenv_keys: bool,
    pub out_file: Option<&'a Path>,
    pub output_json: bool,
}

/// Seals secrets (and optional PII / `.env` secret keys) in input text, persisting the reversible
/// mapping to an encrypted local Airlock session vault.
pub fn run_seal(req: &SealRequest<'_>) -> Result<()> {
    let &SealRequest {
        input,
        file,
        session_id,
        key_env,
        include_pii,
        include_dotenv_keys,
        out_file,
        output_json,
    } = req;
    let text = read_text_input(input, file)?;
    let dir = default_airlock_dir();
    let passphrase = resolve_passphrase_env(key_env)?;

    let sid = match session_id {
        Some(id) => {
            validate_session_id(id)?;
            id.to_owned()
        }
        None => generate_session_id(),
    };

    let vault_path = session_vault_path(&dir, &sid);
    let mut vault = if vault_path.exists() {
        load_session_vault(&dir, &sid, passphrase.as_deref().map(String::as_str))?
    } else {
        AirlockVault::new()
    };

    let opts = AirlockOptions {
        include_pii,
        include_dotenv_keys,
    };
    let report = vault
        .seal_text(&text, &opts, &CancellationToken::new())
        .map_err(|e| anyhow::anyhow!("failed to seal input: {e}"))?;

    save_session_vault(
        &dir,
        &sid,
        &vault,
        passphrase.as_deref().map(String::as_str),
    )?;

    if let Some(dest) = out_file {
        write_output_file(dest, report.sealed_text.as_bytes())?;
    }

    if output_json {
        let payload = json!({
            "ok": true,
            "session_id": sid,
            "sealed_text": report.sealed_text,
            "total_replacements": report.total_replacements,
            "unique_secrets": report.unique_secrets,
            "replacements": report.replacements,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else if let Some(dest) = out_file {
        writeln!(
            io::stdout().lock(),
            "Sealed {} secret(s) ({} unique) to `{}` (session: {sid})",
            report.total_replacements,
            report.unique_secrets,
            dest.display()
        )?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout.write_all(report.sealed_text.as_bytes())?;
        if !report.sealed_text.ends_with('\n') {
            stdout.write_all(b"\n")?;
        }
        stdout.flush()?;
        eprintln!(
            "airlock session: {sid} (replaced {} secret(s), {} unique)",
            report.total_replacements, report.unique_secrets
        );
    }

    Ok(())
}

/// Restores previously sealed `__FK_*__` tokens using an existing local Airlock session vault.
pub fn run_unseal(
    input: Option<&str>,
    file: Option<&Path>,
    session_id: &str,
    key_env: Option<&str>,
    out_file: Option<&Path>,
    output_json: bool,
) -> Result<()> {
    validate_session_id(session_id)?;
    let text = read_text_input(input, file)?;
    let dir = default_airlock_dir();
    let passphrase = resolve_passphrase_env(key_env)?;
    let vault = load_session_vault(&dir, session_id, passphrase.as_deref().map(String::as_str))?;

    let report = vault.unseal_text(&text);

    if let Some(dest) = out_file {
        write_output_file(dest, report.unsealed_text.as_bytes())?;
    }

    if output_json {
        let payload = json!({
            "ok": true,
            "session_id": session_id,
            "unsealed_text": report.unsealed_text,
            "restored_count": report.restored_count,
            "unresolved_tokens": report.unresolved_tokens,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else if let Some(dest) = out_file {
        writeln!(
            io::stdout().lock(),
            "Restored {} token(s) to `{}` (unresolved: {})",
            report.restored_count,
            dest.display(),
            report.unresolved_tokens.len()
        )?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout.write_all(report.unsealed_text.as_bytes())?;
        if !report.unsealed_text.ends_with('\n') {
            stdout.write_all(b"\n")?;
        }
        stdout.flush()?;
    }

    Ok(())
}

/// Inspects non-sensitive token metadata for a stored Airlock session (never prints raw secrets).
pub fn run_inspect(session_id: &str, key_env: Option<&str>, output_json: bool) -> Result<()> {
    validate_session_id(session_id)?;
    let dir = default_airlock_dir();
    let passphrase = resolve_passphrase_env(key_env)?;
    let vault = load_session_vault(&dir, session_id, passphrase.as_deref().map(String::as_str))?;
    let tokens = vault.metadata();

    if output_json {
        let payload = json!({
            "ok": true,
            "session_id": session_id,
            "unique_secrets": tokens.len(),
            "tokens": tokens,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
        return Ok(());
    }

    let mut out = io::stdout().lock();
    if tokens.is_empty() {
        writeln!(out, "Session `{session_id}` contains 0 sealed tokens.")?;
        return Ok(());
    }

    writeln!(
        out,
        "Session `{session_id}` ({} unique token(s)):",
        tokens.len()
    )?;
    writeln!(
        out,
        "{:<24} {:<10} {:<22} {:<6} PREVIEW",
        "TOKEN", "SEVERITY", "RULE", "COUNT"
    )?;
    for item in &tokens {
        writeln!(
            out,
            "{:<24} {:<10} {:<22} {:<6} {}",
            item.token, item.severity, item.rule_id, item.count, item.masked_preview
        )?;
    }
    Ok(())
}

/// Removes one or all encrypted Airlock session `.vault` and `.key` files from disk.
pub fn run_purge(session_id: Option<&str>, purge_all: bool, output_json: bool) -> Result<()> {
    if purge_all && session_id.is_some() {
        anyhow::bail!("cannot combine a specific session ID with `--all`");
    }
    if !purge_all && session_id.is_none() {
        anyhow::bail!("specify a session ID or pass `--all` to purge all airlock sessions");
    }

    let dir = default_airlock_dir();
    let mut removed_files = 0usize;
    let mut removed_sessions: BTreeSet<String> = BTreeSet::new();

    if purge_all {
        if dir.is_dir() {
            for entry in fs::read_dir(&dir)
                .with_context(|| format!("failed to read airlock directory `{}`", dir.display()))?
            {
                let entry = entry?;
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path.extension().and_then(|e| e.to_str());
                if matches!(ext, Some("vault" | "key")) {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        removed_sessions.insert(stem.to_owned());
                    }
                    fs::remove_file(&path).with_context(|| {
                        format!("failed to remove airlock file `{}`", path.display())
                    })?;
                    removed_files += 1;
                }
            }
        }
    } else if let Some(sid) = session_id {
        validate_session_id(sid)?;
        for path in [session_vault_path(&dir, sid), session_key_path(&dir, sid)] {
            if path.exists() {
                fs::remove_file(&path).with_context(|| {
                    format!("failed to remove airlock file `{}`", path.display())
                })?;
                removed_files += 1;
                removed_sessions.insert(sid.to_owned());
            }
        }
    }

    let sessions_vec: Vec<String> = removed_sessions.into_iter().collect();
    if output_json {
        let payload = json!({
            "ok": true,
            "removed_files": removed_files,
            "sessions": sessions_vec,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else if removed_files == 0 {
        writeln!(
            io::stdout().lock(),
            "No matching airlock session files found."
        )?;
    } else {
        writeln!(
            io::stdout().lock(),
            "Purged {} airlock file(s) across {} session(s).",
            removed_files,
            sessions_vec.len()
        )?;
    }

    Ok(())
}

fn session_vault_path(dir: &Path, session_id: &str) -> PathBuf {
    dir.join(format!("{session_id}.vault"))
}

fn session_key_path(dir: &Path, session_id: &str) -> PathBuf {
    dir.join(format!("{session_id}.key"))
}

fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)
        .with_context(|| format!("failed to create airlock directory `{}`", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o700);
        fs::set_permissions(dir, perms).with_context(|| {
            format!(
                "failed to set 0700 permissions on airlock directory `{}`",
                dir.display()
            )
        })?;
    }
    Ok(())
}

fn write_atomic_private_file(dir: &Path, target: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(dir)
        .with_context(|| format!("failed to create temp file in `{}`", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .with_context(|| {
                format!(
                    "failed to set 0600 permissions on temp file for `{}`",
                    target.display()
                )
            })?;
    }
    tmp.write_all(bytes)
        .with_context(|| format!("failed to write temp file for `{}`", target.display()))?;
    tmp.as_file()
        .sync_all()
        .with_context(|| format!("failed to flush temp file for `{}`", target.display()))?;
    tmp.persist(target)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to atomically persist `{}`", target.display()))?;
    Ok(())
}

fn read_key_file(key_path: &Path) -> Result<Zeroizing<[u8; 32]>> {
    let raw_hex = Zeroizing::new(fs::read_to_string(key_path).with_context(|| {
        format!(
            "failed to read airlock key file `{}` (pass `--key-env` if this session uses a passphrase)",
            key_path.display()
        )
    })?);
    let trimmed = raw_hex.trim();
    if trimmed.len() != 64 {
        anyhow::bail!(
            "corrupted airlock key file `{}`: expected 64 hex characters",
            key_path.display()
        );
    }
    let decoded =
        Zeroizing::new(hex::decode(trimmed).with_context(|| {
            format!("corrupted hex in airlock key file `{}`", key_path.display())
        })?);
    let mut key = Zeroizing::new([0u8; 32]);
    if decoded.len() != 32 {
        anyhow::bail!(
            "corrupted airlock key file `{}`: expected 32 bytes",
            key_path.display()
        );
    }
    key.copy_from_slice(&decoded);
    Ok(key)
}

fn resolve_passphrase_env(key_env: Option<&str>) -> Result<Option<Zeroizing<String>>> {
    let Some(var_name) = key_env else {
        return Ok(None);
    };
    let trimmed = var_name.trim();
    if trimmed.is_empty() {
        anyhow::bail!("`--key-env` variable name must not be empty");
    }
    let val = Zeroizing::new(std::env::var(trimmed).with_context(|| {
        format!("environment variable `{trimmed}` referenced by `--key-env` is not set")
    })?);
    if val.is_empty() {
        anyhow::bail!("environment variable `{trimmed}` referenced by `--key-env` is empty");
    }
    Ok(Some(val))
}

fn read_text_input(input: Option<&str>, file: Option<&Path>) -> Result<String> {
    if let Some(s) = input {
        return Ok(s.to_owned());
    }
    if let Some(path) = file {
        return fs::read_to_string(path)
            .with_context(|| format!("failed to read input file `{}`", path.display()));
    }
    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .context("failed to read stdin")?;
        return Ok(buf);
    }
    anyhow::bail!(
        "no input provided (pass inline text, `--file <path>`, or pipe content via stdin)"
    )
}

fn write_output_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create output directory `{}`", parent.display()))?;
    }
    fs::write(path, bytes)
        .with_context(|| format!("failed to write output file `{}`", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn validate_session_id_accepts_valid_and_rejects_traversal() {
        assert!(validate_session_id("al_0123456789abcdef").is_ok());
        assert!(validate_session_id("session-1_prod").is_ok());

        assert!(validate_session_id("").is_err());
        assert!(validate_session_id("../etc/passwd").is_err());
        assert!(validate_session_id("a/b").is_err());
        assert!(validate_session_id("a\\b").is_err());
        assert!(validate_session_id("with space").is_err());
        assert!(validate_session_id("dot.name").is_err());
        assert!(validate_session_id(&"a".repeat(65)).is_err());
    }

    #[test]
    fn generate_session_id_is_valid_and_unique() {
        let a = generate_session_id();
        let b = generate_session_id();
        assert!(a.starts_with("al_"));
        assert_eq!(a.len(), 19);
        assert!(validate_session_id(&a).is_ok());
        assert_ne!(a, b);
    }

    #[test]
    fn keyfile_vault_roundtrip_and_deterministic_reuse() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("airlock");
        let sid = "test_session_01";

        let secret = concat!("AKIA", "IOSFODNN7EXAMPLE");
        let input = format!("AWS_ACCESS_KEY_ID={secret}\n");
        let mut vault = AirlockVault::new();
        let report = vault
            .seal_text(
                &input,
                &AirlockOptions::default(),
                &CancellationToken::new(),
            )
            .unwrap();
        assert_eq!(report.total_replacements, 1);
        assert!(!report.sealed_text.contains(secret));

        let saved_path = save_session_vault(&dir, sid, &vault, None).unwrap();
        assert!(saved_path.is_file());
        assert!(dir.join(format!("{sid}.key")).is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            let vault_mode = fs::metadata(&saved_path).unwrap().permissions().mode() & 0o777;
            let key_mode = fs::metadata(dir.join(format!("{sid}.key")))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(vault_mode, 0o600);
            assert_eq!(key_mode, 0o600);
        }

        // Reload and verify deterministic token reuse on second seal + full unseal.
        let mut loaded = load_session_vault(&dir, sid, None).unwrap();
        let report2 = loaded
            .seal_text(
                &format!("second={secret}"),
                &AirlockOptions::default(),
                &CancellationToken::new(),
            )
            .unwrap();
        assert_eq!(report.replacements[0].token, report2.replacements[0].token);

        let unsealed = loaded.unseal_text(&report.sealed_text);
        assert_eq!(unsealed.unsealed_text, input);
        assert_eq!(unsealed.restored_count, 1);
        assert!(unsealed.unresolved_tokens.is_empty());
    }

    #[test]
    fn passphrase_vault_roundtrip_and_wrong_passphrase_rejected() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("airlock");
        let sid = "pass_session";

        let secret = concat!("ghp_", "1234567890abcdefghijklmnopqrstuvwxyz");
        let mut vault = AirlockVault::new();
        let report = vault
            .seal_text(
                &format!("TOKEN={secret}"),
                &AirlockOptions::default(),
                &CancellationToken::new(),
            )
            .unwrap();

        let saved = save_session_vault(&dir, sid, &vault, Some("correct-horse-battery")).unwrap();
        assert!(saved.is_file());
        assert!(!dir.join(format!("{sid}.key")).exists());

        let wrong = load_session_vault(&dir, sid, Some("wrong-passphrase"));
        assert!(wrong.is_err());

        let loaded = load_session_vault(&dir, sid, Some("correct-horse-battery")).unwrap();
        assert_eq!(
            loaded.unseal_text(&report.sealed_text).unsealed_text,
            format!("TOKEN={secret}")
        );
    }
}
