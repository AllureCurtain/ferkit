# FerKit Agent Integration, Airlock & Recipes Guide

FerKit is the **Offline Privacy Airlock, Deterministic Verification Gatekeeper, 30 MiB Zero-Dependency Heavy Hands, and 120 Hz Visual Inspector** for AI Coding Agents — backed by 162 offline Rust tools shared across CLI, MCP, CI, and the GPUI desktop app.

Instead of competing with LLMs on open-ended reasoning, FerKit owns the deterministic local boundary: reversible secret sealing so raw credentials never enter LLM context, executable `.ferkit/recipes/*.json` v2 gates and SARIF 2.1.0 scans, byte-exact codecs/diffs/binary transforms, and one-command visual handoff to a 120 Hz native inspector.

---

## 1. Capability Boundary: FerKit vs. LLM Reasoning

| Dimension | Hand to **FerKit** | Keep with **LLM Reasoning** |
|---|---|---|
| **Sensitive local files** (`.env*`, `*.har`, `*.pem`, `*.key`, PII logs/CSV, PDF) | Seal reversibly into `__FK_<KIND>_<NN>__` tokens via AES-256-GCM Airlock, block direct reads with hooks, and unseal atomically on write | Edit and reason over the *sealed* text without ever seeing raw secrets |
| **Executable verification gates & secret scans** | Evaluate `.ferkit/recipes/*.json` v2 `assert` rules and repo-wide `ferkit scan` (SARIF 2.1.0, exit code `3`) | Triage failed gates and implement the code or spec fix |
| **Byte-exact transforms** (Base64/URL/Hex, hashes, HMAC, JSON5 repair, `jq`) | Guaranteed deterministic, RFC-compliant output with zero hallucination | Decide *which* transform or query expression solves the task |
| **Heavy binary & structured files** (OpenAPI YAML, CSV/Excel/Parquet, PDF, images) | 30 MiB zero-dependency native Rust processing without Python/Node/`jq` | Explain business impact of diffs, anomalies, or schema changes |
| **Complex visual inspection** | Hand off diffs, 100K-row CSVs, JSON trees, or recipes to the 120 Hz GPUI app (`ferkit open`) | Summarize findings and propose next actions |
| **Networked / semantic work** | Out of scope (FerKit never makes outbound network calls) | API design, code refactoring, prose drafting, web research |

---

## 2. How Onboarding, Airlock, Hooks, MCP, CLI & Visual Handoff Work Together

FerKit exposes one core engine (`ferkit-core`) through six coordinated agent surfaces:

### 2.1 One-Command Onboarding (`ferkit setup`)
Configure MCP Router mode, skill wiring, `PathSandbox` grants, and optional privacy hooks in one command:

```bash
# Onboard Claude Code, Cursor, Codex, or Claude Desktop
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# Preview changes without modifying any files
ferkit setup --client cursor --dir . --with-hooks --dry-run
```

Supported `--client` targets: `claude-code`, `cursor`, `codex`, `claude-desktop`. You can also copy or symlink [`skills/ferkit`](../skills/ferkit/SKILL.md) into `.claude/skills/ferkit` or `.cursor/skills/ferkit`, or emit raw JSON with `ferkit mcp print-config --client claude-code|claude-desktop|cursor|codex|generic --mode router`.

### 2.2 MCP Server (`ferkit mcp`) — 8 Compact Router Meta-Tools
- **Router Mode (`--mode router`, recommended)**: Exposes only **8 compact meta-tools** — cutting tool-definition token usage by >95% compared to the **167 full MCP tools** (162 atomic tools + `ferkit_pipeline` + `ferkit_detect` + `ferkit_list_recipes` + `ferkit_airlock_seal` + `ferkit_airlock_apply`):
  1. `ferkit_list_recipes` — returns `.ferkit/recipes/*.json` v2 metadata (`description`, `when_to_use`, `inputs`, `assertions`).
  2. `ferkit_search_tools` (`query`, `category`, `limit`) — discovers tools on demand.
  3. `ferkit_detect` (`input` or `file_path`) — classifies unknown snippets or binary files.
  4. `ferkit_describe_tool` (`tool`) — inspects exact option keys, types, defaults, and enums.
  5. `ferkit_run` (`tool`, input/path args, `options` object, `output_path`) — runs one tool deterministically.
  6. `ferkit_pipeline` (`recipe` or `recipe_name`, input/path args, `overrides` **JSON object** e.g. `{"1.strip_bodies": false, "target": "typescript"}`, `assertions` string array e.g. `[".breaking_count == 0"]`, `skip_assertions` bool, `include_trace` bool, `output_path`) — executes pipelines/recipes, evaluates `assert` rules, and returns structured `gate: { passed, results }`.
  7. `ferkit_airlock_seal` (`input` or sandboxed `file_path`, optional `session_id`, `include_pii`, `include_dotenv_keys`) — deterministically seals secrets into `__FK_<KIND>_<NN>__` tokens backed by an AES-256-GCM local vault; **never** returns raw secrets.
  8. `ferkit_airlock_apply` (`session_id`, `input`, required sandboxed `output_path`) — unseals locally in Rust and atomically writes the restored file to `output_path`, returning **only** `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }`.
