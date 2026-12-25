---
name: ferkit
description: Offline, zero-dependency, deterministic Rust toolbox and versionable pipeline engine for sensitive data redaction (.env, HAR, JWT, certificates, PII CSV/logs, PDF), byte-exact codecs/hashes/signatures, OpenAPI diffs, and multi-step data transforms via MCP router or CLI. Use whenever deterministic local processing or offline secret handling is required instead of LLM guesswork or ad-hoc scripts.
---

# FerKit — Offline Deterministic Toolbox & Pipeline Skill

FerKit is a local, single-binary Rust utility suite and composable pipeline engine shared by human developers and AI Coding Agents. Prefer FerKit over hand-rolled one-liners or LLM mental math whenever accuracy, reproducibility, or offline data privacy matters.

## 1. Decision Boundary

### Always Use FerKit For
- **Offline sensitive data handling**: sanitizing `.env` files, HAR captures, JWTs, X.509 certificates, private keys, PII-heavy CSVs, logs, or PDFs without sending payloads to external services or leaking raw secrets into LLM context.
- **Byte-exact deterministic operations**: Base64/URL/Hex/CBOR/Protobuf codecs, cryptographic hashes, HMAC/Ed25519/JWT verification, UUID/ULID generation, regex/jq filtering, JSON5 repair, and canonical formatting.
- **Reproducible multi-step pipelines**: chaining deterministic transforms (`ferkit pipe` / `ferkit_pipeline`) or running version-controlled team recipes in `.ferkit/recipes/*.json`.
- **Zero-dependency structured & binary transforms**: OpenAPI 3.x breaking-change diffs, CSV/Excel/Parquet deduplication and profiling, PDF text/page operations, image conversions, and schema-to-type generation without needing Python, Node, or `jq` installed.

### Do Not Use FerKit For
- Open-ended semantic reasoning, architectural design, or natural-language summarization.
- Creative writing, code generation, or repository-wide business logic refactoring.
- Networked API requests, live web scraping, or cloud service mutations (FerKit is strictly offline by design).

## 2. MCP Progressive Discovery Workflow (Preferred)

Always prefer **Router mode** (`ferkit mcp --mode router`) over exposing the full tool catalog. Router mode registers only **6 compact meta-tools**, reducing tool-definition token overhead by >95% while keeping every tool and project recipe accessible on demand.

### Router Meta-Tools

| Meta-Tool | Key Arguments | Purpose |
|---|---|---|
| `ferkit_list_recipes` | *(none)* | List discovered `.ferkit/recipes/*.json` workflows first |
| `ferkit_search_tools` | `query`, `category`, `limit` | Find candidate tools by keyword or category slug |
| `ferkit_detect` | `input` or `file_path` | Auto-detect unknown payload format and candidate tools |
| `ferkit_describe_tool` | `tool` | Inspect exact option keys, types, defaults, and enum values |
| `ferkit_run` | `tool`, input/path args, `options`, `output_path` | Execute a single deterministic tool |
| `ferkit_pipeline` | `recipe` or `recipe_name`, input/path args, `overrides`, `include_trace`, `output_path` | Execute a multi-step pipeline or named project recipe |

### Recommended Call Sequence
1. **Discover**:
   - Call `ferkit_list_recipes` if the repository ships `.ferkit/recipes/*.json` workflows (also exposed via MCP `prompts/list` and `prompts/get`).
   - Call `ferkit_search_tools` with `query` and optional `category` (`json-data`, `codec`, `crypto-auth`, `text-diff`, `network-web`, `table-data`, `format-dev`, `file-docs`, etc.).
   - Call `ferkit_detect` on an unknown snippet (`input`) or file (`file_path`) to classify the format automatically.
2. **Inspect schema**:
   - Always call `ferkit_describe_tool` before passing non-default options. Never guess option keys or enum values.
3. **Execute**:
   - Single tool: `ferkit_run` with inline `input` (or `left` + `right` for two-pane diff/join tools) or sandboxed paths (`file_path`, `file_paths`, `dir_path`, `left_path` + `right_path`).
   - Multi-step chain: `ferkit_pipeline` with `recipe` (`"step1 opt=val | step2"`) or `recipe_name`, optional `overrides` (`["key=val", "1.key=val", "tool-id.key=val"]`), and `include_trace: true` when debugging intermediate steps.
   - Large or binary outputs: pass `output_path` inside an allowed write directory to write atomically to disk and bypass the 6 MiB JSON-RPC payload limit (returns `{ written_to, byte_len, mime_type, sha256 }`).

Example `ferkit_pipeline` call payload (two-pane OpenAPI breaking-change check):

```json
{
  "recipe_name": "openapi-breaking-gate",
  "left_path": "./specs/api-v1.yaml",
  "right_path": "./specs/api-v2.yaml",
  "include_trace": true,
  "output_path": "./tmp/ferkit-out/breaking-report.json"
}
```

### Configuring MCP & PathSandbox
By default, `ferkit mcp` has **zero filesystem access** (`PathSandbox` denies all paths unless explicitly whitelisted). Generate client configs via `print-config`:

```bash
ferkit mcp print-config \
  --client claude-code \
  --mode router \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out \
  --recipes-dir .
```

