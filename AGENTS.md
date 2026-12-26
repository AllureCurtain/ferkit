# FerKit Agent Guidelines (`AGENTS.md`)

This repository is a multi-crate Rust workspace implementing **FerKit** — an offline developer toolbox, reversible Privacy Airlock, deterministic verification gatekeeper, MCP server, and 120 Hz GPUI desktop app.

Read this file before editing any code. Full Rust style rationale and exceptions live in [docs/RUST_STYLE_GUIDE.md](./docs/RUST_STYLE_GUIDE.md).

---

## 1. Workspace Architecture & MSRV

| Crate | Role | MSRV |
| :--- | :--- | :--- |
| `crates/ferkit-core` | **Library**: pure-Rust, UI-independent engine, `Tool` trait, `SmartDetector`, `Pipeline`, `AirlockVault`, 162 tools | Rust `1.89` |
| `crates/ferkit-cli` | **Application**: `ferkit` CLI, Unix pipes, MCP stdio/HTTP server, `airlock`, `hook`, `scan`, `setup`, `open` | Rust `1.89` |
| `crates/ferkit-gpui` | **Application**: `ferkit-gui` GPU-accelerated desktop app (`gpui-kit`) + 5 locales (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`) | Rust `1.100` |
| `crates/ferkit-bench` | Criterion benchmark suite | Rust `1.89` |

### Hard Invariants

- **Zero `unsafe` code**: `#![forbid(unsafe_code)]` workspace-wide. Never introduce `unsafe`.
- **100% Offline tool execution**: Never add outbound network requests to `ferkit-core` tools or default CLI/MCP commands (`jsonschema` must stay `.offline()`).
- **Domain feature isolation**: Every domain under `crates/ferkit-core/src/tools/<domain>/` must compile in isolation (`cargo check -p ferkit-core --no-default-features --features <domain>`). Put cross-domain helpers in `tools/util.rs`; never import across sibling domain modules.
- **Large-payload discipline**: Prefer `input.try_borrow_text()?` or `input.for_each_chunk(...)` over eager cloning; call `cancel.check()?` inside loops over large/untrusted inputs.
- **Secret hygiene**: Mark sensitive `OptionSpec`s with `.as_secret()`, store raw secrets in `zeroize::Zeroizing`, never persist secret values to config files, and never leak secrets in errors, logs, or `Debug`.
- **Test isolation**: GPUI tests must use `FerKitWorkspace::new_for_test` (`WorkspaceOptions::isolated()`) so tests never touch user config, clipboard, or global hotkeys.
- **i18n completeness**: Adding or renaming a tool or option requires updating all 5 locale files under `crates/ferkit-gpui/locales/`.

---

## 2. Rust Style Rules (Summary of `docs/RUST_STYLE_GUIDE.md`)

Follow the tailored Google Rust Style Guide rules strictly for `ferkit-core` (library) and pragmatically for `ferkit-cli` / `ferkit-gpui` (applications):

### Module Structure & Imports
- **Non-leaf modules stay thin**: `mod.rs` and parent modules with subdirectories must contain only `mod` declarations, `pub use` re-exports, and minimal wiring (e.g., `register(...)`). Put implementations in leaf `.rs` files named after their primary type.
- **One module per `use` statement**: Never write `::` inside `{...}` in `use` statements (e.g., no `use std::{fs, path::Path};`). Verified by `scripts/check-style.py`.
- **No glob imports (`*`)**: Only allowed for `use super::*;` in `#[cfg(test)]`, local `use Enum::*;` inside a focused match/function, explicit `pub use sub::*;` re-exports, and `use gpui_kit::*;` inside `ferkit-gpui`.
- **Qualification**: Import types/traits unqualified; qualify external free functions with their module name (e.g., `fs::read_to_string`, `mem::take`); prefer locally-scoped trait imports when only used in one function.

### Formatting, Safety & Concurrency
- **Format with `cargo fmt --all`**: `max_width = 100`, lowercase hex literals (`0xab12`), `\u{...}` escapes for invisible Unicode characters. Do not add `#[rustfmt::skip]` for personal preference.
- **No production `.unwrap()`**: Return `ToolError` / `anyhow::Error` or use pattern matching (`if let` / `let ... else`). Only use `.expect("clear invariant explanation")` for invariants unrepresentable in types (e.g., compiling static regex literals inside `OnceLock`).
- **Never recover a poisoned mutex**: Do not call `PoisonError::into_inner()`. Propagate via `.lock().expect("<context> mutex poisoned")`.
- **No `std::panic::catch_unwind`** and **no pre-`main()` `ctor` hooks**.

### API Design & Implementation Hygiene
- **Flexible immutable references**: Accept `&str`, `&[T]`, `&T`, `Option<&T>` instead of `&String`, `&Vec<T>`, `&Box<T>`, `&Option<T>`.
- **Ownership clarity**: Avoid needless `.clone()` and needless pass-by-value; always write `Arc::clone(&x)` / `Rc::clone(&x)` instead of `x.clone()`.
- **Library (`ferkit-core`) public API**:
  - Annotate pure functions/builders with `#[must_use]`.
  - Annotate extensible public enums with `#[non_exhaustive]`.
  - Prefer `enum` over non-obvious `bool` parameters; prefer named-field structs over multi-field tuples or >7-argument functions.
  - Implement `Default` for options structs and types with `new()`, and pair `len()` with `is_empty()`.
  - Write meaningful `///` docs (including `# Errors` / `# Panics` when non-obvious) without tautological comments.
- **Readability**: Prefer clear `for` loops over opaque/side-effectful iterator chains; bind multi-step iterators before `for`; prefer `format!`/`write!` over multi-`+` string concatenation; add context messages to non-trivial `assert!`.

---

## 3. Forbidden Anti-Patterns

- Adding `unsafe` blocks or unstable `#![feature(...)]`.
- Adding `.unwrap()` in non-test code or silently swallowing `PoisonError` via `.into_inner()`.
- Silencing Clippy with `#[allow(clippy::...)]` without fixing the underlying issue (especially `too_many_arguments` — introduce a typed params struct instead).
- Putting business logic or `impl Tool` blocks inside non-leaf `mod.rs` files.
- Writing nested cross-module `use foo::{A, bar::B};` statements.
- Hardcoding tool IDs in CLI/GPUI when a declarative `Tool` trait capability hook exists.

---

## 4. Required Verification Commands

Before considering any change complete, run the checks matching your scope (and the full suite before PR/merge):

```bash
# Formatting & style guard
cargo fmt --all -- --check
python3 scripts/check-style.py

# Zero-warning Clippy & tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Feature isolation (required when touching ferkit-core)
cargo check -p ferkit-core --no-default-features
cargo check -p ferkit-core --no-default-features --features <touched-domain>

# MSRV check (when changing Rust syntax, std APIs, or Cargo.toml)
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
cargo +1.100 check -p ferkit-gpui --all-targets
```

Commit messages and PR descriptions must be concise, accurate, and contain no AI/agent attribution trailers.
