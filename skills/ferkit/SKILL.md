---
name: ferkit
description: Offline Privacy Airlock, Deterministic Verification Gatekeeper, 30 MiB Zero-Dependency Heavy Hands (162 offline tools), and 120 Hz GPUI Visual Inspector for AI Coding Agents. Use via MCP router (8 meta-tools) or CLI whenever you need zero-leak secret sealing/editing (.env, HAR, PEM, PII), executable recipe gates & SARIF secret scans, byte-exact codecs/diffs/binary transforms, or visual inspection handoff (`ferkit open`).
---

# FerKit — Offline Privacy Airlock, Verification Gatekeeper & Deterministic Hands

FerKit is a single-binary, zero-dependency, 100% offline Rust engine shared by AI Coding Agents and human developers. It gives agents four deterministic superpowers backed by 162 offline tools:

1. **Offline Privacy Airlock & Native Hooks**: Deterministically seal secrets into `__FK_<KIND>_<NN>__` tokens backed by an AES-256-GCM local vault, edit the sealed text safely, and atomically unseal back to disk so raw secrets never enter LLM context.
2. **Executable Deterministic Gates & SARIF Scan**: Run version-controlled `.ferkit/recipes/*.json` v2 pipelines with `assert` rules and repo-wide `ferkit scan` (SARIF 2.1.0), returning structured `gate: { passed, results }` in MCP and exit code `3` in CLI/CI.
3. **30 MiB Zero-Dependency Heavy Hands**: Execute 162 byte-exact codecs, crypto/JWT/X.509 checks, OpenAPI/code diffs, CSV/Excel/Parquet profiling, and PDF/image transforms natively in Rust without Python, Node, `jq`, or ImageMagick.
4. **120 Hz Visual Inspector Handoff**: Hand off complex diffs, recipes, or binary files directly from CLI/Agent to the native GPUI desktop inspector (`ferkit open`).

## 1. Decision Boundary

### Always Use FerKit For
- **Zero-leak sensitive file editing & inspection**: sealing `.env*`, `*.har`, `*.pem`, `*.key`, JWTs, PII logs/CSVs, or PDFs with `ferkit_airlock_seal` before reading, and writing changes back with `ferkit_airlock_apply` so raw secrets never touch LLM context.
- **Executable verification gates & secret scanning**: running `.ferkit/recipes/*.json` v2 gates (`openapi-breaking-gate`, `secret-leak-gate`, etc.) and repo-wide `ferkit scan` (text/JSON/SARIF 2.1.0) before committing, merging, or sharing artifacts.
- **Byte-exact deterministic operations**: Base64/URL/Hex/CBOR/Protobuf codecs, cryptographic hashes, HMAC/Ed25519/JWT verification, UUID/ULID generation, regex/jq filtering, JSON5 repair, and canonical formatting.
- **Zero-dependency structured & binary transforms**: OpenAPI 3.x diffs, 7-language structural code diffs, CSV/Excel/Parquet deduplication and profiling, PDF merge/split/inspect, image conversions, and schema-to-type generation.
- **Human visual handoff**: launching `ferkit open` when a human should inspect a large diff, JSON tree, 100K-row CSV, or recipe pipeline visually in the 120 Hz GPUI app.

### Do Not Use FerKit For
- Open-ended semantic reasoning, architectural design, or natural-language summarization.
- Creative writing, feature implementation, or repository-wide business logic refactoring.
- Networked API requests, live web scraping, or cloud service mutations (FerKit is strictly offline by design).

## 2. MCP Progressive Discovery Workflow (Preferred)

Always prefer **Router mode** (`ferkit mcp --mode router`) over exposing the full tool catalog. Router mode registers only **8 compact meta-tools**, reducing tool-definition token overhead by >95% compared to the 167 full MCP tools while keeping every tool, recipe gate, and Airlock operation accessible on demand.

### Router Meta-Tools (8 Total)

| Meta-Tool | Key Arguments | Purpose |
|---|---|---|
| `ferkit_list_recipes` | *(none)* | List discovered `.ferkit/recipes/*.json` v2 workflows (`description`, `when_to_use`, `inputs`, `assertions`) |
| `ferkit_search_tools` | `query`, `category`, `limit` | Find candidate tools by keyword or category slug |
| `ferkit_detect` | `input` or `file_path` | Auto-detect unknown payload format and candidate tools |
| `ferkit_describe_tool` | `tool` | Inspect exact option keys, types, defaults, and enum values |
| `ferkit_run` | `tool`, input/path args, `options` (object), `output_path` | Execute a single deterministic tool |
| `ferkit_pipeline` | `recipe` or `recipe_name`, input/path args, `overrides` (JSON object), `assertions` (string array), `skip_assertions`, `include_trace`, `output_path` | Execute a multi-step pipeline or named recipe v2 and evaluate `assert` rules (`gate: { passed, results }`) |
| `ferkit_airlock_seal` | `input` or sandboxed `file_path`, `session_id`, `include_pii`, `include_dotenv_keys` | Deterministically seal secrets into `__FK_<KIND>_<NN>__` tokens in an AES-256-GCM local vault; NEVER returns raw secrets |
| `ferkit_airlock_apply` | `session_id`, `input`, required sandboxed `output_path` | Unseal tokens locally in Rust and atomically write the restored file to `output_path`; returns ONLY `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }` |