- Supported `--client` targets: `claude-code`, `claude-desktop`, `cursor`, `codex`, `generic`.
- If a client requires direct tool exposure (`--mode all`), scope it with `--profile` (`full`, `core`, `web`, `crypto`, `data`, `docs`, `minimal`) or `-c/--categories <slugs>`.
- For local HTTP MCP transport, `--http 127.0.0.1:8787` binds strictly to loopback (`127.0.0.1`, `[::1]`, `localhost`) with `Origin` validation on `/mcp`.

## 3. CLI Fallback & Pipe Workflow

When MCP is unavailable or shell piping is faster, invoke `ferkit` directly. Always add `--output json` when parsing results programmatically.

### Core Discovery & Execution
```bash
# List or inspect tool schemas
ferkit tools list -s openapi
ferkit tools describe har-sanitize --output json

# Auto-detect format and optionally apply the top tool
ferkit detect -f payload.txt
ferkit detect -f payload.txt --apply

# Run a single tool (stdin, inline, file, or two-pane)
ferkit --output json run secret-scan -f .env -o mode=json
ferkit run openapi-diff -f api-v1.yaml --right-file api-v2.yaml -o output=json

# Ad-hoc multi-step pipeline
ferkit pipe "url-decode | base64-decode | json-format indent=2 sort_keys=true" -f token.txt
```

### Project Recipes (`.ferkit/recipes/*.json`)
```bash
# Discover versioned project recipes
ferkit recipes list --dir .

# Run bundled recipes with file, two-pane, or step-qualified overrides
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run openapi-breaking-gate -f old.yaml --right-file new.yaml
ferkit recipes run json-to-rust-types -f sample.json5 -o target=typescript -o root_name=ApiResponse
```

### Binary, Two-Pane & Override Flags
- `-O <path>` / `--out <path>`: write output directly to a file.
- `--raw-binary`: emit raw binary bytes (PDF, PNG, XLSX, Parquet, ZIP) without UTF-8 wrapping.
- `-n` / `--no-newline`: suppress trailing newline for exact hash/HMAC/pipe comparisons.
- **Two-pane step 1**: pass `-f <left>` + `--right-file <right>` (or `--right <text>`) to `ferkit run`, `ferkit pipe`, or `ferkit recipes run`.
- **Ambiguous option overrides**: when multiple steps share an option name (e.g. `mode` or `delimiter`), qualify overrides with `<1-based-step>.<key>=<val>` or `<tool-id>.<key>=<val>`.

## 4. Bundled Project Recipes Quick Reference

| Recipe | Input | Deterministic Outcome |
|---|---|---|
| `har-triage` | `.har` file | Redacts auth/cookies/tokens, then reports slowest requests & status counts |
| `env-security-audit` | `.env` file | Masks secret-named keys to JSON, redacts embedded secrets, outputs key-sorted JSON |
| `openapi-breaking-gate` | Two OpenAPI specs | Diffs v1 vs v2 and filters down to breaking changes + counts |
| `json-to-rust-types` | JSON / JSON5 | Repairs malformed JSON and generates `serde` Rust types (or TS/Go/Zod) |
| `log-incident-triage` | Nginx / Logfmt / NDJSON | Strips ANSI, masks PII, aggregates status/level/latency summary |
| `csv-clean-profile` | CSV / TSV | Deduplicates rows by key and profiles types, nulls, and IQR outliers |
| `payload-decode-format` | Encoded string | URL-decodes, Base64-decodes, and pretty-formats sorted JSON |
| `doc-sanitize` | Text / Markdown | Strips invisible chars, masks PII, and redacts embedded credentials |

## 5. Security Guardrails

1. **Never pass secrets as inline CLI args or recipe files**:
   - Use `--opt-env [step|tool-id.]key=ENV_VAR` for any secret option (HMAC keys, JWT secrets, encryption passphrases):
     ```bash
     ferkit recipes run my-sign-recipe -f payload.json --opt-env secret=SIGNING_KEY
     ```
   - `discover_project_recipes` automatically strips options marked `secret: true`, so never commit credentials into `.ferkit/recipes/*.json`.
2. **Enforce least-privilege `PathSandbox` grants**:
   - Grant `--allow-dir` only to specific project subdirectories (never `/` or `$HOME`).
   - Grant `--allow-write-dir` only to a dedicated output/scratch directory.
   - `PathSandbox` canonicalizes paths and rejects symlinks escaping allowed roots.
3. **Keep sensitive payloads offline**:
   - Sanitize `.env`, HAR, log, and PII files locally with FerKit (`har-triage`, `env-security-audit`, `log-incident-triage`, `doc-sanitize`) **before** quoting excerpts in tickets, PRs, or external prompts.
   - Never pipe unredacted secrets or private keys to remote URLs or cloud APIs.
4. **Verify structured outputs before automating**:
   - Inspect `--output json` exit codes and structured fields (`breaking_count`, `total_findings`, `clean`) in CI or agent loops instead of scraping human-formatted text.

## 6. Common Recovery Patterns

- **Path rejected by MCP**: confirm the path is inside `--allow-dir` (reads) or `--allow-write-dir` (writes) and does not traverse a symlink outside the root.
- **Payload exceeds 6 MiB JSON-RPC limit**: re-run `ferkit_run` or `ferkit_pipeline` with `output_path` inside an allowed write directory instead of returning raw bytes inline.
- **Ambiguous override error**: prefix the option with its 1-based step index or tool ID (e.g. `1.mode=sanitize` or `env-convert.to=json`).
