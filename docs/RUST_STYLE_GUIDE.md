# FerKit Rust Style Guide

This guide defines the binding Rust style, API design, and code-organization rules for the FerKit workspace (`ferkit-core`, `ferkit-cli`, `ferkit-gpui`, `ferkit-bench`).

It is adapted from the [Google Rust Style Guide](https://google.github.io/styleguide/rustguide.html) (upstream `6bd108a8`), tailored to a Cargo-based pure-Rust workspace, and combined with FerKit's security and performance invariants.

> Follow the official [Rust Style Guide](https://doc.rust-lang.org/nightly/style-guide/) and [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) wherever this document does not state a stricter or more specific rule.

---

## 1. Scope & Rule Tiers

Apply API design rules according to crate role:

| Crate | Classification | API Design Rules |
| :--- | :--- | :--- |
| `ferkit-core` | **Library code** | **Binding** — prioritize clean public contracts, forward compatibility, zero-copy ergonomics, and thorough documentation. |
| `ferkit-cli`, `ferkit-gpui` | **Application code** | **Strong recommendation** — favor clarity and directness over premature abstraction or generic bloat. |
| `ferkit-bench` | **Benchmark harness** | Follow workspace formatting, hygiene, and safety rules. |

### Explicitly Excluded Google-Internal Rules

The following Google-internal platform clauses from upstream **do not apply** to FerKit:

- `[chrome]` rules: flat single-directory crate layouts, small-crate-per-file splitting, `chromium::import!()`, bans on `async`/`.await` or `std::thread::spawn`, `rust_gtest_interop`, and `git cl format`. FerKit uses standard Cargo directory layouts and domain feature flags.
- `[fuchsia]` rules: `fuchsia_sync::Mutex` and `#[fuchsia::test]`.
- `[android]` / C++ interop rules: `mod absl` glob namespace merging, `genrule`, Kythe, and unstable embedded features.

---

## 2. FerKit Architectural Invariants (Non-Negotiable)

1. **Zero `unsafe` code**: `#![forbid(unsafe_code)]` is enforced workspace-wide via `[workspace.lints.rust]`.
2. **100% Offline tool execution**: Never perform outbound network calls inside `ferkit-core` tools or default CLI/MCP flows. Keep schema validators offline (`jsonschema` `.offline()`).
3. **MSRV discipline**:
   - `ferkit-core`, `ferkit-cli`, `ferkit-bench`: Rust **1.89** (`edition = "2021"`).
   - `ferkit-gpui`: Rust **1.100** (required by `gpui-kit` 1.1).
   - Do not use unstable compiler features (`#![feature(...)]`).
4. **Domain feature isolation**: Tools under `crates/ferkit-core/src/tools/<domain>/` must compile when only that domain's Cargo feature is enabled. Share cross-domain helpers through `tools/util.rs`, never by importing across sibling domain modules.
5. **Large-payload & cancellation hygiene**: Prefer `input.try_borrow_text()?` or `input.for_each_chunk(...)` over eager full-buffer copies. Call `cancel.check()?` inside loops over untrusted or large inputs.
6. **Secret hygiene**: Mark sensitive `OptionSpec` entries with `.as_secret()`, wrap in-memory secrets with `zeroize::Zeroizing`, never persist secret option values to disk, and never print raw secrets in errors, logs, or `Debug` output.

---

## 3. Code Organization & Imports

### 3.1 Module Layout

- **Name leaf modules after their primary type**: If a leaf module defines `Foo`, name the module `mod foo;` (`foo.rs`).
- **Keep non-leaf modules thin**: Non-leaf modules (`mod.rs` or parent files with a sibling subdirectory) should contain only `mod` declarations, `pub use` re-exports, and minimal wiring (e.g., `register(registry: &mut ToolRegistry)`). Do not place substantial business logic or `impl Tool` blocks in non-leaf modules.

### 3.2 Import Rules

- **No glob imports (`*`)**, with four narrow exceptions:
  1. `use super::*;` inside inline `#[cfg(test)] mod tests`.
  2. `use MyEnum::*;` strictly inside a method body or match function primarily operating on `MyEnum`.
  3. `pub use submodule::*;` in non-leaf re-export modules when appropriate.
  4. **`ferkit-gpui` framework prelude**: `use gpui_kit::*;` is explicitly exempted inside `ferkit-gpui` UI modules because `gpui-kit` is designed around its prelude. Avoid all other wildcard imports across the workspace.
- **One module per `use` statement**: `scripts/check-style.py` rejects nested paths containing `::` inside grouped imports.
  ```rust
  // Good
  use std::collections::BTreeMap;
  use std::path::{Path, PathBuf};

  // Bad
  use std::{collections::BTreeMap, path::{Path, PathBuf}};
  ```
- **Prefer locally-scoped trait imports** when a trait's methods are only needed in one function (unless used throughout the file).
- **Qualify free functions with their module name** (e.g., `fs::read_to_string`, `mem::take`) rather than importing bare free functions, unless the function name is already unambiguous or re-exported at the crate root.
- **Import types and traits unqualified** (e.g., `use std::path::Path;` then `Path`), qualifying only when resolving name collisions (e.g., `io::Error` vs `fmt::Error`).

---

## 4. Formatting & Aesthetics

- All code must pass `cargo fmt --all -- --check` using [rustfmt.toml](../rustfmt.toml):
  - `max_width = 100`
  - `hex_literal_case = "Lower"` (`0xab12`, not `0xAB12`)
  - `use_field_init_shorthand = true`, `use_try_shorthand = true`
  - Escape invisible Unicode characters in string literals using `\u{...}` (e.g., `\u{200D}`).
- Use `#[rustfmt::skip]` only for intentional tabular/matrix alignment or generated code — never for personal style preference.

---

## 5. Ownership, Borrowing & Function Signatures

- **Prefer unique ownership and borrowing** over `Rc`/`Arc` unless shared ownership materially simplifies lifetime management (e.g., `Arc<dyn Tool>` in `ToolRegistry` or GPUI callbacks).
- **Use `Arc::clone(&x)` / `Rc::clone(&x)`** instead of `x.clone()` so shallow ref-count increments are visually distinct from deep clones (`clippy::clone_on_ref_ptr`).
- **Prefer borrows over `.clone()`**: Avoid cloning just to satisfy the borrow checker when borrowing is straightforward (`clippy::redundant_clone`, `clippy::needless_pass_by_value`).
- **Accept flexible references for immutable parameters**:
  - `&T` instead of `&Box<T>`
  - `&[T]` instead of `&Vec<T>`
  - `&str` instead of `&String`
  - `Option<&T>` instead of `&Option<T>`
- **Iterators vs. collections**:
  - In `ferkit-core` public APIs, consider accepting `impl IntoIterator` or returning iterators when callers benefit from zero-allocation composition; return `Vec<T>` when allocation is natural or random access is expected.
  - In application code (`ferkit-cli`, `ferkit-gpui`), prefer concrete `&[T]` / `Vec<T>` when simpler.
- **Use `impl Into<T>` sparingly**: Reserve for `ferkit-core` public constructors/builders where call-site ergonomics are paramount; avoid in application code to limit monomorphization and type-inference noise.
- **Prefer `enum` over ambiguous `bool` parameters** in public APIs. If a `bool` is kept in internal code, clarify non-obvious call sites or group multiple flags into an options struct.
- **Error reporting contract**:
  - `Option<T>` for obvious absence/mismatch with no extra error context.
  - `Result<T, E>` (`ToolResult<T>` in `ferkit-core`, `anyhow::Result<T>` in `ferkit-cli`) for all recoverable or user/I/O failures.
  - `panic!` only for unrecoverable internal invariant violations (never on untrusted user input).

---

## 6. Types, Traits & Naming

- **Newtypes over type aliases** when a value carries semantic meaning, invariants, or distinct units (e.g., `Confidence(f32)`).
- **Named fields over multi-field tuples / tuple structs** except single-field newtypes and tiny local tuples.
- **Derive standard traits** (`#[derive(...)]`) whenever possible rather than hand-writing them.
- **Implement standard library traits** (`FromStr`, `Default`, `Display`, `AsRef`, etc.) instead of custom ad-hoc methods matching their semantics.
- **Consistent trait sets**:
  - Implement `Default` when `new()` exists or for "bag of options" structs with public fields.
  - Pair `len()` with `is_empty()`.
  - Pair important `From` impls with explicit `::new()` / `::from_foo()` constructors.
  - Mark error types `Copy` when practical (when they hold no owned `String`/heap fields).
- **Generics vs. `dyn Trait`**: Prefer generics (`T: Trait` / `impl Trait`) in library parameters unless dynamic dispatch is needed for heterogeneity or binary size (e.g., `ToolRegistry` storing `Arc<dyn Tool>`).
- **Define traits only for polymorphism or extension**, not merely to group methods; suffix extension traits with `Ext`.
- **Naming conventions**:
  - Follow `as_*` (cheap borrow), `to_*` (expensive/allocating borrow), `into_*` (consuming) conventions.
  - Initialization: `new()`, `new_with_foo()`, `try_new()` (fallible), `from_foo()` (value conversion).
  - Accessors: `foo()`, `foo_mut()`, `take_foo()`, `set_foo()`, `replace_foo()`, `with_foo(|x| ...)`.
  - Descriptive lifetime names on types when non-trivial; meaningful single-letter or short generic parameter names.
  - Avoid cryptic abbreviations not widely understood outside the project.

---

## 7. Concurrency

- **Never recover a poisoned mutex** via `PoisonError::into_inner()` (blocked by `clippy.toml` `disallowed-methods`).
  - If a thread panicked while holding a lock, the protected invariant may be corrupted. Propagate the failure with `.lock().expect("<context> mutex poisoned")`.
- **Never call `std::panic::catch_unwind`** in first-party code (blocked by `clippy.toml` `disallowed-methods`).
- **Do not run code before `main()`** (no `ctor` or linker-section initializers).

---

## 8. API Attributes & Documentation

- **`#[must_use]`**:
  - Apply to pure functions and builders in `ferkit-core` whose return value should not be silently ignored (`OptionSpec::as_*`, `ToolInput::from_*`, `Confidence::new`, getters, etc.).
  - Apply to types representing lazy computations or non-`Result` error/status objects.
- **`#[non_exhaustive]`**:
  - Apply to public `ferkit-core` enums expected to grow across versions (e.g., `ToolError`, `ToolCategory`, `ToolInput`, `BinarySource`, `PreviewKind`, `OptionKind`, `OverrideTarget`), unless the enum represents a fixed closed ontology.
  - When matching outside the defining crate, handle the relevant variants explicitly and use a final `_` arm for the fallback. Reject unsupported inputs when a fallback would change the operation.
- **`const fn` responsibility**: Mark a public function `const` only if it is committed to remaining `const`.
- **Documentation comments (`///`, `//!`)**:
  - Document all public items in `ferkit-core` with clear, capitalized, punctuated Markdown sentences.
  - Document `# Errors` on fallible public APIs where error conditions are non-obvious, and `# Panics` on any public function that can panic.
  - Never write tautological comments that merely restate the identifier; omit or explain *why* / invariants instead.
  - Use `//` for implementation comments and internal `TODO`s; never access `#[doc(hidden)]` items from external crates.

---

## 9. Implementation Discipline

- **No production `.unwrap()`**: Enforced via `#![cfg_attr(not(test), deny(clippy::unwrap_used))]` on all workspace crates (supplemented by `clippy.toml` `allow-unwrap-in-tests = true`).
- **Prefer pattern matching (`if let`, `let ... else`, `match`)** over check-then-unwrap (`clippy::manual_let_else`).
- **Use `.expect("reason")` only for unrepresentable invariants** (such as compiling a static literal `Regex` inside `OnceLock`), with a message explaining *why* the invariant holds — never terse labels like `"non-empty"` or `"re"`.
- **Add context messages to non-trivial `assert!`** calls explaining why the invariant must hold or logging offending values.
- **Keep type inference readable**: Annotate variable bindings rather than noisy turbofishes when calling `.parse()`, `.into()`, or complex iterator chains.
- **Prefer clear `for` loops over convoluted iterator chains**: Avoid `Iterator::for_each`, avoid multi-step iterator chains directly in `for ... in <chain>` headers (bind to a descriptive variable first), and avoid side-effectful `.map()` chains.
- **Prefer `format!` / `write!`** over concatenating 3+ strings with `+` or using `str::replace` as a template engine.
- **Avoid unnecessary macros**: Prefer normal functions/types/traits → `macro_rules!` → proc macros only when truly justified.
- **Avoid `#[allow(clippy::too_many_arguments)]`**: Group related parameters into a dedicated options or context struct when a function exceeds Clippy's argument threshold.

---

## 10. Enforcement Matrix

| Rule Area | Primary Enforcement | Location |
| :--- | :--- | :--- |
| Formatting, line width (`100`), lowercase hex | Automated (`cargo fmt --check`) | [rustfmt.toml](../rustfmt.toml), [ci.yml](../.github/workflows/ci.yml) |
| `unsafe_code = "forbid"` | Automated (`rustc`) | [Cargo.toml](../Cargo.toml) |
| No prod `unwrap`, no `dbg!`/`todo!`/`unimplemented!`, `ptr_arg`, `needless_pass_by_value`, `redundant_clone`, `clone_on_ref_ptr`, `manual_let_else`, `semicolon_if_nothing_returned` | Automated (`cargo clippy -- -D warnings`) | [Cargo.toml](../Cargo.toml), [clippy.toml](../clippy.toml) |
| No `catch_unwind`, no `PoisonError::into_inner` | Automated (`clippy::disallowed_methods`) | [clippy.toml](../clippy.toml) |
| `ferkit-core` `#[must_use]`, `# Errors`, public docs & no wildcard imports (`ferkit-core`, `ferkit-cli`) | Automated (crate-root lints) | [ferkit-core/src/lib.rs](../crates/ferkit-core/src/lib.rs), [ferkit-cli/src/main.rs](../crates/ferkit-cli/src/main.rs) |
| Nested paths in grouped imports | Automated (`python3 scripts/check-style.py`) | [scripts/check-style.py](../scripts/check-style.py), [ci.yml](../.github/workflows/ci.yml) |
| Clippy exceptions, non-leaf module layout and API semantics (`enum` vs `bool`, `#[non_exhaustive]`, naming, combinator readability) | Agent guidance + PR review | [AGENTS.md](../AGENTS.md), [PULL_REQUEST_TEMPLATE.md](../.github/PULL_REQUEST_TEMPLATE.md) |