- **Scoped Full Mode (`--mode all --profile <name>`)**: Select `--profile full|core|web|crypto|data|docs|minimal` or `-c/--categories <slugs>` when direct per-tool schemas are required.
- **`PathSandbox` Security**: By default, `ferkit mcp` has **zero** filesystem access. Pass `--allow-dir <dir>` for canonicalized read access and `--allow-write-dir <dir>` for atomic `output_path` and `ferkit_airlock_apply` writes (also bypassing the 6 MiB JSON-RPC payload limit).
- **Local HTTP Transport (`--http 127.0.0.1:8787`)**: Strictly enforces loopback binding (`127.0.0.1`, `[::1]`, `localhost`) and `Origin` validation on `/mcp` to prevent DNS rebinding.

### 2.3 Reversible Privacy Airlock (Zero-Leak Read → Edit → Write Loop)
Raw secrets never enter LLM context across the entire edit cycle:

1. **Seal** (`ferkit_airlock_seal` in MCP or `ferkit airlock seal` in CLI): Scans the target file or text, encrypts original secret values into an AES-256-GCM local vault, and emits sealed text with deterministic placeholders like `__FK_STRIPE_01__` or `__FK_ENV_02__`.
2. **Edit**: The agent inspects and modifies the sealed text safely in context while preserving untouched `__FK_<KIND>_<NN>__` tokens.
3. **Apply / Unseal** (`ferkit_airlock_apply` in MCP or `ferkit airlock unseal` in CLI): Restores the sealed tokens locally in Rust and writes atomically to disk. MCP returns only `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }`.

CLI Airlock commands:
```bash
# Seal secrets into __FK_<KIND>_<NN>__ tokens with an AES-256-GCM local vault
ferkit airlock seal -f .env.local [--session <ID>] [--key-env <ENV>] [--include-pii] [--dotenv-keys] [-O sealed.env]

# Restore sealed tokens back to a local file
ferkit airlock unseal -f sealed.env --session <ID> [--key-env <ENV>] [-O .env.local]

# Inspect safe session metadata (never prints raw secrets) or purge vault state
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>
ferkit airlock purge --all
```

### 2.4 Native Agent & Git Hooks (`ferkit hook`)
Enforce the Privacy Airlock automatically before an agent reads a sensitive file, when a user accidentally pastes a secret into a prompt, or before `git commit`:

```bash
# Install hooks for Claude Code, Cursor, or Git pre-commit
ferkit hook install --client claude-code --dir .
ferkit hook install --client cursor --dir . --dry-run
ferkit hook install --client git-pre-commit --dir .

# Hook entrypoints (called via stdin/Git by the client runtime)
ferkit hook check-tool-use    # PreToolUse hook: blocks direct reads of .env*, *.har, *.pem, *.key -> redirects to ferkit_airlock_seal
ferkit hook check-prompt      # UserPromptSubmit hook: catches accidental raw secret pastes
ferkit hook pre-commit [FILES...]  # Scans staged git files; exits code 3 on findings
```

### 2.5 Repo-Wide SARIF Secret Scan (`ferkit scan`)
Scan a repository or directory tree offline for leaked credentials and optional PII, emitting human-readable text, structured JSON, or **SARIF 2.1.0** for GitHub Code Scanning (returns **exit code `3`** on findings):

```bash
ferkit scan . --glob '*.env*' --include-pii
ferkit scan ./src ./config --format json
ferkit scan . --format sarif -O ferkit-secrets.sarif
```

### 2.6 120 Hz Visual Inspector Handoff (`ferkit open`)
Hand off complex diffs, binary files, or recipes directly from CLI or an AI agent session to the native 120 Hz GPUI desktop app (`ferkit-gui`):

```bash
# Omit TOOL to auto-detect format via SmartDetector and open directly in ferkit-gui
ferkit open -f capture.har

# Open a specific tool, two-pane diff, or project recipe with options
ferkit open openapi-diff -f api-v1.yaml --right-file api-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
ferkit open json-format -f payload.json -o indent=2 --no-run
ferkit open -f payload.json --dry-run
```