### Zero-Leak Airlock Loop (Read → Edit → Write)
Whenever a task involves `.env*`, `*.har`, `*.pem`, `*.key`, or other secret-bearing files (or when a `PreToolUse` hook blocks direct file reads):
1. **Seal**: Call `ferkit_airlock_seal` with `file_path` (inside `--allow-dir`), optional `session_id`, and `include_dotenv_keys: true` / `include_pii: true` as needed. Receive sealed text containing deterministic placeholders such as `__FK_STRIPE_01__` or `__FK_ENV_02__` plus `session_id`.
2. **Edit**: Inspect and modify the sealed text normally in LLM context, keeping untouched `__FK_<KIND>_<NN>__` tokens verbatim.
3. **Apply**: Call `ferkit_airlock_apply` with `session_id`, the modified sealed `input`, and a sandboxed `output_path` (inside `--allow-write-dir`). FerKit unseals locally in Rust, writes atomically, and returns only `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }`. Raw secrets never enter LLM context across the entire loop.

### Recommended Tool & Pipeline Call Sequence
1. **Discover**:
   - Call `ferkit_list_recipes` first to inspect `.ferkit/recipes/*.json` v2 metadata (`description`, `when_to_use`, `inputs`, `assertions`; also exposed via MCP `prompts/list` and `prompts/get`).
   - Call `ferkit_search_tools` with `query` and optional `category` (`json-data`, `codec`, `crypto-auth`, `text-diff`, `network-web`, `table-data`, `format-dev`, `file-docs`, etc.).
   - Call `ferkit_detect` on an unknown snippet (`input`) or file (`file_path`) to classify the format automatically.
2. **Inspect schema**:
   - Always call `ferkit_describe_tool` before passing non-default options. Never guess option keys or enum values.
3. **Execute**:
   - Single tool: `ferkit_run` with inline `input` (or `left` + `right` for two-pane diff/join tools) or sandboxed paths (`file_path`, `file_paths`, `dir_path`, `left_path` + `right_path`), plus `options` as a JSON object.
   - Multi-step chain / gate: `ferkit_pipeline` with `recipe` (`"step1 opt=val | step2"`) or `recipe_name`, optional `overrides` as a **JSON object** (e.g. `{"1.strip_bodies": false, "target": "typescript"}`), optional `assertions` as an array of expression strings (e.g. `[".breaking_count == 0"]`), optional `skip_assertions: true`, and `include_trace: true` when debugging intermediate steps. Recipe v2 `assert` rules run automatically and return `gate: { passed, results }`.
   - Large or binary outputs: pass `output_path` inside an allowed write directory to write atomically to disk and bypass the 6 MiB JSON-RPC payload limit (returns `{ written_to, byte_len, mime_type, sha256 }`).

Example `ferkit_pipeline` call payload (two-pane OpenAPI breaking-change gate with JSON-object `overrides` and `assertions`):

```json
{
  "recipe_name": "openapi-breaking-gate",
  "left_path": "./specs/api-v1.yaml",
  "right_path": "./specs/api-v2.yaml",
  "overrides": {
    "1.output": "json"
  },
  "assertions": [
    ".breaking_count == 0"
  ],
  "include_trace": true,
  "output_path": "./tmp/ferkit-out/breaking-report.json"
}
```

### One-Command Onboarding, Hooks & `PathSandbox`
By default, `ferkit mcp` has **zero filesystem access** (`PathSandbox` denies all paths unless explicitly whitelisted). Use `ferkit setup` to configure MCP, skills, and optional privacy hooks in one command:

```bash
# One-command onboarding (claude-code | cursor | codex | claude-desktop)
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# Preview generated changes without writing files
ferkit setup --client cursor --dir . --with-hooks --dry-run

# Or print raw MCP client JSON without modifying workspace files
ferkit mcp print-config \
  --client claude-code \
  --mode router \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out \
  --recipes-dir .
```

