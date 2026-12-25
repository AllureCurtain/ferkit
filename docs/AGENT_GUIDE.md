# FerKit Agent Integration & Recipes Guide

FerKit is positioned as an **offline, zero-dependency, deterministic toolbox and versionable pipeline engine** shared by human developers and AI Coding Agents.

Instead of competing with LLMs on open-ended reasoning, FerKit owns the deterministic execution layer: byte-exact codecs, local secret redaction, schema/API diffing, structured data profiling, and multi-step pipelines that produce identical output across local terminals, CI runners, and AI agent sessions.

---

## 1. Capability Boundary: FerKit vs. LLM Reasoning

| Dimension | Use **FerKit** | Use **LLM Reasoning** |
|---|---|---|
| **Sensitive local data** (`.env`, HAR, JWT, certs, PII logs/CSV, PDF) | Sanitize, redact, and inspect 100% offline before any text enters a prompt or ticket | Interpret the *already-redacted* summary or error pattern |
| **Byte-exact transforms** (Base64/URL/Hex, hashes, HMAC, JSON5 repair, jq) | Guaranteed deterministic, RFC-compliant output with zero hallucination | Decide *which* transform or query expression solves the task |
| **Multi-step pipelines** | Execute reproducible, versioned `.ferkit/recipes/*.json` chains in one call | Author, review, or compose new recipes from user intent |
| **Binary & structured files** (OpenAPI YAML, CSV/Excel/Parquet, PDF, images) | Zero-dependency native Rust processing without Python/Node/jq setup | Explain business impact of diffs, anomalies, or schema changes |
| **Networked / semantic work** | Out of scope (FerKit never makes outbound network calls) | API design, code refactoring, prose drafting, web research |

---

## 2. How CLI, MCP, Agent Skill, and `.ferkit/recipes/` Work Together

FerKit exposes one core tool registry (`ferkit-core`) through four complementary surfaces so humans and agents run the exact same pipelines:

1. **Agent Skill ([`skills/ferkit/SKILL.md`](../skills/ferkit/SKILL.md))** — Teaches Coding Agents (Claude Code, Cursor, Codex, Antigravity, etc.) *when* to invoke FerKit, *how* to discover tools progressively without bloating context, and *which* security guardrails to enforce.
   - **Installation**: Copy or symlink `skills/ferkit` into your agent's skill directory (for example `.claude/skills/ferkit`, `.cursor/skills/ferkit`, or your workspace skills folder).
2. **MCP Server (`ferkit mcp`)** — Gives agents structured tool access with strict filesystem sandboxing:
   - **Router Mode (`--mode router`, recommended)**: Exposes only 6 compact meta-tools (`ferkit_search_tools`, `ferkit_describe_tool`, `ferkit_run`, `ferkit_pipeline`, `ferkit_detect`, `ferkit_list_recipes`), cutting tool-definition token usage by >95% while retaining full tool access and MCP `prompts/list` / `prompts/get` integration for project recipes.
   - **Scoped Full Mode (`--mode all --profile <name>`)**: When you want direct per-tool schemas for a narrow domain, select `--profile full|core|web|crypto|data|docs|minimal` or `-c/--categories <slugs>`.
   - **`PathSandbox` Security**: By default, `ferkit mcp` has **zero** filesystem access. Pass `--allow-dir <dir>` for read-only canonicalized paths and `--allow-write-dir <dir>` for atomic `output_path` writes (bypassing the 6 MiB JSON-RPC payload limit).
   - **Local HTTP Transport (`--http 127.0.0.1:8787`)**: Strictly enforces loopback binding (`127.0.0.1`, `[::1]`, `localhost`) and `Origin` header checks on `/mcp` to prevent DNS rebinding.
   - **Zero-config client setup**:
     ```bash
     ferkit mcp print-config \
       --client claude-code \
       --mode router \
       --allow-dir ./fixtures \
       --allow-write-dir ./tmp/ferkit-out \
       --recipes-dir .
     ```
     (`--client` supports `claude-code`, `claude-desktop`, `cursor`, `codex`, and `generic`.)