---

## 3. Out-of-the-Box `.ferkit/recipes/` v2 Catalog (9 Bundled Recipes)

All recipes below live in `.ferkit/recipes/*.json` and follow the **v2 project recipe schema** (`name`, `description`, `when_to_use`, `inputs`, `steps`, `step_args`, and optional `assert` rules). Any option marked `secret: true` in a tool's schema is stripped automatically during discovery; inject secrets at runtime via `--opt-env`.

When a recipe declares `assert` rules (or when `--assert <EXPR>` is passed), `ferkit recipes run` evaluates every assertion automatically and returns **exit code `3`** on gate failure (and MCP `ferkit_pipeline` returns `gate: { passed, results }`). Pass `--no-assert` (CLI) or `skip_assertions: true` (MCP) for exploratory runs.

List all discovered recipes in this repository:

```bash
ferkit recipes list --dir .
```

### 1. [`secret-leak-gate`](../.ferkit/recipes/secret-leak-gate.json) *(Executable Gate)*
- **Pipeline**: `secret-scan (mode=json)`
- **Assertions**: `.clean == true and .total_findings == 0`
- **Purpose**: Scans configs, logs, or source files for hardcoded secrets/credentials and fails the gate (exit code `3` / `gate.passed: false`) if any finding is detected.
- **Input**: Single file or text payload.
- **Run example**:
  ```bash
  ferkit recipes run secret-leak-gate -f config.json
  # Add an extra CLI assertion or skip assertions for diagnostic inspection:
  ferkit recipes run secret-leak-gate -f config.json --no-assert
  ```

### 2. [`openapi-breaking-gate`](../.ferkit/recipes/openapi-breaking-gate.json) *(Executable Gate)*
- **Pipeline**: `openapi-diff (output=json)` → `json-query (filter='{breaking_count, total_changes, breaking: [.changes[] | select(.severity == "breaking")]}')`
- **Assertions**: `.breaking_count == 0`
- **Purpose**: Compares two OpenAPI 3.0.x / 3.1.x specs (YAML or JSON), extracts breaking changes, and fails the gate (exit code `3` / `gate.passed: false`) if any breaking change is introduced.
- **Input**: Two-pane input — baseline spec via `-f/--file` (or stdin) and candidate spec via `--right-file` (or `--right`).
- **Run example**:
  ```bash
  ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
  # Add an extra gate assertion or emit machine-readable JSON for CI:
  ferkit --output json recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml --assert '.total_changes < 25'
  ```

### 3. [`har-triage`](../.ferkit/recipes/har-triage.json)
- **Pipeline**: `har-sanitize (mode=sanitize strip_bodies=true)` → `har-sanitize (mode=analyze)`
- **Purpose**: Scrubs `Authorization`, `Cookie`, `Set-Cookie`, API-key headers, and sensitive query parameters from a browser/proxy HAR capture first, then emits a JSON summary of slowest requests, HTTP status counts, and host breakdown.
- **Input**: A `.har` JSON file.
- **Run example**:
  ```bash
  ferkit recipes run har-triage -f capture.har
  # Keep response bodies during sanitization if needed:
  ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false -O har-summary.json
  ```

### 4. [`env-security-audit`](../.ferkit/recipes/env-security-audit.json)
- **Pipeline**: `env-convert (from=dotenv to=json mask_secrets=true)` → `secret-scan (mode=redact)` → `json-format (indent=2 sort_keys=true)`
- **Purpose**: Converts `.env` to JSON while masking secret-named environment keys first, then runs a second pass to redact embedded credential patterns inside non-secret keys, and finally formats canonical key-sorted JSON safe for PR reviews, config diffs, or LLM troubleshooting.
- **Input**: A `.env` file (or inline dotenv text).
- **Run example**:
  ```bash
  ferkit recipes run env-security-audit -f .env.local
  # Write sorted, redacted JSON directly to a file with 4-space indentation:
  ferkit recipes run env-security-audit -f .env.local -o indent=4 -O env-audit.json
  ```

### 5. [`json-to-rust-types`](../.ferkit/recipes/json-to-rust-types.json)
- **Pipeline**: `json-repair (indent=2)` → `json-schema-gen (target=rust-serde root_name=RootPayload)`
- **Purpose**: Repairs malformed JSON, JSON5, or LLM-generated JSON (trailing commas, comments, single quotes, unquoted keys) and generates typed `serde` Rust structs.
- **Input**: Raw JSON or JSON5 text/file.
- **Run example**:
  ```bash
  ferkit recipes run json-to-rust-types -f payload.json5 -o root_name=OrderEvent
  # Switch target language on the fly (typescript, go-struct, python-pydantic, zod, etc.):
  ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=OrderEvent
  ```

