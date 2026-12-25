# FerKit (`ferkit`)

**English** | [简体中文](./README.zh-CN.md)

**The Offline Privacy Airlock, Deterministic Verification Gatekeeper, 30 MiB Zero-Dependency Heavy Hands, and 120 Hz Visual Inspector for AI Coding Agents** — powered by 162 offline Rust tools.

**MIT / Apache-2.0 · macOS / Windows / Linux · `#![forbid(unsafe_code)]` · 100% Offline, Zero Telemetry · CLI + MCP Server + GPUI Desktop**

<p align="center">
  <img src="./assets/screenshots/01-openapi-diff-dark.png" alt="FerKit GPUI Desktop — OpenAPI 3.0 Breaking-Change Diff (Dark)" width="900" />
</p>

## Why FerKit in the AI Agent Era?

1. **Offline Privacy Airlock + Native Hooks**: Deterministically seal secrets in `.env*`, `*.har`, `*.pem`, `*.key`, and PII logs into `__FK_<KIND>_<NN>__` tokens backed by an AES-256-GCM local vault with `zeroize` key wiping (`ferkit_airlock_seal` / `ferkit_airlock_apply` + `ferkit airlock`). Native `PreToolUse`, `UserPromptSubmit`, and `git pre-commit` hooks (`ferkit hook`) block accidental secret reads/pastes and redirect agents through the Airlock so **raw secrets never enter LLM context across the entire read → edit → write loop**.
2. **Executable Deterministic Gates & SARIF Scan**: Run version-controlled [`.ferkit/recipes/*.json`](./.ferkit/recipes/) v2 pipelines (**9 bundled recipes**, including `openapi-breaking-gate` and `secret-leak-gate`) with declarative `assert` rules that return structured `gate: { passed, results }` in MCP and **exit code `3`** in CLI/CI — alongside repo-wide `ferkit scan` outputting GitHub Code Scanning **SARIF 2.1.0**.
3. **30 MiB Zero-Dependency Heavy Binary & Data Hands**: Give Claude Code, Cursor, Codex, and Claude Desktop byte-exact local execution across **162 offline tools** from a single **30 MiB** pure-Rust binary (`ferkit setup --client ... --with-hooks` one-command onboarding, `ferkit mcp --mode router` exposing just **8 compact meta-tools** to cut context tokens by >95% vs. 167 full tools, and least-privilege `PathSandbox`) — no Python, Node, `jq`, or ImageMagick required.
4. **120 Hz Visual Inspector Handoff**: Hand off auto-detected files, two-pane OpenAPI/code diffs, 100K-row CSVs, or project recipes straight from CLI or an agent session into the **50 MiB** 120 Hz GPUI desktop inspector via `ferkit open`.

### Capability Boundary: FerKit vs. LLM Reasoning

| Dimension | Hand to **FerKit** | Keep with **LLM Reasoning** |
| :--- | :--- | :--- |
| **Sensitive local files** (`.env*`, `*.har`, `*.pem`, `*.key`, PII logs/CSV, PDF) | Seal into `__FK_<KIND>_<NN>__` via AES-256-GCM Airlock, enforce via hooks, and unseal atomically on write | Edit and reason over the *sealed* text without ever seeing raw secrets |
| **Verification gates & secret scans** | Evaluate `.ferkit/recipes/*.json` v2 `assert` gates and repo-wide `ferkit scan` (SARIF 2.1.0, exit code `3`) | Triage gate failures and implement the code or contract fix |
| **Byte-exact transforms** (Base64/URL/Hex, hashes, HMAC, JSON5 repair, `jq`) | Deterministic, RFC-compliant output with zero hallucination | Choose *which* transform or query solves the problem |
| **Structured & binary files** (OpenAPI YAML, CSV/Excel/Parquet, PDF, images) | 30 MiB zero-dependency native Rust parsing, diffing, and profiling | Explain business impact of diffs or anomalies |
| **Complex visual inspection** | Hand off to the 120 Hz GPUI app via `ferkit open` | Summarize findings and guide next steps |
| **Networked / semantic work** | Out of scope (strictly offline by design) | Architecture, code refactoring, prose, live web research |

> See [Agent Integration, Airlock & Recipes Guide (`docs/AGENT_GUIDE.md`)](./docs/AGENT_GUIDE.md) and the [Official Agent Skill (`skills/ferkit/SKILL.md`)](./skills/ferkit/SKILL.md) for full integration patterns, security guardrails, and recipe documentation.

### One Engine (`ferkit-core`), Three Native Form Factors