3. **CLI (`ferkit`)** — Works identically for human terminals, CI pipelines, and shell-only agent fallbacks (`ferkit --output json`, `ferkit run`, `ferkit pipe`, `ferkit detect --apply`, `ferkit recipes run`, `-O/--out`, `--raw-binary`).
4. **Project Recipes (`.ferkit/recipes/*.json`)** — Version-controlled JSON pipelines discovered automatically by `ferkit recipes list`, `ferkit recipes run`, the GPUI desktop app, and `ferkit mcp` (`ferkit_list_recipes` / `ferkit_pipeline` / MCP Prompts). Any option marked `secret: true` in a tool's schema is stripped automatically during discovery; secrets are injected at runtime via `--opt-env`.

---

## 3. Out-of-the-Box `.ferkit/recipes/` Catalog

All recipes below live in `.ferkit/recipes/` and follow the `RawProjectRecipe` schema (`name`, `steps`, `step_args`) verified against `crates/ferkit-core/src/tools/`.

List all discovered recipes in this repository:

```bash
ferkit recipes list --dir .
```

### 1. [`har-triage`](../.ferkit/recipes/har-triage.json)
- **Pipeline**: `har-sanitize (mode=sanitize strip_bodies=true)` → `har-sanitize (mode=analyze)`
- **Purpose**: Scrubs `Authorization`, `Cookie`, `Set-Cookie`, API-key headers, and sensitive query parameters from a browser/proxy HAR capture first, then emits a JSON summary of slowest requests, HTTP status counts, and host breakdown.
- **Input**: A `.har` JSON file.
- **Run example**:
  ```bash
  ferkit recipes run har-triage -f capture.har
  # Keep response bodies during sanitization if needed:
  ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false -O har-summary.json
  ```

### 2. [`env-security-audit`](../.ferkit/recipes/env-security-audit.json)
- **Pipeline**: `env-convert (from=dotenv to=json mask_secrets=true)` → `secret-scan (mode=redact)` → `json-format (indent=2 sort_keys=true)`
- **Purpose**: Converts `.env` to JSON while masking secret-named environment keys first, then runs a second pass to redact embedded credential patterns (AWS/GitHub/Stripe tokens, DB URI passwords, private keys) inside non-secret keys, and finally validates and formats canonical key-sorted JSON safe for PR reviews, config diffs, or LLM troubleshooting.
- **Input**: A `.env` file (or inline dotenv text).
- **Run example**:
  ```bash
  ferkit recipes run env-security-audit -f .env.local
  # Write sorted, redacted JSON directly to a file with 4-space indentation:
  ferkit recipes run env-security-audit -f .env.local -o indent=4 -O env-audit.json
  ```

### 3. [`openapi-breaking-gate`](../.ferkit/recipes/openapi-breaking-gate.json)
- **Pipeline**: `openapi-diff (output=json)` → `json-query (filter='{breaking_count, total_changes, breaking: [.changes[] | select(.severity == "breaking")]}')`
- **Purpose**: Compares two OpenAPI 3.0.x / 3.1.x specs (YAML or JSON) and extracts a compact CI/PR gate report containing `breaking_count`, `total_changes`, and only the breaking changes array.
- **Input**: Two-pane input — baseline spec via `-f/--file` (or stdin) and candidate spec via `--right-file` (or `--right`).
- **Run example**:
  ```bash
  ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
  # Emit machine-readable CLI envelope for CI scripts:
  ferkit --output json recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
  ```

### 4. [`json-to-rust-types`](../.ferkit/recipes/json-to-rust-types.json)
- **Pipeline**: `json-repair (indent=2)` → `json-schema-gen (target=rust-serde root_name=RootPayload)`
- **Purpose**: Repairs malformed JSON, JSON5, or LLM-generated JSON (trailing commas, comments, single quotes, unquoted keys) and generates typed `serde` Rust structs.
- **Input**: Raw JSON or JSON5 text/file.
- **Run example**:
  ```bash
  ferkit recipes run json-to-rust-types -f payload.json5 -o root_name=OrderEvent
  # Switch target language on the fly (typescript, go-struct, python-pydantic, zod, etc.):
  ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=OrderEvent
  ```

