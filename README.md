<div align="center">

<img src="./assets/icons/icon-128.png" alt="FerKit icon" width="88" height="88" />

# FerKit

**Offline Privacy Airlock, deterministic verification gates, 30 MiB zero-dependency binary tools, and a 120 Hz GPUI visual inspector for AI coding agents.**

[![CI](https://img.shields.io/github/actions/workflow/status/AllureCurtain/ferkit/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/AllureCurtain/ferkit/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/AllureCurtain/ferkit?include_prereleases&style=flat-square&label=Release)](https://github.com/AllureCurtain/ferkit/releases)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue?style=flat-square)](./LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%20CLI%20%7C%201.100%20GUI-orange?style=flat-square)](#requirements-msrv)
[![Unsafe Forbidden](https://img.shields.io/badge/unsafe-forbid-success?style=flat-square)](./Cargo.toml)
[![Offline](https://img.shields.io/badge/network-100%25%20offline-brightgreen?style=flat-square)](./SECURITY.md)

**English** | [简体中文](./README.zh-CN.md)

[Why FerKit](#why-ferkit) · [Install](#install) · [Quickstart](#60-second-quickstart) · [Desktop Showcase](#desktop-showcase) · [Tool Catalog](#full-tool-catalog-162-offline-tools) · [Docs](./docs/README.md)

</div>

<p align="center">
  <img src="./assets/screenshots/01-openapi-diff-dark.png" alt="FerKit GPUI Desktop — OpenAPI 3.0 Breaking-Change Diff (Dark)" width="900" />
</p>

---

## Why FerKit

AI coding agents handle open-ended reasoning well, yet run into three hard local walls: sending raw secrets to cloud models when reading `.env` or HAR files, guessing at verification checks without deterministic gates, and installing heavy runtimes (Python, Node, Pandas, ImageMagick) just to parse binary files or inspect large diffs.

FerKit solves those three problems from a single pure-Rust engine (`ferkit-core`), delivered as a **30 MiB** CLI & MCP server (`ferkit`) and a **50 MiB** 120 Hz GPUI desktop app (`ferkit-gui`):

1. **Reversible Privacy Airlock & Native Hooks**: Seal secrets in `.env*`, `*.har`, `*.pem`, `*.key`, and PII logs into deterministic `__FK_<KIND>_<NN>__` tokens backed by a local AES-256-GCM vault with `zeroize` key wiping. Native `PreToolUse`, `UserPromptSubmit`, and `git pre-commit` hooks (`ferkit hook`) block direct secret reads or pastes, keeping raw credentials out of LLM context across the full read, edit, and write loop.
2. **Executable Deterministic Gates & SARIF Scanning**: Run version-controlled [`.ferkit/recipes/*.json`](./.ferkit/recipes/) v2 pipelines (**9 bundled recipes**, including `openapi-breaking-gate` and `secret-leak-gate`) with declarative `assert` rules that return `gate: { passed, results }` in MCP and **exit code `3`** in CLI/CI. Run repo-wide `ferkit scan` to emit **SARIF 2.1.0** for GitHub Code Scanning.
3. **30 MiB Zero-Dependency Binary & Data Hands**: Give Claude Code, Cursor, Codex, and Claude Desktop **162 offline Rust tools** via `ferkit setup --with-hooks` and `ferkit mcp --mode router` (**8 compact meta-tools** cutting tool-schema tokens by >95% compared to 167 full tools, locked down by `PathSandbox`). Parse Parquet (no Apache Arrow), Excel, CSV, PDF, DOCX, OpenAPI, images, JWT/X.509, and 7-language AST diffs with zero external runtimes.
4. **120 Hz Visual Inspector Handoff (`ferkit open`)**: Launch auto-detected files, two-pane OpenAPI or code diffs, 100K-row CSV grids, JSON trees, or project recipes directly from CLI or an agent session into the native GPUI desktop inspector.

### Zero-Leak Privacy Airlock Loop

```mermaid
flowchart LR
  A[".env / .har / .pem<br/>(raw secrets on disk)"] -->|"Direct read blocked by<br/>ferkit hook (PreToolUse)"| B["ferkit_airlock_seal<br/>AES-256-GCM local vault"]
  B -->|"__FK_STRIPE_01__ tokens only<br/>(zero raw secrets)"| C["AI Coding Agent<br/>inspects & edits safely"]
  C -->|"Modified sealed text"| D["ferkit_airlock_apply<br/>atomic local unseal + SHA-256"]
  D --> E["Restored file on disk<br/>(PathSandbox --allow-write-dir)"]
```

### Capability Boundary & Comparison

| Dimension | Hand to **FerKit** | Keep with **LLM Reasoning** |
| :--- | :--- | :--- |
| **Sensitive local files** (`.env*`, `*.har`, `*.pem`, `*.key`, PII logs) | Seal into `__FK_<KIND>_<NN>__` via AES-256-GCM Airlock, block direct reads via hooks, unseal atomically on write | Edit and reason over sealed text without touching raw credentials |
| **Verification gates & secret scans** | Evaluate `.ferkit/recipes/*.json` v2 `assert` gates and `ferkit scan` (SARIF 2.1.0, exit code `3`) | Diagnose failures and write the code or API contract fix |
| **Byte-exact transforms** (Base64/URL/Hex, hashes, HMAC, JSON5 repair, `jq`) | Deterministic, RFC-compliant output with zero hallucination | Pick the right transform or query expression |
| **Heavy binary & structured files** (OpenAPI, CSV/Excel/Parquet, PDF, images) | 30 MiB pure-Rust parsing, diffing, and profiling without external runtimes | Interpret business impact, schema tradeoffs, or anomalies |
| **Complex visual review** | Hand off to the 120 Hz GPUI inspector via `ferkit open` | Summarize findings and guide next actions |
| **Networked / semantic work** | Out of scope (100% offline by design) | Architecture, refactoring, copywriting, live web research |

| How FerKit compares | vs. Ad-hoc `python3` / `jq` scripts | vs. DevToys / CyberChef | vs. Standalone scanners (`gitleaks`, `oasdiff`) |
| :--- | :--- | :--- | :--- |
| **Reversible secret editing for AI agents** | Raw secrets leak into prompts once read | One-way redaction only | Detection only; no reversible local unseal |
| **Runtime footprint** | Requires Python, Node, Pandas, Poppler, etc. | GUI-only or Electron/browser runtime | Separate binaries per task |
| **Agent + CI + Visual loop** | Ad-hoc scripts drift across sessions | No MCP Router, Hooks, or CI exit codes | No interactive 120 Hz diff/CSV/JSON inspector |

> Full workflows, hook configs, MCP schemas, and all 9 v2 recipes live in [docs/AGENT_GUIDE.md](./docs/AGENT_GUIDE.md) and the installable [Official Agent Skill (`skills/ferkit/SKILL.md`)](./skills/ferkit/SKILL.md).

---

## Install

### Prebuilt Releases (macOS, Windows, Linux)

Download prebuilt installers and portable archives from [GitHub Releases](https://github.com/AllureCurtain/ferkit/releases) and verify integrity against `SHA256SUMS.txt`:

| Platform | Artifacts | Footprint (release) | Notes |
| :--- | :--- | :--- | :--- |
| **macOS** (`arm64` + `x86_64`) | `FerKit-<ver>.dmg` · `ferkit-<ver>-macos-universal.tar.gz` | CLI **30 MiB** · GUI **50 MiB** *(arm64)* | Drag `FerKit.app` to `/Applications`; bundled CLI lives at `/Applications/FerKit.app/Contents/MacOS/ferkit` |
| **Windows x64** | `FerKit-<ver>-windows-x64.msi` · `ferkit-<ver>-windows-x64.zip` | Single static `.exe` binaries | Per-user MSI adds `ferkit` to `PATH` (reopen terminal); clean uninstall via **Installed Apps** |
| **Linux x64** (glibc 2.35+) | `FerKit-<ver>-linux-x64.AppImage` · `ferkit-<ver>-linux-x64.tar.gz` | Single static binaries | `chmod +x FerKit-*.AppImage`; GUI requires a graphical session and GPU driver |

```bash
# Verify a downloaded release artifact against SHA256SUMS.txt
shasum -a 256 -c SHA256SUMS.txt --ignore-missing
```

### Build from Source

Requires Rust **1.89+** for `ferkit` (CLI & MCP) and Rust **1.100+** for `ferkit-gui` (GPUI desktop):

```bash
# Install the `ferkit` CLI & MCP server straight onto your PATH
cargo install --locked --git https://github.com/AllureCurtain/ferkit ferkit-cli

# Or clone and build both CLI and 120 Hz GPUI desktop binaries locally
git clone https://github.com/AllureCurtain/ferkit.git
cd ferkit
cargo build --locked --release -p ferkit-cli -p ferkit-gpui

# Optional: build a Retina Universal macOS FerKit.app + DMG
./scripts/bundle-macos.sh
```

> Package-manager manifests for **Homebrew** (`packaging/homebrew/ferkit.rb`, `ferkit-cask.rb`), **Scoop** (`packaging/scoop/ferkit.json`), and **Winget** (`packaging/winget/AllureCurtain.FerKit*.yaml`) are maintained in [`packaging/`](./packaging/) and synced from release checksums via [`scripts/update-manifests.py`](./scripts/update-manifests.py).

---

## 60-Second Quickstart

### 1. Onboard Your AI Coding Agent

Configure **8-meta-tool MCP Router mode**, [`skills/ferkit/SKILL.md`](./skills/ferkit/SKILL.md), `PathSandbox`, and optional privacy hooks in one command:

```bash
# Supported clients: claude-code | cursor | codex | claude-desktop
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# Preview planned edits without touching any file
ferkit setup --client cursor --dir . --with-hooks --dry-run

# Or install hooks standalone (PreToolUse, UserPromptSubmit, git pre-commit)
ferkit hook install --client claude-code --dir .
ferkit hook install --client git-pre-commit --dir .
```

Minimal manual MCP configuration (or run `ferkit mcp print-config --client claude-code --mode router`, or start loopback Streamable HTTP with `ferkit mcp --http 127.0.0.1:8787 --mode router --recipes-dir .`):

```json
{
  "mcpServers": {
    "ferkit": {
      "command": "ferkit",
      "args": ["mcp", "--mode", "router"]
    }
  }
}
```

### 2. Seal, Edit, and Restore Secrets Locally

```bash
# Seal secrets into __FK_<KIND>_<NN>__ placeholders backed by an AES-256-GCM local vault
ferkit airlock seal -f .env.local --dotenv-keys --include-pii -O .env.sealed

# Hand .env.sealed to an agent or review it, then restore locally
ferkit airlock unseal -f .env.sealed --session <ID> -O .env.local

# Inspect safe session metadata (never prints raw secrets) or purge the vault
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>
```

### 3. Enforce Deterministic Recipe Gates & SARIF Secret Scans

```bash
# Discover all 9 bundled v2 project recipes
ferkit recipes list --dir .

# Run executable gates (assertion failure returns exit code 3; MCP returns gate: { passed, results })
ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit recipes run secret-leak-gate -f config.json

# Customize steps with -o overrides, --assert / --no-assert, or --opt-env secret injection
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=ApiResponse

# Scan an entire repository and output SARIF 2.1.0 for GitHub Code Scanning (exit code 3 on findings)
ferkit scan . --format sarif -O ferkit-secrets.sarif
```

### 4. Hand Off to the 120 Hz GPUI Visual Inspector

```bash
# Omit TOOL to auto-detect format via 64 KiB SmartDetector and open in ferkit-gui
ferkit open -f capture.har

# Open a two-pane diff or project recipe straight in the desktop app
ferkit open openapi-diff -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
```

### 5. Unix Pipes, Binary Formats & Codegen

```bash
# List all 162 tools or inspect exact JSON Schema options
ferkit tools list
ferkit tools describe json-schema-gen

# Two-pane semantic JSON diff (RFC 6902 JSON Patch)
ferkit run json-diff '{"a":1,"b":2}' --right '{"a":1,"b":3,"c":4}' -o format=json-patch

# Multi-file and directory inputs (repeat -f/--file or pass a directory)
ferkit run pdf-merge -f a.pdf -f b.pdf -O merged.pdf
ferkit run duplicate-files -f ./assets

# 64 KiB bounded magic-byte detection and one-step execution
ferkit detect -f ./archive.tar.zst --apply

# Infer #[serde(rename)] Rust structs from JSON
ferkit run json-schema-gen -o target=rust-serde -o root_name=PaymentEvent \
  '{"orderId":"ord_01","type":"checkout.paid","amountCents":4900}'

# Constant-memory 64 KiB streaming hash (-n suppresses trailing newline)
ferkit -n run hash -f ./Cargo.lock -o algorithm=sha256

# Local Stripe webhook verification (secret injected via env, never shell history)
ferkit run webhook-verify -o provider=stripe --opt-env secret=STRIPE_WEBHOOK_SECRET \
  '{"id":"evt_1","type":"checkout.session.completed"}'

# Pipelines with automatic binary pass-through or two-pane step 1
ferkit pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"
ferkit pipe "json-diff format=json-patch | json-format" '{"a":1}' --right '{"a":2}'

# Shell completions (zsh | bash | fish)
ferkit completions zsh > ~/.zfunc/_ferkit
```

> Running from a local checkout without installing? Prefix commands with `cargo run -p ferkit-cli --`. All **9 bundled v2 recipes** (`secret-leak-gate`, `openapi-breaking-gate`, `har-triage`, `env-security-audit`, `json-to-rust-types`, `log-incident-triage`, `csv-clean-profile`, `payload-decode-format`, `doc-sanitize`) are documented in [docs/AGENT_GUIDE.md](./docs/AGENT_GUIDE.md).

---

## Desktop Showcase

| OpenAPI 3.0 Breaking-Change Diff (Dark) | Visual Recipe Pipeline & `.ferkit/recipes/` (Dark) |
| :---: | :---: |
| ![OpenAPI 3.0 Diff](./assets/screenshots/01-openapi-diff-dark.png)<br>Two-pane OpenAPI 3.0 compatibility diff with structured `2 breaking` filter (`1.83 ms`). | ![Recipe Pipeline](./assets/screenshots/02-pipeline-recipes-dark.png)<br>Running `env-security-audit` with `.ferkit/recipes/` chips, equivalent `ferkit pipe` CLI, and live redacted JSON. |
| **Interactive JSON Tree (Dark)** | **Command Palette `Cmd+K` Fuzzy Search (Light)** |
| ![JSON Tree](./assets/screenshots/03-json-tree-dark.png)<br>Syntax-highlighted source paired with a virtualized JSON tree (`Select / Pointer / JSONPath / Copy value`). | ![Light Command Palette](./assets/screenshots/04-light-command-palette.png)<br>Light theme `Cmd+K` fuzzy search for `diff` (39 matches with highlighted characters) over CSS Color & WCAG preview. |

### Three Native Form Factors on One Engine

- **CLI (`ferkit`)**: Unix-pipe friendly with `--output json`, `-O/--out`, `--raw-binary`, `-n/--no-newline`, repeatable `-f/--file`, `--right`/`--right-file`, `--opt-env`, `airlock`, `hook`, `scan`, `setup`, `open`, `recipes`, `pipe`, `detect`, and shell completions.
- **MCP Server (`ferkit mcp`)**: JSON-RPC 2.0 over `stdio` or loopback Streamable HTTP (`--http 127.0.0.1:8787`, `Origin` validation, session cap). Supports `--mode router` (**8 meta-tools**) or `--mode all` (**167 tools**, filterable via `--profile` and `--categories`), least-privilege `PathSandbox` (zero disk access unless `--allow-dir` / `--allow-write-dir` are passed), `.ferkit/recipes/` via `prompts/list` & `prompts/get`, `_meta.progressToken`, non-blocking `notifications/cancelled`, `EmbeddedResource`, and `--jobs 1..8`.
- **GPUI Desktop (`ferkit-gui`)**: Native 120 Hz GPUI + GPUI Kit 1.1 app in **5 locales** (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`) with cross-language fuzzy search, multi-tab LRU cache eviction (3 active tabs), sanitized local execution history (30 runs, one-click promotion to Pipeline), 19 two-pane comparison views, smart Swap & Flip, multi-file drag-and-drop strip, background binary detection, dark/light themes, and dedicated interactive views (archive tree, directory diff, duplicate groups, PDF pagination, large Markdown outline, color palette, image slider/crop/watermark, regex capture table, cron builder, hex diff, structured diff Breaking filter, live keycode capture, virtualized JSON tree, and 100K-row CSV grid).

<details>
<summary><strong>Desktop Keyboard Shortcuts & Workspace Details</strong></summary>

Core shortcuts (`Cmd`/`Option` on macOS, `Ctrl`/`Alt` on Windows/Linux):
- `Cmd+K` / `Ctrl+K`: Fuzzy command palette across all 162 tools.
- `Cmd+T` / `Cmd+W`: Open an isolated tab / close the active tab (with unsaved-edit prompt).
- `Cmd+O` / `Cmd+S` / **Drag & Drop**: Open or drop single, paired, or multi-file inputs (`ToolInput::File` / `MultiFile`). Files over 16 MiB stream in the background while showing a 16 KiB preview.
- `Cmd+Enter` / `Ctrl+Enter`: Run the active tool or pipeline; long runs show elapsed time, step progress, and a **Cancel** button.
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`: Copy output / clear inputs & outputs / refresh clipboard smart detection.
- `Cmd+Shift+D` / `Cmd+,`: Toggle Dark/Light theme / open Settings (language, clipboard auto-detect, global hotkey preset, opt-in draft recovery, manual update check).
- `Option+Space` (macOS/Linux) / `Ctrl+Alt+Space` (Windows, configurable): Event-driven global hotkey to summon FerKit and refresh clipboard detection.

Settings persist atomically with `0600` Unix permissions (`~/Library/Application Support/ferkit/state.json`, `%APPDATA%\ferkit\state.json`, `~/.config/ferkit/state.json`), and secret-marked tool options are never written to disk.

</details>

---

## Full Tool Catalog (162 Offline Tools)

<details>
<summary><strong>Click to expand all 162 built-in offline tools across 11 categories (including 19 two-pane tools)</strong></summary>

| Category | Built-in Tool IDs |
| :--- | :--- |
| **JSON & Data Formats (19)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (RFC 9535 JSONPath) · `json-repair` (JSON5/LLM/Python dicts) · `json-flatten` · `json-patch-apply` (RFC 6902 / RFC 7396) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (MsgPack / CBOR / Protobuf Wire) · `json-schema-gen` (Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` · `json-diff` · `json-schema-validate` (offline Draft 4–2020-12) · `table-convert` · `php-serialize` · `i18n-convert` (Android XML / iOS `.strings` / `.po` / JSON) · `jsonl-convert` · `json-tree` · `json-mock` · `yaml-diff` |
| **Auth, Hashing & Certs (17)** | `x509-decode` · `asn1-decode` (`asn1-rs` + `oid-registry`) · `ssh-key` · `jwt-decode` · `jwt-sign` (12 algorithms) · `saml-decode` · `oauth-pkce` · `secret-scan` · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, HMAC, streaming) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / SM4-CBC with `zeroize`) · `totp` (RFC 6238 TOTP & RFC 4226 HOTP) · `webhook-verify` (Stripe/GitHub/Slack/Standard Webhooks) · `keygen` (Ed25519/ECDSA/RSA) · `pem-jwk` · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (21)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd with zip-bomb guard) · `base64-encode` · `base64-decode` · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` · `unicode-escape` · `unicode-unescape` · `string-escape` · `base-codec` (Base32/58/62/Ascii85/Bech32/Bech32m) · `text-binary` · `classic-cipher` · `punycode-qp` (IDNA / Quoted-Printable) · `byte-codec` (Varint/ZigZag/Base45) · `email-inspect` (`.eml`) · `cookie-parse` · `charset-convert` |
| **Network, URL & HTTP (15)** | `curl-parse` (11 targets: JSON, `fetch`, `reqwest`, `requests`, `go-http`, `java-okhttp`, `kotlin`, `swift`, `axios`, `php`, `csharp`) · `url-parse` · `url-build` · `ip-cidr` · `ip-subnet-split` · `http-status` · `http-headers` (OWASP audit) · `user-agent` · `url-defang` · `net-lookup` · `har-sanitize` · `db-conn-str` · `dns-records` · `openapi-diff` · `phone-format` |
| **Text, Regex & Diff (18)** | `text-diff` (Histogram/Myers) · `text-similarity` · `regex-test` (linear-time ReDoS-safe) · `glob-test` · `log-parse` (Nginx/Logfmt/NDJSON) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` · `llm-token` (heuristic or optional `tiktoken` BPE) · `list-compare` · `list-convert` · `text-extract` · `text-clean` · `unicode-inspect` · `file-compare` · `code-diff` (7 languages: Rust/JS/TS/TSX/JSON/Python/Go) |
| **SQL, XML, Markdown & Dev (24)** | `sql-format` · `sql-bind` · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` · `code-format` (`oxc` / `malva` / HTML) · `semver-tool` · `env-diff` · `docker-compose` · `color-convert` (HEX/RGB/HSL/OKLCH/CMYK, Tailwind scales, WCAG) · `number-base` · `chmod-calc` · `math-bitwise` · `cheatsheet` (15 topics) · `xml-query` · `text-template` · `sql-transpile` · `keycode-info` · `benchmark` · `git-log-format` · `git-branch-name` · `package-diff` (Cargo/npm) · `human-readable` |
| **Time & Cron (5)** | `timestamp` · `timezone-convert` (IANA + DST) · `cron-explain` (Unix & Quartz/AWS) · `duration-sla` · `ical-tool` (RFC 5545 + `RRULE`) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7, ULID, NanoID, KSUID, Snowflake, ObjectId) · `id-inspect` · `password-gen` (BIP-39 EN/ZH) · `qr-generate` · `qr-decode` · `barcode-gen` · `svg-placeholder` · `image-inspect` (EXIF/GPS/ICC/strip/resize/AVIF) · `ascii-tree` · `gitignore-gen` · `meta-tags` · `lorem-gen` |
| **Tables & Data Analysis (10)** | `csv-query` · `csv-stats` · `csv-join` · `csv-diff` · `csv-pivot` · `excel-convert` · `parquet-viewer` (pure-Rust `parquet`, no Arrow) · `data-dedup` · `fixed-width` · `data-profile` |
| **Images & Design (10)** | `image-diff` · `image-compress` · `image-crop` · `image-palette` · `image-watermark` · `favicon-gen` · `svg-optimize` · `color-blindness` · `gradient-gen` · `css-shadow` |
| **Files & Documents (11)** | `path-convert` · `pdf-merge` · `pdf-split` · `pdf-inspect` · `pdf-to-image` · `docx-markdown` · `markdown-preview` · `archive-inspect` (ZIP/TAR/TAR.GZ/TAR.ZST) · `file-type` · `directory-diff` · `duplicate-files` |

</details>

---

## Embedding `ferkit-core` & Cargo Features

As a library crate, `ferkit-core` defaults to `full` (`all-tools` + `avif` + `tiktoken`). The `ferkit` CLI and `ferkit-gui` binaries default to `all-tools` (all **162 tools** preserved in **30 MiB / 50 MiB** binaries, leaving the 5.14 MB `tiktoken-rs` tables and ~1.5 MB `rav1e` AVIF encoder opt-in via `--features tiktoken`, `--features avif`, or `--features full-codecs`).

```toml
[dependencies]
# Embed only the JSON and Codec toolchains to keep compile times minimal
ferkit-core = { path = "crates/ferkit-core", default-features = false, features = ["json-data", "codec"] }
```

<details>
<summary><strong>Feature Matrix (17 domain & lightweight sub-features)</strong></summary>

| Feature | Scope | `ToolCategory` |
| :--- | :--- | :--- |
| `json-data` | 19 tools for JSON, YAML, TOML, CSV, Schema, and tables | `JsonData` |
| `crypto-auth` | 17 tools for X.509, JWT, SSH, hashing, symmetric crypto, passwords, and KDFs | `CryptoAuth` |
| `codec` | 21 tools for Base64, URL, Hex, HTML, Unicode, compression, Base encodings, email, and cookies | `Codec` |
| `network-web` | 15 tools for URL, HTTP, CIDR, DNS, HAR, DB connection strings, and phone numbers | `NetworkWeb` |
| `text-diff` | 18 tools for diffing, regex, glob, similarity, logs, CJK text, and LLM tokens | `TextDiff` |
| `format-dev` | 24 tools for SQL, XML, Markdown, code formatting, SemVer, Docker, Git, package diff, and cheatsheets | `FormatDev` |
| `time-schedule` | 5 tools for timestamps, timezones, Cron, SLA budgets, and iCalendar | `TimeSchedule` |
| `generate-media` | `generate-media-core` + `avif` (12 tools) | `Generator` |
| `generate-media-core` / `avif` | Lightweight generator subset without AVIF (`generate-media-core`) + opt-in `avif` export | `Generator` |
| `table-data` | `table-data-core` + `parquet-viewer` (10 tools) | `TableData` |
| `table-data-core` / `parquet-viewer` | Lightweight tabular subset + opt-in pure-Rust `parquet` viewer (no Arrow stack) | `TableData` |
| `image-design` | 10 tools for image diff, compression, cropping, watermarks, favicons, and CSS | `ImageDesign` |
| `file-docs` | `file-docs-core` + `pdf-render` (11 tools) | `FileDocs` |
| `file-docs-core` / `pdf-render` | Lightweight document/archive subset + opt-in raster PDF rendering (`hayro`) | `FileDocs` |
| `tiktoken` | Opt-in `tiktoken-rs` (`o200k_base` / `cl100k_base` exact BPE counting); included in `full` | — |
| `all-tools` | All 11 categories (162 tools) without `tiktoken` or `avif` (default for CLI & GUI binaries) | All 11 |
| `full` | `all-tools` + `avif` + `tiktoken` (default for `ferkit-core` library) | All 11 |

</details>

## Requirements (MSRV)

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`: Rust **1.89+**
- `ferkit-gpui`: Rust **1.100+** (`gpui-macros` from `gpui-kit 1.1` requires `str::trim_prefix_suffix`, stabilized in Rust 1.100)

## Workspace Layout & Quality Gates

<details>
<summary><strong>Repository structure</strong></summary>

```text
ferkit/
├── Cargo.toml                  # Workspace manifest (unsafe_code = "forbid", opt-level = "s" + Fat LTO + strip)
├── AGENTS.md / CLAUDE.md       # Contributor & AI-agent engineering invariants
├── rustfmt.toml / clippy.toml  # Formatting & disallowed-method lint guardrails
├── deny.toml / .cargo/audit.toml
├── .ferkit/recipes/            # 9 bundled v2 project recipes (*.json with assert gates)
├── skills/ferkit/SKILL.md      # Official Agent Skill (Claude Code / Cursor / Codex / Antigravity)
├── packaging/                  # Homebrew Formula & Cask, Scoop, and Winget v1.6.0 manifests
├── scripts/                    # check-style.py, verify-install.py, update-manifests.py, bundle-macos.sh, gen-icons.py
├── docs/                       # AGENT_GUIDE.md, RUST_STYLE_GUIDE.md, RELEASE.md, README.md
├── .github/workflows/          # ci.yml (3-OS tests, MSRV, style, cargo-deny/audit) & release.yml
└── crates/
    ├── ferkit-core/            # UI-independent engine: 162 tools (11 domain dirs), AirlockVault, Recipe v2, SmartDetector
    ├── ferkit-cli/             # `ferkit` CLI (setup/airlock/hook/scan/open/recipes/pipe) + 10-module `src/mcp/`
    ├── ferkit-gpui/            # `ferkit-gui` 120 Hz GPUI desktop app (5 locales, headless UI tests, launch handoff)
    └── ferkit-bench/           # Criterion benchmarks (all 11 categories, 64 KiB SmartDetector, Pipelines)
```

</details>

```bash
# Formatting, single-module import style guard, zero-warning Clippy & full tests
cargo fmt --all -- --check
python3 scripts/check-style.py
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Release binary end-to-end smoke check (Airlock, Recipe gate exit 3, Hook, SARIF scan, Setup, Open, GUI)
python3 scripts/verify-install.py target/release

# MSRV, benchmarks & supply-chain checks
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
cargo +1.100 check -p ferkit-gpui --all-targets
cargo bench -p ferkit-bench -- --test
cargo deny check bans licenses sources
cargo audit --deny warnings
```

- **Hard engineering invariants**: `#![forbid(unsafe_code)]` workspace-wide, zero production `.unwrap()`, zero poisoned-mutex recovery, strict offline execution (remote `$ref` fetching disabled in JSON Schema validation), `cargo-deny` + `cargo-audit` supply-chain gates, and automated 3-OS CI (`ubuntu-latest`, `macos-latest`, `windows-latest`).
- **Testing depth**: round-trip property tests (`roundtrip_proptests.rs`), edge-case and cancellation tests (`edge_cases.rs`), upstream differential regressions (`differential_regressions.rs`), Airlock & Recipe gate tests (`airlock.rs`, `recipe_gates.rs`), CLI/MCP v2–v3 integration tests (`cli_v2.rs`, `cli_v3.rs`, `mcp_v2.rs`), headless GPUI tests, and a 7-scene 120 Hz foreground `frame-bench` (`cargo run --locked --release -p ferkit-gpui --features frame-bench -- --frame-bench`).

## Documentation, Security & License

- **Documentation**: [Docs Index](./docs/README.md) · [Agent Guide](./docs/AGENT_GUIDE.md) · [Official Agent Skill](./skills/ferkit/SKILL.md) · [Rust Style Guide](./docs/RUST_STYLE_GUIDE.md) · [Contributing](./CONTRIBUTING.md) · [Release Guide](./docs/RELEASE.md) · [Changelog](./CHANGELOG.md)
- **Security**: Report vulnerabilities privately via GitHub Security Advisories as described in [SECURITY.md](./SECURITY.md).
- **License**: Dual-licensed under `MIT OR Apache-2.0` ([LICENSE-MIT](./LICENSE-MIT), [LICENSE-APACHE](./LICENSE-APACHE), [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)).