- Supported `ferkit setup --client` targets: `claude-code`, `cursor`, `codex`, `claude-desktop`.
- Supported `ferkit mcp print-config --client` targets: `claude-code`, `claude-desktop`, `cursor`, `codex`, `generic`.
- If a client requires direct tool exposure (`--mode all`), scope it with `--profile` (`full`, `core`, `web`, `crypto`, `data`, `docs`, `minimal`) or `-c/--categories <slugs>`.
- For local HTTP MCP transport, `--http 127.0.0.1:8787` binds strictly to loopback (`127.0.0.1`, `[::1]`, `localhost`) with `Origin` validation on `/mcp`.

## 3. CLI Fallback, Airlock, Hooks, Gates & Visual Handoff

When MCP is unavailable, running in CI, or shell piping is faster, invoke `ferkit` directly. Always add `--output json` when parsing results programmatically.

### Reversible Privacy Airlock (`ferkit airlock`)
```bash
# Seal secrets into __FK_<KIND>_<NN>__ placeholders backed by an encrypted AES-256-GCM local vault
ferkit airlock seal -f .env.local --dotenv-keys --include-pii -O .env.sealed
ferkit airlock seal -f capture.har --session har-debug --key-env FERKIT_VAULT_KEY -O capture.sealed.har

# Unseal locally after editing
ferkit airlock unseal -f .env.sealed --session <ID> -O .env.local

# Inspect safe session metadata (never prints raw secrets) or purge vault state
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>
ferkit airlock purge --all
```

### Native Agent & Git Hooks (`ferkit hook`)
```bash
# Install PreToolUse/UserPromptSubmit hooks for Claude Code/Cursor or Git pre-commit hook
ferkit hook install --client claude-code --dir .
ferkit hook install --client cursor --dir . --dry-run
ferkit hook install --client git-pre-commit --dir .

# Hook entrypoints (invoked automatically by the agent runtime or Git)
ferkit hook check-tool-use    # PreToolUse stdin hook: blocks direct reads of .env*, *.har, *.pem, *.key -> redirects to ferkit_airlock_seal
ferkit hook check-prompt      # UserPromptSubmit stdin hook: catches accidental raw secret pastes
ferkit hook pre-commit        # Scans staged git files (or explicit [FILES...]); exits code 3 on findings
```

### Executable Deterministic Gates & Repo SARIF Scan
```bash
# Discover all 9 bundled v2 project recipes
ferkit recipes list --dir .

# Run a gate recipe (evaluates declared `assert` rules automatically; exits code 3 on failure)
ferkit recipes run openapi-breaking-gate -f v1.yaml --right-file v2.yaml
ferkit recipes run secret-leak-gate -f config.json

# Add extra CLI assertions or bypass assertions for exploratory inspection
ferkit recipes run openapi-breaking-gate -f v1.yaml --right-file v2.yaml --assert '.total_changes < 20'
ferkit recipes run openapi-breaking-gate -f v1.yaml --right-file v2.yaml --no-assert

# Run other bundled recipes with step-qualified overrides
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run json-to-rust-types -f sample.json5 -o target=typescript -o root_name=ApiResponse

# Repo-wide secret scan (text | json | sarif 2.1.0 for GitHub Code Scanning; exits code 3 on findings)
ferkit scan . --glob '*.env*' --include-pii
ferkit scan . --format sarif -O ferkit-secrets.sarif
```

### 120 Hz Visual Inspector Handoff (`ferkit open`)
```bash
# Auto-detect file format via SmartDetector and open directly in ferkit-gui
ferkit open -f capture.har

# Open a specific tool, two-pane diff, or project recipe directly in ferkit-gui
ferkit open openapi-diff -f api-v1.yaml --right-file api-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
ferkit open json-format -f payload.json -o indent=2 --no-run
ferkit open -f payload.json --dry-run
```

### Core Discovery, Single-Tool & Ad-Hoc Pipe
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

### Binary, Two-Pane & Override Flags
- `-O <path>` / `--out <path>`: write output directly to a file.
- `--raw-binary`: emit raw binary bytes (PDF, PNG, XLSX, Parquet, ZIP) without UTF-8 wrapping.
- `-n` / `--no-newline`: suppress trailing newline for exact hash/HMAC/pipe comparisons.
- **Two-pane step 1**: pass `-f <left>` + `--right-file <right>` (or `--right <text>`) to `ferkit run`, `ferkit pipe`, `ferkit recipes run`, or `ferkit open`.
- **Ambiguous option overrides**: in CLI `-o`, qualify with `<1-based-step>.<key>=<val>` or `<tool-id>.<key>=<val>`; in MCP `ferkit_pipeline`, pass `overrides` as a JSON object with those keys (e.g. `{"1.strip_bodies": false}`).

## 4. Bundled Project Recipes Quick Reference (9 v2 Recipes)