### 5. [`log-incident-triage`](../.ferkit/recipes/log-incident-triage.json)
- **Pipeline**: `text-clean (mode=strip-ansi)` → `text-clean (mode=mask-pii)` → `log-parse (format=auto output=summary)`
- **Purpose**: Strips ANSI color codes, masks PII (emails, IPs, phones, cards), and parses Nginx, Logfmt, or NDJSON logs into a structured incident summary (status codes, log levels, latency percentiles, top paths).
- **Input**: Raw application or reverse-proxy log file.
- **Run example**:
  ```bash
  ferkit recipes run log-incident-triage -f incident.log
  # Force NDJSON parsing and emit per-row JSON records:
  ferkit recipes run log-incident-triage -f incident.log -o format=ndjson -o output=json-rows
  ```

### 6. [`csv-clean-profile`](../.ferkit/recipes/csv-clean-profile.json)
- **Pipeline**: `data-dedup (delimiter=auto header=true keys=[1] keep=first)` → `data-profile (delimiter=auto header=true)`
- **Purpose**: Deduplicates delimited tabular data on the key column(s) and produces a JSON data-quality profile with inferred column types, null/duplicate rates, numeric moments, and IQR outliers.
- **Input**: CSV, TSV, semicolon-, or pipe-delimited table file.
- **Run example**:
  ```bash
  ferkit recipes run csv-clean-profile -f exports.csv
  # Deduplicate on a named column and keep the latest row:
  ferkit recipes run csv-clean-profile -f exports.csv -o keys=user_id -o keep=last
  ```

### 7. [`payload-decode-format`](../.ferkit/recipes/payload-decode-format.json)
- **Pipeline**: `url-decode` → `base64-decode (output_format=utf8)` → `json-format (indent=2 sort_keys=true)`
- **Purpose**: Classic web/webhook debugging chain that percent-decodes a query parameter or callback payload, Base64-decodes it (Standard, URL-Safe, or `data:` URI), and formats the resulting JSON with sorted keys.
- **Input**: URL-encoded Base64 JSON string (inline, stdin, or file).
- **Run example**:
  ```bash
  ferkit recipes run payload-decode-format "eyJ6IjoxLCJhIjoiZmVya2l0In0%3D"
  # Compact single-line output:
  ferkit recipes run payload-decode-format -f callback.txt -o minify=true
  ```

### 8. [`doc-sanitize`](../.ferkit/recipes/doc-sanitize.json)
- **Pipeline**: `text-clean (mode=strip-invisible)` → `text-clean (mode=mask-pii)` → `secret-scan (mode=redact)`
- **Purpose**: Strips zero-width and bidirectional Unicode characters, masks PII, and redacts leaked API keys/tokens/private keys from Markdown notes, bug reports, or prompt context before sharing or committing.
- **Input**: Plain text or Markdown file.
- **Run example**:
  ```bash
  ferkit recipes run doc-sanitize -f incident-notes.md -O incident-notes.sanitized.md
  ```

---

## 4. Runtime Overrides & Secret Injection (`-o` and `--opt-env`)

Every recipe step can be customized at invocation time without editing the committed JSON file:

- **Unique option key**: `-o target=typescript` (applies automatically if only one step declares that key).
- **Step-index or tool-ID qualified**: `-o 1.strip_bodies=false` or `-o json-format.indent=4` (required when two steps share an option name).
- **Secret options from environment**: Always inject secrets via `--opt-env` so keys never appear in shell history, process arguments, or Git:
  ```bash
  export WEBHOOK_SECRET="your-runtime-secret"
  ferkit recipes run <secret-using-recipe> -f body.json --opt-env secret=WEBHOOK_SECRET
  ```

---

## 5. Related Documentation

- [Documentation Index](./README.md)
- [Release Guide](./RELEASE.md)
- [Official Agent Skill (`skills/ferkit/SKILL.md`)](../skills/ferkit/SKILL.md)