- **Unix-pipe-friendly CLI (`ferkit`)**: `ferkit setup` one-command agent onboarding, `ferkit airlock seal|unseal|inspect|purge`, `ferkit hook install|check-tool-use|check-prompt|pre-commit`, `ferkit scan` (text/JSON/SARIF 2.1.0, exit code `3`), `ferkit open` (CLI/Agent → GPUI visual handoff with `SmartDetector` auto-detection), `ferkit recipes list|run` (v2 `assert` gates with exit code `3`, `--assert`, `--no-assert`, `-o` overrides, `--opt-env` secret injection), `ferkit pipe` (two-pane start & auto-chained binary attachments), `ferkit detect -f <file> --apply`, `stdin`/`stdout` raw binary pipes, repeatable `-f`/`--file` multi-file & directory inputs, `--right`/`--right-file`, `-O`/`--out <FILE>`, `--raw-binary`, `ferkit mcp print-config`, shell completions (`zsh|bash|fish`), structured `--output json`, and `FERKIT_LOG=info|debug`.
- **Native MCP Server (`ferkit mcp`)**: Exposes all **162 atomic tools + `ferkit_pipeline` + `ferkit_detect` + `ferkit_list_recipes` + `ferkit_airlock_seal` + `ferkit_airlock_apply` (167 tools total)** over JSON-RPC 2.0 `stdio` or zero-dependency local Streamable HTTP (`--http 127.0.0.1:8787`, loopback-only with `Origin` check and session cap). Supports **`--mode router`** (**8 compact meta-tools** with JSON-object `overrides`, `assertions`, `gate: { passed, results }`, and zero-leak Airlock), **`--profile <core|web|crypto|data|docs|minimal|full>`**, **`--categories`**, **`PathSandbox`** (zero disk reads by default; opt-in `--allow-dir` & atomic `--allow-write-dir` with SHA-256 digests), `.ferkit/recipes/` via MCP `prompts/list` & `prompts/get`, `_meta.progressToken`, non-blocking `notifications/cancelled`, `EmbeddedResource` + deduplicated `ImageContent`, and `ferkit mcp print-config --client claude-code|cursor|claude-desktop|codex|generic`.
- **Native GPUI + GPUI Kit 1.1 Desktop App (`ferkit-gui`)**: **5 locales** (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`) with cross-language fuzzy search, Settings (`Cmd+,`/`Ctrl+,`), pinned favorites (`★`) & recents, isolated multi-tab buffers with **LRU cache eviction** (3 active tabs), **sanitized local execution history** (30 entries, one-click promotion to Pipeline), **19 two-pane comparison views** with virtualized native Diff, smart **Swap & Flip**, drag-and-drop with multi-file attachment strip & background binary detection, **dedicated interactive views** (archive tree, directory diff, duplicate groups, PDF pagination, large Markdown outline, color palette, image slider/crop/watermark, regex capture table, cron builder, hex diff, structured diff Breaking filter, live keycode capture, virtualized JSON tree, 100K-row CSV grid), visual Pipeline builder auto-loading `.ferkit/recipes/*.json`, dark/light themes, and event-driven global hotkey clipboard detection.

## Desktop Showcase

| OpenAPI 3.0 Breaking-Change Diff (Dark) | Visual Recipe Pipeline & `.ferkit/recipes/` (Dark) |
| :---: | :---: |
| ![OpenAPI 3.0 Diff](./assets/screenshots/01-openapi-diff-dark.png)<br>Two-pane OpenAPI 3.0 compatibility diff with structured `2 breaking` filter (`1.83 ms`). | ![Recipe Pipeline](./assets/screenshots/02-pipeline-recipes-dark.png)<br>Running `env-security-audit` with 8 `.ferkit/recipes/` chips, equivalent `ferkit pipe` CLI, and live redacted JSON. |
| **Interactive JSON Tree (Dark)** | **Command Palette `Cmd+K` Fuzzy Search (Light)** |
| ![JSON Tree](./assets/screenshots/03-json-tree-dark.png)<br>Syntax-highlighted source paired with a virtualized JSON tree (`Select / Pointer / JSONPath / Copy value`). | ![Light Command Palette](./assets/screenshots/04-light-command-palette.png)<br>Light theme `Cmd+K` fuzzy search for `diff` (39 matches with highlighted characters) over CSS Color & WCAG preview. |

## Quickstart

### 1. One-Command Agent Onboarding, Privacy Airlock, Hooks & Deterministic Gates

Onboard Claude Code, Cursor, Codex, or Claude Desktop in one command — configuring **8-meta-tool MCP Router mode**, [`skills/ferkit/SKILL.md`](./skills/ferkit/SKILL.md), `PathSandbox`, and optional privacy hooks:

```bash
# One-command onboarding (claude-code | cursor | codex | claude-desktop)
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# Or install hooks standalone (PreToolUse, UserPromptSubmit, or git pre-commit)
ferkit hook install --client claude-code --dir .
ferkit hook install --client git-pre-commit --dir .

# Or print raw MCP client JSON / start local Streamable HTTP MCP
ferkit mcp print-config --client claude-code --mode router --allow-dir ./fixtures --allow-write-dir ./tmp/ferkit-out --recipes-dir .
ferkit mcp --http 127.0.0.1:8787 --mode router --recipes-dir .
```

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

Use the **Reversible Privacy Airlock**, **Executable Recipe Gates**, **Repo SARIF Scan**, and **120 Hz Visual Inspector Handoff** directly from CLI, CI, or MCP:

```bash
# Seal secrets into __FK_<KIND>_<NN>__ tokens (AES-256-GCM local vault) and unseal after editing
ferkit airlock seal -f .env.local --dotenv-keys --include-pii -O .env.sealed
ferkit airlock unseal -f .env.sealed --session <ID> -O .env.local
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>

# Discover & run any of the 9 bundled v2 project recipes (gate failures return exit code 3)
ferkit recipes list --dir .
ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit recipes run secret-leak-gate -f config.json
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=ApiResponse

# Repo-wide secret scan with GitHub Code Scanning SARIF 2.1.0 output (exit code 3 on findings)
ferkit scan . --format sarif -O ferkit-secrets.sarif

# Hand off to the 120 Hz GPUI visual inspector (omit TOOL to auto-detect via SmartDetector)
ferkit open -f capture.har
ferkit open openapi-diff -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
```

> All **9 bundled v2 recipes** (`secret-leak-gate`, `openapi-breaking-gate`, `har-triage`, `env-security-audit`, `json-to-rust-types`, `log-incident-triage`, `csv-clean-profile`, `payload-decode-format`, `doc-sanitize`) are documented with full examples in [`docs/AGENT_GUIDE.md`](./docs/AGENT_GUIDE.md). Use `--assert <EXPR>` / `--no-assert` to customize gate assertions, and `--opt-env [step|tool-id.]key=ENV_VAR` to inject secret options without touching shell history or Git.
>
> For `--mode all`, scope exposed tools with `--profile <core|web|crypto|data|docs|minimal|full>` or `--categories <slugs>`. The MCP server uses 1 worker thread by default; pass `--jobs 4` (1–8) for concurrent execution (queue cap: 32 pending requests, returning `-32000` when saturated).

### 2. CLI, Codegen, Webhook Verification & Pipelines

```bash
# List all 162 registered tools or inspect a single tool's JSON Schema
cargo run -p ferkit-cli -- tools list
cargo run -p ferkit-cli -- tools describe json-schema-gen

# Two-pane semantic JSON diff (emitting RFC 6902 JSON Patch)
cargo run -p ferkit-cli -- run json-diff '{"a":1,"b":2}' --right '{"a":1,"b":3,"c":4}' -o format=json-patch

# Multi-file & directory inputs: repeat -f/--file or pass a directory
cargo run -p ferkit-cli -- run pdf-merge -f a.pdf -f b.pdf -O merged.pdf
cargo run -p ferkit-cli -- run duplicate-files -f ./assets

# 64 KiB bounded binary magic-byte detection and one-step --apply execution
cargo run -p ferkit-cli -- detect -f ./archive.tar.zst --apply

# Infer a #[serde(rename)] Rust struct from any JSON payload
cargo run -p ferkit-cli -- run json-schema-gen -o target=rust-serde -o root_name=PaymentEvent \
  '{"orderId":"ord_01","type":"checkout.paid","amountCents":4900}'

# Constant-memory 64 KiB streaming SHA-256 / SM3 hash with -n to suppress trailing newline
cargo run -p ferkit-cli -- -n run hash --file ./Cargo.lock -o algorithm=sha256

# Verify a Stripe webhook signature locally (constant-time comparison; secret injected via env)
cargo run -p ferkit-cli -- run webhook-verify -o provider=stripe --opt-env secret=STRIPE_WEBHOOK_SECRET \
  '{"id":"evt_1","type":"checkout.session.completed"}'

# Generate a QR code PNG and write binary output directly to a file or raw stdout
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri -O qr.png
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri --raw-binary > qr.png

# Pipelines: auto-chain binary attachments or start from a two-pane tool via --right/--right-file
cargo run -p ferkit-cli -- pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"
cargo run -p ferkit-cli -- pipe "json-diff format=json-patch | json-format" '{"a":1}' --right '{"a":2}'

# Generate Zsh / Bash / Fish shell completions
cargo run -p ferkit-cli -- completions zsh > ~/.zfunc/_ferkit
```

> Note: `-f`/`--file` can be repeated for multi-file tools or pointed at a directory; `-o key=value` (and `1.key=val` / `tool-id.key=val` in `recipes run`) sets options; `--opt-env key=ENV_VAR` injects secrets from environment variables; `-O <FILE>` / `--out <FILE>` writes output to a file; `--raw-binary` streams raw binary bytes to stdout; and `ferkit detect -f <file> --apply` detects and runs the top-confidence tool in one step.

### 3. GPUI Desktop App (`ferkit-gui`) & macOS Bundling

```bash
# Run the GPUI desktop app in development mode
cargo run -p ferkit-gpui

# Build LTO release binaries and package a Retina Universal FerKit.app + DMG
./scripts/bundle-macos.sh
open dist/FerKit.app

# Optional: Developer ID signing + notarization (requires a configured notarytool keychain profile)
FERKIT_CODESIGN_IDENTITY="Developer ID Application: ..." \
FERKIT_NOTARY_PROFILE="ferkit-notary" ./scripts/bundle-macos.sh
```

Core desktop shortcuts (`Cmd`/`Option` on macOS, `Ctrl`/`Alt` on Windows/Linux):
- `Cmd+K` / `Ctrl+K`: Open the 162-tool fuzzy command palette (`↑`/`↓`, `Enter`, `Esc`, matched character highlights).
- `Cmd+T` / `Cmd+W`: Open a new isolated tab / close the active tab.
- `Cmd+O` / `Cmd+S` / **Drag & Drop**: Open or drop local text/binary files (`ToolInput::File`; two-pane tools accept 2 dropped files at once; multi-file tools such as `pdf-merge` show a **multi-file attachment strip** for drag-append, reorder, and removal without stuffing large Base64 payloads into the editor). Dropping a binary file onto a non-binary tool runs background smart detection and offers a one-click switch banner. Output saves asynchronously with language-matched extensions.
- **Smart Swap & Flip**: Feeds output back into input while automatically flipping paired tools (`base64-encode` ↔ `base64-decode`, `markdown-html` ↔ `html-to-markdown`) or direction options; two-pane tools provide one-click `Swap L⇄R`.
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`: Copy output / clear inputs & outputs / refresh clipboard smart detection.
- `Cmd+Shift+D` / `Ctrl+Shift+D`: Toggle Dark/Light theme (persisted atomically with window geometry, sidebar state, split ratios, favorites, pipeline steps, and non-secret tool options to `~/Library/Application Support/ferkit/state.json` on macOS, `%APPDATA%\ferkit\state.json` on Windows, and `~/.config/ferkit/state.json` on Linux).
- `Cmd+,` / `Ctrl+,`: Open Settings (language, theme, clipboard auto-detect, global hotkey preset, clear recents, reset tool options).
- `Cmd+Enter` / `Ctrl+Enter`: Execute the current tool or pipeline immediately.
- `Option+Space` (macOS/Linux) / `Ctrl+Alt+Space` (Windows, configurable): Event-driven global hotkey to summon the window and refresh the **Smart Detection** banner.

### Desktop Workspace Behavior & Interactive Views

- The first-run **Guide** can be reopened from the title bar to view examples and parameter docs for the active tool.
- Tabs maintain independent editors, undo stacks, workflow steps, and results, prompting before closing unsaved edits, while **LRU result-cache eviction** retains heavy caches only for the 3 most recently active tabs. **Sanitized local execution history** records up to 30 recent runs for one-click replay or promotion into a Pipeline step. Optional **Restore drafts and cursor positions** (disabled by default) stores edited text in plaintext inside local `state.json`; disabling it removes saved drafts on the next save.
- Text files larger than 16 MiB attach with a 16 KiB UI preview while full UTF-8 content streams in the background during execution. Editing the preview detaches the file.
- Long-running operations display elapsed time, pipeline step progress, and a **Cancel** control; stale results are discarded automatically.
- Pipeline steps support both form-based parameter editing and inline `key=value` syntax, and the Pipeline canvas automatically loads project recipes from `.ferkit/recipes/*.json`. Recipes import/export as JSON with schema-marked secret fields stripped on export.
- **Dedicated Interactive Views**:
  - **Files & Documents**: Archive directory tree with selective extraction, directory diff tree, duplicate file groups, PDF page-by-page navigation, and large Markdown chunked outline.
  - **Image & Design**: Extracted color palette swatches, before/after comparison slider & zoom, drag-to-crop overlay, watermark position/opacity/margin controls, and gradient/shadow preset bars.
  - **Dev & Diff**: `regex-test` capture-group table with source jump-back, `cron-explain` presets & field builder, `file-compare` hex diff navigation, `code-diff` / `openapi-diff` / `yaml-diff` structured change list with Breaking filter, `keycode-info` live keystroke capture, virtualized JSON tree, and 100K-row CSV data grid.

## Full Tool Catalog (162 Offline Tools Across 11 Categories)

<details>
<summary><strong>Click to expand all 162 built-in offline tools across 11 categories (including 19 two-pane tools)</strong></summary>

| Category | Built-in Tool IDs |
| :--- | :--- |
| **JSON & Data Formats (19)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (RFC 9535 JSONPath: `$..`/`[*]`/slices/filters & path listing) · `json-repair` (repairs JSON5/LLM/Python dicts, comments, single quotes, trailing commas) · `json-flatten` (flatten/unflatten/size breakdown) · `json-patch-apply` (atomic RFC 6902 Patch & RFC 7396 Merge Patch) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (schema-less MsgPack / CBOR / Protobuf Wire decoding) · `json-schema-gen` (infers Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` (`.env` ↔ JSON/YAML/TOML/Export/Docker with redaction) · `json-diff` (two-pane semantic JSON diff & RFC 6902 Patch) · `json-schema-validate` (two-pane offline Draft 4–2020-12 Schema validator) · `table-convert` (tables ↔ MD/ASCII/Unicode/HTML/SQL INSERT/CSV/TSV/JSON/LaTeX + Excel clipboard & transpose) · `php-serialize` (PHP `serialize()`/arrays ↔ JSON) · `i18n-convert` (Android XML / iOS `.strings` / Gettext `.po` / JSON) · `jsonl-convert` · `json-tree` · `json-mock` · `yaml-diff` |
| **Auth, Hashing & Certs (17)** | `x509-decode` (PEM cert chains / DER SSL) · `asn1-decode` (recursive ASN.1 BER/DER TLV & X.509 OID decoding via `asn1-rs` + `oid-registry`) · `ssh-key` (OpenSSH public keys/`known_hosts` fingerprints, Randomart & RFC 4716) · `jwt-decode` (algorithm-confusion-safe verification) · `jwt-sign` (12-algorithm JWT signing) · `saml-decode` (SAML 2.0 URL+Base64+Deflate decode & claims extraction) · `oauth-pkce` (OAuth 2.0 PKCE S256 generate/derive/verify & auth URL) · `secret-scan` (offline scan & redact AWS/GitHub/Stripe/JWT/private keys) · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, hash ID, HMAC, streaming) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / SM4-CBC with `zeroize` key wiping) · `totp` (RFC 6238 TOTP & RFC 4226 HOTP, `otpauth://totp/` & `otpauth://hotp/`) · `webhook-verify` (constant-time Stripe/GitHub/Slack/Standard Webhooks verification) · `keygen` (Ed25519/ECDSA/RSA keypairs) · `pem-jwk` (PEM ↔ JWK/JWKS & CSR) · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (21)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd with zip-bomb guard) · `base64-encode` · `base64-decode` (Data URI & MIME sniffing) · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` (full HTML5 named/numeric/hex entities) · `unicode-escape` · `unicode-unescape` · `string-escape` (JSON/Shell/SQL) · `base-codec` (Base32/58/62/Ascii85/Bech32/Bech32m) · `text-binary` (binary/decimal/hexdump/endianness swap) · `classic-cipher` (ROT13/47/Caesar/XOR/Morse/NATO) · `punycode-qp` (IDNA / Quoted-Printable RFC 2045 & RFC 2047) · `byte-codec` (Protobuf Varint/ZigZag, Base45, Rust/C/Python byte arrays, Data URI inspect) · `email-inspect` (RFC 5322 / MIME `.eml` parser & address normalization) · `cookie-parse` (RFC 6265 `Cookie` / `Set-Cookie` audit & builder) · `charset-convert` |
| **Network, URL & HTTP (15)** | `curl-parse` (cURL → 11 targets: JSON, `fetch`, `reqwest`, `requests`, `go-http`, `java-okhttp`, `kotlin`, `swift`, `axios`, `php`, `csharp`) · `url-parse` · `url-build` (sorted/encoded URL builder from KV or JSON) · `ip-cidr` (IPv4/IPv6 subnet calculator) · `ip-subnet-split` (CIDR splitting, overlap & containment checks) · `http-status` · `http-headers` (Cookie extraction & OWASP security header audit) · `user-agent` · `url-defang` (IOC defang, SafeLinks & UTM stripping) · `net-lookup` (IPv4 conversion, range merge, ULA, MAC OUI, MIME, ports) · `har-sanitize` (HAR secret redaction & slow-request breakdown) · `db-conn-str` (Postgres/MySQL/Redis/Mongo/SQLite connection strings) · `dns-records` (SPF/DMARC/DKIM/CAA parsing, IP→PTR & DMARC generator) · `openapi-diff` · `phone-format` (international/local phone parsing, region lookup, E.164/RFC 3966) |
| **Text, Regex & Diff (18)** | `text-diff` (Histogram/Myers) · `text-similarity` (two-pane Levenshtein/Dice/Jaccard/Cosine similarity) · `regex-test` (live highlights & replace with linear-time ReDoS safety) · `glob-test` (batch `.gitignore` / glob matcher) · `log-parse` (Nginx/Logfmt/NDJSON log parsing & aggregation) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` (CJK-Latin spacing, full/half-width, RMB uppercase, phrase-level Simplified/Traditional conversion & script stats) · `llm-token` (heuristic or exact `tiktoken` BPE counts, configurable pricing/context windows & overlapping chunks) · `list-compare` (two-pane set operations) · `list-convert` (batch convert to SQL `IN`, JSON, YAML, Rust, Python, Go) · `text-extract` (offline IOC/URL/Email/Hash/JWT/UUID extraction) · `text-clean` (strip ANSI, redact PII, remove zero-width chars) · `unicode-inspect` · `file-compare` · `code-diff` (structural diff across 7 languages: Rust/JS/TS/TSX/JSON/Python/Go) |
| **SQL, XML, Markdown & Dev (24)** | `sql-format` · `sql-bind` (two-pane MyBatis/JDBC `?`/`$1`/`:param` parameter binding & formatting with strict numeric validation and warnings) · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` (HTML/SVG → React JSX/TSX, SVG minification & CSS Data URI) · `code-format` (JS/TS/JSX/TSX via `oxc`, CSS/SCSS via `malva`, and HTML) · `semver-tool` (SemVer 2.0.0 parse/bump/sort & npm/Cargo range matching) · `env-diff` (two-pane `.env` diff & secret redaction) · `docker-compose` (`docker run` ↔ `compose.yaml`) · `color-convert` (`#HEX`/RGB/HSL/OKLCH/CMYK, Tailwind 50–950 scales & WCAG AA/AAA contrast) · `number-base` · `chmod-calc` · `math-bitwise` (expressions, bitwise ops, IEEE-754, unit conversion) · `cheatsheet` (15 offline topics: Git, Docker, K8s, jq, Nginx, Vim, tmux, SQL, Markdown, Regex, HTTP, Chmod, Cron, ASCII, ANSI) · `xml-query` · `text-template` · `sql-transpile` · `keycode-info` · `benchmark` (mean/median/stddev/P95/P99 comparison) · `git-log-format` · `git-branch-name` · `package-diff` (two-pane Cargo/npm dependency diff) · `human-readable` (numbers/bytes/durations/units format & parse) |
| **Time & Cron (5)** | `timestamp` (s/ms/µs/ns/ISO-8601, batch convert & deltas) · `timezone-convert` (IANA timezone & DST conversion) · `cron-explain` (5-field Unix & 6/7-field Quartz/AWS Cron) · `duration-sla` (ISO-8601/human durations, SRE SLA downtime budgets & transfer ETA) · `ical-tool` (RFC 5545 `.ics` parsing, `RRULE` expansion & event generation) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7, ULID, NanoID, KSUID, Snowflake, ObjectId) · `id-inspect` · `password-gen` (strong passwords, tokens, English/Chinese BIP-39 mnemonics & entropy audit) · `qr-generate` (Unicode/SVG/PNG/Wi-Fi, logo/colors/rounded corners) · `qr-decode` · `barcode-gen` (Code 128, Code 39, EAN-13, EAN-8, UPC-A, Data Matrix) · `svg-placeholder` · `image-inspect` (EXIF/GPS/orientation/exposure via `kamadak-exif`, ICC profile analysis, metadata stripping/resizing & AVIF export) · `ascii-tree` (path/indented directory trees & Unicode/ASCII box tables) · `gitignore-gen` (offline `.gitignore`/`.dockerignore` composer for 15+ stacks) · `meta-tags` (SEO Meta, Open Graph, Twitter Card, JSON-LD, `robots.txt`) · `lorem-gen` (placeholder copy & mock user JSON) |
| **Tables & Data Analysis (10)** | `csv-query` · `csv-stats` · `csv-join` · `csv-diff` · `csv-pivot` · `excel-convert` · `parquet-viewer` · `data-dedup` · `fixed-width` · `data-profile` |
| **Images & Design (10)** | `image-diff` · `image-compress` · `image-crop` · `image-palette` · `image-watermark` · `favicon-gen` · `svg-optimize` · `color-blindness` · `gradient-gen` · `css-shadow` |
| **Files & Documents (11)** | `path-convert` (Windows/Unix/File URI/UNC path conversion) · `pdf-merge` · `pdf-split` · `pdf-inspect` · `pdf-to-image` · `docx-markdown` · `markdown-preview` · `archive-inspect` (ZIP/TAR/TAR.GZ/TAR.ZST) · `file-type` (magic-byte format detection) · `directory-diff` (two-pane directory comparison) · `duplicate-files` (duplicate detection & reclaimable space estimate) |

</details>

## Installation & Upgrades

Download prebuilt binaries from [Releases](https://github.com/AllureCurtain/ferkit/releases) and verify downloads against the release's `SHA256SUMS.txt`. To build from source instead, run `cargo build --locked --release -p ferkit-cli -p ferkit-gpui` from the repository root (`target/release/`).

- **macOS (Universal arm64 + x86_64)**: Open the Universal DMG and drag `FerKit.app` into `/Applications`. The bundled CLI is located at `/Applications/FerKit.app/Contents/MacOS/ferkit`; a standalone universal CLI tarball (`ferkit-*-macos-universal.tar.gz`) is also provided.
- **Windows x64**: Run the per-user MSI installer (reopen your terminal to use `ferkit` on `PATH`), or extract the portable ZIP archive. Uninstall MSI installations via Windows **Installed Apps**.
- **Linux x64**: Make the `AppImage` executable and launch it, or extract the `.tar.gz` archive and run `./ferkit-gui` and `./ferkit`. The desktop app requires a graphical session and a working GPU driver.
- **Package Manager Manifests (`packaging/`)**: Ready-to-publish templates are maintained under `packaging/` for **Homebrew** (`packaging/homebrew/ferkit.rb` CLI Formula & `packaging/homebrew/ferkit-cask.rb` macOS Cask), **Scoop** (`packaging/scoop/ferkit.json`), and **Winget** (`packaging/winget/AllureCurtain.FerKit*.yaml`, v1.6.0 schema). After a release builds `SHA256SUMS.txt`, refresh all versions and SHA-256 digests in one step via `python3 scripts/update-manifests.py --version <VERSION> --checksums path/to/SHA256SUMS.txt` (supports `--dry-run`).
- **Upgrades & Offline Privacy**: Quit the running app before installing a newer MSI or replacing the bundle. The optional **Check for Updates** button in Settings queries the GitHub Releases API on demand and opens the download page when a newer release exists; startup update checks are disabled by default. All tool execution, clipboard detection, recipes, and drafts run strictly locally.

## Requirements (MSRV)

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`: Rust **1.89+**
- `ferkit-gpui` (GPUI desktop app): Rust **1.100+** (`gpui-macros` from `gpui-kit 1.1` uses `str::trim_prefix_suffix`, stabilized in Rust 1.100)

## Cargo Features (Domain Subsetting for `ferkit-core`)

As a library crate, `ferkit-core` defaults to `full` (`all-tools` + `avif` + `tiktoken`). The `ferkit-cli` and `ferkit-gpui` binaries default to `all-tools` (all **162 tools** preserved with leaner **30 MiB / 50 MiB** binaries: `llm-token` uses offline heuristic counting and `image-inspect` supports PNG/JPEG/WebP/GIF/BMP). To include exact `tiktoken` BPE tables or `avif` encoding when building CLI/GUI from source, pass `--features tiktoken`, `--features avif`, or `--features full-codecs`.

| Feature | Description | `ToolCategory` |
| :--- | :--- | :--- |
| `json-data` | 19 tools for JSON, YAML, TOML, CSV, Schema, and tables | `JsonData` |
| `crypto-auth` | 17 tools for X.509, JWT, SSH, hashing, symmetric crypto, passwords, and KDFs | `CryptoAuth` |
| `codec` | 21 tools for Base64, URL, Hex, HTML, Unicode, compression, Base encodings, email, and cookies | `Codec` |
| `network-web` | 15 tools for URL, HTTP, CIDR, DNS, HAR, DB connection strings, and phone numbers | `NetworkWeb` |
| `text-diff` | 18 tools for diffing, regex, glob, similarity, logs, CJK text, and LLM tokens | `TextDiff` |
| `format-dev` | 24 tools for SQL, XML, Markdown, code formatting, SemVer, Docker, Git, package diff, and cheatsheets | `FormatDev` |
| `time-schedule` | 5 tools for timestamps, timezones, Cron, SLA budgets, and iCalendar | `TimeSchedule` |
| `generate-media` | 12 tools for IDs, passwords, QR, barcodes, SVG, image EXIF, and generators (`generate-media-core` + `avif`) | `Generator` |
| `generate-media-core` / `avif` | Lightweight `generate-media` subset without AVIF encoding (`generate-media-core`), plus opt-in `avif` image export | `Generator` |
| `table-data` | 10 tools for CSV, Excel, Parquet, fixed-width files, and data profiling (`table-data-core` + `parquet-viewer`) | `TableData` |
| `table-data-core` / `parquet-viewer` | Lightweight CSV/Excel/fixed-width/profiling subset without Parquet (`table-data-core`), plus opt-in `parquet-viewer` using pure-Rust `parquet` (no Apache Arrow stack) | `TableData` |
| `image-design` | 10 tools for image diff, compression, cropping, watermarks, favicons, and CSS | `ImageDesign` |
| `file-docs` | 11 tools for PDF, DOCX/Markdown, archives, file type detection, path conversion, directory diff, and dedup (`file-docs-core` + `pdf-render`) | `FileDocs` |
| `file-docs-core` / `pdf-render` | Lightweight PDF/DOCX/archive/file-ops subset without raster PDF rendering (`file-docs-core`), plus opt-in `pdf-render` (`hayro`) | `FileDocs` |
| `tiktoken` | Optional `tiktoken-rs` (`o200k_base` / `cl100k_base` exact BPE tokenization); included in `full` | — |
| `all-tools` | All 11 domain categories (162 tools) without the 5.14 MB `tiktoken-rs` tables or ~1.5 MB `avif`/`rav1e` encoder (default for `ferkit-cli` & `ferkit-gpui`) | All 11 |
| `full` | `all-tools` + `generate-media` (`avif`) + `tiktoken` (default for `ferkit-core` library) | All 11 |

```toml
[dependencies]
# Embed only JSON and Codec toolchains to keep compile times and dependencies minimal
ferkit-core = { path = "crates/ferkit-core", default-features = false, features = ["json-data", "codec"] }
```

```bash
cargo check -p ferkit-core --no-default-features --features json-data,codec
cargo check -p ferkit-core --no-default-features --features text-diff   # llm-token falls back to heuristic estimation without tiktoken
```

## Workspace Architecture

```text
ferkit/
├── Cargo.toml                    # Workspace manifest (unsafe_code = "forbid", opt-level = "s" + Fat LTO + strip release profile)
├── rustfmt.toml                  # Shared Rust formatting rules
├── deny.toml                     # cargo-deny license, source, and duplicate crate policy
├── .cargo/audit.toml             # cargo-audit ignore policy (offline/unmaintained advisories only)
├── .ferkit/recipes/              # 9 out-of-the-box versioned v2 project recipes (*.json with assert gates)
├── skills/ferkit/SKILL.md        # Official Agent Skill (Claude Code / Cursor / Codex / Antigravity)
├── docs/
│   ├── README.md                 # Documentation index
│   ├── AGENT_GUIDE.md            # Privacy Airlock, hooks, MCP/CLI/Skill integration & 9-recipe catalog
│   └── RELEASE.md                # Release dry-run, signing hooks & package-manager manifest updates
├── CONTRIBUTING.md               # Guide to adding a new tool and running checks
├── SECURITY.md                   # Offline security boundaries and private vulnerability reporting
├── scripts/gen-icons.py          # SVG source -> PNG / .icns / .ico generator
├── scripts/bundle-macos.sh       # Universal FerKit.app + DMG bundler (ad-hoc or Developer ID + notarization hooks)
├── assets/icons/                 # Official SVG source and generated PNG/.icns/.ico icons
├── assets/screenshots/           # High-DPI Retina desktop showcase screenshots (dark & light)
├── wix/ferkit.wxs                # Windows per-user MSI installer definition (WiX)
├── LICENSE-MIT / LICENSE-APACHE
├── THIRD_PARTY_NOTICES.md        # Third-party open-source notices and attributions
├── .github/workflows/ci.yml      # macOS / Windows / Linux fmt, clippy, tests, MSRV, cargo-deny & cargo-audit
├── .github/workflows/release.yml # Tag-triggered v* release builds (DMG, MSI/ZIP, AppImage/tar.gz + SHA256SUMS)
└── crates/
    ├── ferkit-core/              # Pure-Rust core engine (zero UI deps: 162 tools in 11 domain modules, Schema, SmartDetector, Pipeline, Rope)
    │   └── src/tools/
    │       ├── json_data/        # JsonData tools
    │       ├── codec/            # Codec tools
    │       ├── crypto_auth/      # CryptoAuth tools
    │       ├── network_web/      # NetworkWeb tools
    │       ├── text_diff/        # TextDiff tools
    │       ├── format_dev/       # FormatDev tools
    │       ├── time_schedule/    # TimeSchedule tools
    │       ├── generate_media/   # Generator tools
    │       ├── table_data/       # TableData tools (pure-Rust parquet, no Arrow stack)
    │       ├── image_design/     # ImageDesign tools
    │       ├── file_docs/        # FileDocs tools
    │       ├── samples.rs / util.rs / mod.rs
    ├── ferkit-cli/               # `ferkit` CLI (`setup`, `airlock`, `hook`, `scan`, `open`, `recipes`, `pipe`) + modular `src/mcp/` (router with 8 meta-tools, profiles, PathSandbox, Streamable HTTP) + `ferkit completions`
    ├── ferkit-gpui/              # `ferkit-gui` GPUI desktop app (modular workspace, favorites, multi-tab LRU isolation, 2-pane native diff, dedicated interactive views, visual Pipeline, headless tests, 5-locale YAML)
    └── ferkit-bench/             # Criterion benchmark suite (all 11 categories, SmartDetector 64 KiB sampling, Pipeline chains)
```

## Quality Assurance, Benchmarks & Releases

```bash
# Formatting, zero-warning Clippy, and full workspace tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Release binary smoke verification (Python 3.11+, isolated workspace)
python3 scripts/verify-install.py target/release

# Foreground frame-rate benchmark (7 scenes; keep the window visible and focused)
cargo run --locked --release -p ferkit-gpui --features frame-bench -- --frame-bench

# MSRV checks (CI also verifies ferkit-gpui @ 1.100)
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
cargo +1.100 check -p ferkit-gpui --all-targets

# Property tests, differential/contract regressions, and Criterion benchmarks
cargo test -p ferkit-core --test roundtrip_proptests --test edge_cases --test differential_regressions --test core_v2_contracts --test tools_depth
cargo test -p ferkit-cli --test cli_v2 --test mcp_v2
cargo bench -p ferkit-bench
cargo bench -p ferkit-bench -- --test   # Fast CI smoke-run of all benchmarks

# Supply-chain license, source, and advisory gates (requires cargo-deny & cargo-audit)
cargo deny check bans licenses sources
cargo audit --deny warnings
```

- **Test & Property Coverage**: `roundtrip_proptests.rs` verifies all 8 `inverse_tool_id` pairs and codec round-trips; `edge_cases.rs` covers empty inputs, 1 MiB cooperative cancellation, 5000-level nested JSON, invalid UTF-8 files, Unicode surrogates, RTL/zero-width characters, DST boundaries, linear-time ReDoS safety, and malformed decoder inputs; `differential_regressions.rs` validates upstream differential matrices (OpenAPI `oasdiff` rules, 7-language structural code diff, tabular analytics, and SVG preservation); `core_v2_contracts.rs`, `tools_depth.rs`, `cli_v2.rs`, and `mcp_v2.rs` cover v2 multi-file/directory/sandbox/router/HTTP/recipe contracts.
- **CI Gates**: `.github/workflows/ci.yml` runs formatting, zero-warning Clippy, core/CLI/MCP tests, headless GPUI tests, Windows atomic config persistence tests, MSRV checks (`1.89` / `1.100`), and `cargo-deny` + `cargo-audit` across macOS, Windows, and Linux.
- **Foreground Frame-Rate Benchmark**: Running `frame-bench` on a 120 Hz display warms up 60 frames and samples 360 frames across **7 foreground 120 Hz scenes** — workspace redraw, 10,000-item JSON scrolling, continuous typing, command palette search, 20,000-row CSV grid scrolling, 2,000-node JSON tree view, and >260 KiB large Markdown preview — reporting FPS, frame-interval percentiles, and CPU paint time. On macOS, prefix with `MTL_HUD_ENABLED=1 MTL_HUD_LOG_ENABLED=1` to inspect Metal presentation timings.
- **Release Pipeline**: `.github/workflows/release.yml` builds macOS Universal DMG & CLI tarball, Windows MSI (WiX) & ZIP, and Linux x64 AppImage & tar.gz (built on Ubuntu 22.04 for glibc 2.35+ compatibility), verifies install/upgrade/launch smoke tests, and publishes `SHA256SUMS.txt` on `v*` tags (with `workflow_dispatch` dry-run support).
- **Engineering Guardrails**: Workspace-wide `#![forbid(unsafe_code)]`; offline execution with zero telemetry (remote `$ref` fetching disabled in JSON Schema validation); `#![cfg_attr(not(test), deny(clippy::unwrap_used))]` in production code; backward-compatible tool IDs, options, and JSON output schemas; secret options are never written to persistent config.

### Compatibility & Behavior Notes

- `Tool::id()`, option names, and existing structured JSON fields remain backward compatible. Recent additions include `tokenizer`, `exact`, `heuristic_tokens`, and custom pricing/context options on `llm-token`; `mode`, `type`, `counter`, `uri`, `issuer`, `account`, and `otpauth://hotp/` on `totp`; `warnings` on `sql-bind`; and `has_exif` / full `exif` tags on `image-inspect`.
- RFC-aligned normalization details: Quoted-Printable decoding normalizes to CRLF line endings, negative Cookie `Max-Age` clamps to `0`, email addresses normalize to `Name <addr>`, and `base-codec` includes `bech32m`.
- `ferkit-core` tool modules are organized by domain under `tools::{json_data, codec, crypto_auth, network_web, text_diff, format_dev, time_schedule, generate_media, table_data, image_design, file_docs}` with `pub use` re-exports; `ToolRegistry::with_builtin_tools()` and all tool IDs are unchanged.

## Security Policy & License

- See [SECURITY.md](./SECURITY.md) for offline security boundaries and private vulnerability reporting.
- Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](./LICENSE-MIT) and [LICENSE-APACHE](./LICENSE-APACHE)).
