# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` / `main` | Yes |

## Security Boundaries & Design Principles

FerKit is designed as an offline-first local security and verification boundary for AI coding agents and developers, with defense-in-depth safeguards:

- **100% Offline Execution**: Tool execution in `ferkit-core`, `ferkit-cli`, `ferkit mcp`, and `ferkit-gui` never performs outbound network requests or telemetry. Optional update checks in `ferkit-gui` are disabled by default and only contact GitHub Releases when explicitly requested or opted in.
- **Offline Reversible Privacy Airlock**: `ferkit airlock` and MCP `ferkit_airlock_seal` / `ferkit_airlock_apply` seal credentials, multi-line PEM private keys, `.env` secret keys, and optional PII into deterministic `__FK_<KIND>_<NN>__` placeholders backed by a local AES-256-GCM encrypted vault (supporting PBKDF2-HMAC-SHA256 passphrases or per-session random 256-bit keys stored with `0700`/`0600` Unix permissions). Secret buffers are zeroized on drop via `zeroize`. In MCP mode, `ferkit_airlock_seal` never returns raw secrets, and `ferkit_airlock_apply` unseals locally and writes atomically inside `--allow-write-dir`, returning only `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }`.
- **Native Agent & Git Hooks**: `ferkit hook` enforces the airlock boundary automatically via `PreToolUse` (blocking direct reads of `.env*`, `*.har`, `*.pem`, `*.key` and redirecting agents to `ferkit_airlock_seal`), `UserPromptSubmit` (catching raw secret pastes), and `git pre-commit` (blocking commits with leaked secrets using exit code `3`).
- **Memory Safety**: Every crate in the workspace enforces `#![forbid(unsafe_code)]`, denies `clippy::unwrap_used` in production code, and bans recovering poisoned mutexes (`PoisonError::into_inner`) or catching panics via `std::panic::catch_unwind`.
- **Explicit Input Isolation**: Tools never implicitly read arbitrary local filesystem paths from plain-text or MCP string inputs. Local files are read only through explicit file handles (`--file` / `ToolInput::File`, `ToolInput::MultiFile`, `ToolInput::Directory`), and archive/office/image parsers enforce strict entry-count, uncompressed-size, and pixel-dimension budgets to prevent decompression bombs and OOM.
- **MCP Filesystem Sandbox (`PathSandbox`)**: `ferkit mcp` denies all local filesystem access by default. Read access is granted only under explicitly configured `--allow-dir` roots with canonical path validation that blocks `..` traversal and symlink escapes. Write access is granted only under explicitly configured `--allow-write-dir` roots using atomic disk writes, and enabling writes truthfully flips `readOnlyHint` to `false` on affected tools.
- **Local-Only Streamable HTTP**: `ferkit mcp --http` enforces loopback-only binding (`127.0.0.1` / `localhost` / `::1`), validates the HTTP `Origin` header to defend against DNS rebinding, and enforces a bounded maximum session count.
- **Secret Hygiene**: Options marked `secret = true` (passphrases, HMAC keys, private keys, TOTP secrets) are masked in the UI and filtered out before writing `state.json` or exporting recipes. In the CLI, `ferkit recipes run --opt-env key=ENV_VAR` injects sensitive parameters from environment variables so secrets do not enter shell history. Sensitive cryptographic buffers are zeroized on drop, and persisted state files use restricted (`0600`) permissions on Unix systems.

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues or pull requests.**

Instead, please report them privately via **GitHub Security Advisories** ("Security" → "Advisories" → "Report a vulnerability" in this repository).

Please include:
- A clear description of the vulnerability and affected crate/tool (`ferkit-core`, `ferkit-cli`, `ferkit mcp`, or `ferkit-gui`);
- Minimal reproduction steps or proof-of-concept input;
- Expected vs. actual behavior and potential security impact.

## Response Timeline

- **Initial acknowledgment**: within **3 business days**.
- **Triage & severity assessment**: within **7 business days**.
- **Fix & coordinated disclosure**: we aim to release a patch and publish a security advisory as soon as a fix is verified, crediting reporters unless they prefer to remain anonymous.
