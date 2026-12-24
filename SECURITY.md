# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` / `main` | Yes |

## Security Boundaries & Design Principles

FerKit is designed as an offline-first local developer toolbox with strict defense-in-depth boundaries:

- **100% Offline Execution**: Tool execution in `ferkit-core`, `ferkit-cli`, `ferkit mcp`, and `ferkit-gui` never performs outbound network requests or telemetry. Optional update checks in `ferkit-gui` are disabled by default and only contact GitHub Releases when explicitly requested or opted in.
- **Memory Safety**: Every crate in the workspace enforces `#![forbid(unsafe_code)]` and denies `clippy::unwrap_used` in production code.
- **Explicit Input Isolation**: Tools never implicitly read arbitrary local filesystem paths from plain-text or MCP string inputs. Local files are read only through explicit file handles (`--file` / `ToolInput::File`), and archive/office/image parsers enforce strict entry-count, uncompressed-size, and pixel-dimension budgets to prevent decompression bombs and OOM.
- **Secret Hygiene**: Options marked `secret = true` (passphrases, HMAC keys, private keys, TOTP secrets) are masked in the UI and filtered out before writing `state.json` or exporting recipes. Sensitive cryptographic buffers are zeroized on drop, and persisted state files use restricted (`0600`) permissions on Unix systems.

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