### 6. [`log-incident-triage`](../.ferkit/recipes/log-incident-triage.json)
- **Pipeline**: `text-clean (mode=strip-ansi)` → `text-clean (mode=mask-pii)` → `log-parse (format=auto output=summary)`
- **Purpose**: Strips ANSI color codes, masks PII (emails, IPs, phones, cards), and parses Nginx, Logfmt, or NDJSON logs into a structured incident summary (status codes, log levels, latency percentiles, top paths).
- **Input**: Raw application or reverse-proxy log file.
- **Run example**:
  ```bash
  ferkit recipes run log-incident-triage -f incident.log
  # Force NDJSON parsing and emit per-row JSON records:
  ferkit recipes run log-incident-triage -f incident.log -o format=ndjson -o output=json-rows
  ```

### 7. [`csv-clean-profile`](../.ferkit/recipes/csv-clean-profile.json)
- **Pipeline**: `data-dedup (delimiter=auto header=true keys=[1] keep=first)` → `data-profile (delimiter=auto header=true)`
- **Purpose**: Deduplicates delimited tabular data on the key column(s) and produces a JSON data-quality profile with inferred column types, null/duplicate rates, numeric moments, and IQR outliers.
- **Input**: CSV, TSV, semicolon-, or pipe-delimited table file.
- **Run example**:
  ```bash
  ferkit recipes run csv-clean-profile -f exports.csv
  # Deduplicate on a named column and keep the latest row:
  ferkit recipes run csv-clean-profile -f exports.csv -o keys=user_id -o keep=last
  ```

### 8. [`payload-decode-format`](../.ferkit/recipes/payload-decode-format.json)
- **Pipeline**: `url-decode` → `base64-decode (output_format=utf8)` → `json-format (indent=2 sort_keys=true)`
- **Purpose**: Classic web/webhook debugging chain that percent-decodes a query parameter or callback payload, Base64-decodes it (Standard, URL-Safe, or `data:` URI), and formats the resulting JSON with sorted keys.
- **Input**: URL-encoded Base64 JSON string (inline, stdin, or file).
- **Run example**:
  ```bash
  ferkit recipes run payload-decode-format "eyJ6IjoxLCJhIjoiZmVya2l0In0%3D"
  # Compact single-line output:
  ferkit recipes run payload-decode-format -f callback.txt -o minify=true
  ```

### 9. [`doc-sanitize`](../.ferkit/recipes/doc-sanitize.json)
- **Pipeline**: `text-clean (mode=strip-invisible)` → `text-clean (mode=mask-pii)` → `secret-scan (mode=redact)`
- **Purpose**: Strips zero-width and bidirectional Unicode characters, masks PII, and redacts leaked API keys/tokens/private keys from Markdown notes, bug reports, or prompt context before sharing or committing.
- **Input**: Plain text or Markdown file.
- **Run example**:
  ```bash
  ferkit recipes run doc-sanitize -f incident-notes.md -O incident-notes.sanitized.md
  ```

---

## 4. Runtime Overrides, Assertions & Secret Injection

Every recipe step can be customized at invocation time without editing the committed JSON file:

- **CLI `-o` overrides**:
  - Unique option key: `-o target=typescript` (applies automatically if only one step declares that key).
  - Step-index or tool-ID qualified: `-o 1.strip_bodies=false` or `-o json-format.indent=4` (required when two steps share an option name).
- **MCP `ferkit_pipeline` `overrides` (JSON object)**:
  - Always pass a JSON object (never an array), e.g. `{"1.strip_bodies": false, "target": "typescript"}`.
  - Pass additional gate rules via `assertions: [".breaking_count == 0"]` or bypass recipe assertions with `skip_assertions: true`.
- **Secret options from environment (`--opt-env`)**:
  - Always inject runtime secrets via `--opt-env` so credentials never appear in shell history, process arguments, or Git:
    ```bash
    export WEBHOOK_SECRET="<your-runtime-secret>"
    ferkit recipes run <secret-using-recipe> -f body.json --opt-env secret=WEBHOOK_SECRET
    ```

---

## 5. Related Documentation

- [Documentation Index](./README.md)
- [Release Guide](./RELEASE.md)
- [Official Agent Skill (`skills/ferkit/SKILL.md`)](../skills/ferkit/SKILL.md)