All recipes live in `.ferkit/recipes/*.json` using the v2 schema (`description`, `when_to_use`, `inputs`, `steps`, `step_args`, `assert`).

| Recipe | Input | Deterministic Outcome & Gate |
|---|---|---|
| `secret-leak-gate` | File / text | Scans for hardcoded secrets and fails gate (exit code `3` / `gate.passed: false`) if any finding exists |
| `openapi-breaking-gate` | Two OpenAPI specs | Diffs v1 vs v2, filters breaking changes, and fails gate if `.breaking_count != 0` |
| `har-triage` | `.har` file | Redacts auth/cookies/tokens, then reports slowest requests & status counts |
| `env-security-audit` | `.env` file | Masks secret-named keys to JSON, redacts embedded secrets, outputs key-sorted JSON |
| `json-to-rust-types` | JSON / JSON5 | Repairs malformed JSON and generates `serde` Rust types (or TS/Go/Zod) |
| `log-incident-triage` | Nginx / Logfmt / NDJSON | Strips ANSI, masks PII, aggregates status/level/latency summary |
| `csv-clean-profile` | CSV / TSV | Deduplicates rows by key and profiles types, nulls, and IQR outliers |
| `payload-decode-format` | Encoded string | URL-decodes, Base64-decodes, and pretty-formats sorted JSON |
| `doc-sanitize` | Text / Markdown | Strips invisible chars, masks PII, and redacts embedded credentials |

## 5. Security Guardrails

1. **Keep raw secrets out of LLM context with the Privacy Airlock**:
   - Never read `.env*`, `*.har`, `*.pem`, `*.key`, or credential-bearing logs directly into LLM context. Seal them first via `ferkit_airlock_seal` (or `ferkit airlock seal`) and write edits back via `ferkit_airlock_apply` so only `__FK_<KIND>_<NN>__` tokens appear in prompts.
   - Install `ferkit hook install --client claude-code|cursor|git-pre-commit` to enforce this boundary automatically at tool-use, prompt-submit, and commit time.
2. **Never pass secrets as inline CLI args or recipe files**:
   - Use `--opt-env [step|tool-id.]key=ENV_VAR` for any secret option (HMAC keys, JWT secrets, encryption passphrases):
     ```bash
     ferkit recipes run my-sign-recipe -f payload.json --opt-env secret=SIGNING_KEY
     ```
   - `discover_project_recipes` automatically strips options marked `secret: true`, so never commit credentials into `.ferkit/recipes/*.json`.
3. **Enforce least-privilege `PathSandbox` grants**:
   - Grant `--allow-dir` only to specific project subdirectories (never `/` or `$HOME`).
   - Grant `--allow-write-dir` only to a dedicated output/scratch directory.
   - `PathSandbox` canonicalizes paths and rejects symlinks escaping allowed roots.
4. **Verify structured gate results & exit codes before automating**:
   - In MCP, inspect `gate.passed` and `gate.results` from `ferkit_pipeline`.
   - In CLI/CI, treat **exit code `3`** from `ferkit recipes run`, `ferkit scan`, or `ferkit hook pre-commit` as a deterministic gate/policy failure rather than scraping prose.

## 6. Common Recovery Patterns

- **Direct file read blocked by `PreToolUse` hook**: call `ferkit_airlock_seal` on that `file_path` instead, work with the `__FK_<KIND>_<NN>__` tokens, and write back via `ferkit_airlock_apply`.
- **`ferkit_pipeline` rejects `overrides`**: pass `overrides` as a JSON **object** (`{"1.strip_bodies": false, "target": "typescript"}`), never as a JSON array (`["1.strip_bodies=false"]`).
- **Unresolved tokens reported by `ferkit_airlock_apply`**: check `unresolved_tokens` in the response—an edited placeholder was mistyped or originated from a different `session_id`. Restore the exact `__FK_<KIND>_<NN>__` token and re-apply.
- **Path rejected by MCP**: confirm the path is inside `--allow-dir` (reads) or `--allow-write-dir` (writes) and does not traverse a symlink outside the root.
- **Payload exceeds 6 MiB JSON-RPC limit**: re-run `ferkit_run` or `ferkit_pipeline` with `output_path` inside an allowed write directory instead of returning raw bytes inline.
- **Gate fails with exit code `3` / `gate.passed: false`**: inspect `gate.results` (MCP) or `--output json` (CLI) to see which assertion failed; use `--no-assert` (CLI) or `skip_assertions: true` (MCP) only for read-only diagnostics.
- **Ambiguous override error**: prefix the option key with its 1-based step index or tool ID (e.g. `{"1.mode": "sanitize"}` or `{"env-convert.to": "json"}`).
