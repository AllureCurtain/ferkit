# Contributing to FerKit (`ferkit`)

FerKit is designed so a contributor can add a new tool in **under 5 minutes** and immediately get:
1. **CLI subcommand** (`ferkit run <tool-id> -o key=val` & `ferkit pipe`)
2. **AI Coding Agent / MCP tool** (`ferkit mcp`, `ferkit --describe`, & `ferkit tools describe <tool-id>`)
3. **GPUI Desktop UI** (Sidebar entry, `Cmd+K` / `Ctrl+K` fuzzy search, auto-generated parameter toolbar with `Switch` / `NumberInput` / `Select` / masked secret `Input`, zero-copy `Rope` dual-pane editor, syntax highlighting, extension saving, preview, samples, and Visual Pipeline Composer step)

All of the UI metadata comes from the tool itself — adding a tool requires **zero GPUI source edits**.

## Adding a New Tool in 3 Steps

### 1. Implement `ferkit_core::Tool` in the right domain module

Place the new file under the `ToolCategory` domain directory in `crates/ferkit-core/src/tools/`:

| `ToolCategory` | Module directory | Feature flag | Example sibling tools |
| :--- | :--- | :--- | :--- |
| `JsonData` | `tools/json_data/` | `json-data` | `JsonFormatTool`, `JsonPathTool`, … |
| `CryptoAuth` | `tools/crypto_auth/` | `crypto-auth` | `HashTool`, `JwtDecodeTool`, … |
| `Codec` | `tools/codec/` | `codec` | `Base64EncodeTool`, `PunycodeQpTool`, … |
| `NetworkWeb` | `tools/network_web/` | `network-web` | `UrlParseTool`, `HttpHeadersTool`, … |
| `TextDiff` | `tools/text_diff/` | `text-diff` | `TextDiffTool`, `CjkTextTool`, … |
| `FormatDev` | `tools/format_dev/` | `format-dev` | `SqlFormatTool`, `CodeFormatTool`, … |
| `TimeSchedule` | `tools/time_schedule/` | `time-schedule` | `TimestampTool`, `IcalTool`, … |
| `Generator` | `tools/generate_media/` | `generate-media` (`generate-media-core` + `avif`) | `QrGenerateTool`, `IdGenTool`, … |
| `TableData` | `tools/table_data/` | `table-data` (`table-data-core` + `parquet-viewer`) | `CsvQueryTool`, `ExcelConvertTool`, … |
| `ImageDesign` | `tools/image_design/` | `image-design` | `ImageDiffTool`, `ImageCompressTool`, … |
| `FileDocs` | `tools/file_docs/` | `file-docs` (`file-docs-core` + `pdf-render`) | `PdfSplitTool`, `DocxMarkdownTool`, … |

Heavy optional dependencies are split into opt-in sub-features (`table-data-core`/`parquet-viewer`, `file-docs-core`/`pdf-render`, `generate-media-core`/`avif`, and `tiktoken`) so embedders can keep compile times and binary size minimal.

Shared low-level helpers (data-URI/base64/hex/pair helpers) live in `tools/util.rs`; reusable sample fixtures live in `tools/samples.rs`. Do not import one domain module from another — extract shared code into `tools/util.rs` instead.

```rust
use crate::cancel::CancellationToken;
use crate::error::ToolResult;
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{
    Confidence, PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample,
};

pub struct ReverseTextTool;

impl Tool for ReverseTextTool {
    fn id(&self) -> &'static str {
        "text-reverse"
    }

    fn name(&self) -> &'static str {
        "Reverse Text"
    }

    fn summary(&self) -> &'static str {
        "Reverse UTF-8 character order"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["reverse", "flip", "invert"]
    }

    fn detect(&self, _sample: &str) -> Confidence {
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "per_line",
            "Per Line",
            "Reverse each line independently instead of the whole buffer",
            false,
        )]
    }

    // Optional metadata — override what applies; GPUI/CLI/MCP pick these up automatically.
    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("text"), Some("text"))
    }

    fn output_extension(&self, _options: &ToolOptions) -> &'static str {
        "txt"
    }

    fn preview_kind(&self, _options: &ToolOptions) -> PreviewKind {
        PreviewKind::None
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit"))
    }

    fn is_deterministic(&self) -> bool {
        true
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?; // Zero-copy Cow<str> borrow from GPUI Rope with I/O error propagation
        let out = if options.get_bool("per_line", false) {
            raw.lines()
                .map(|l| l.chars().rev().collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            raw.chars().rev().collect()
        };
        Ok(ToolOutput::text(out))
    }
}
```

Tips for schema & tool metadata:
- Override `fn accepts_empty_input(&self) -> bool { true }` for generator/clock/lookup tools that work without stdin; both `ferkit-cli` and `ferkit mcp` derive optional `input` from this method.
- Mark sensitive options (passphrases, HMAC keys, PEM private keys) with `.as_secret()` so `ferkit-gui` renders a masked password input with a reveal toggle, and mark long patterns/queries with `.as_wide()`.
- Declare `inverse_tool_id` for bidirectional pairs (and optionally `invert_options` for `mode`/`direction`/`from`/`to` style options) so `Swap & Flip` and MCP metadata work automatically. Add the pair to the round-trip property tests in `crates/ferkit-core/tests/roundtrip_proptests.rs`.
- Use `syntax_languages` for dynamic highlighting (e.g. based on `target` option), `output_extension` for suggested save extension, `preview_kind` for `Image`/`Svg`/`Color`/`Markdown`/`Html`, and `is_deterministic() == false` for random generators so MCP sets `idempotentHint` correctly.
- Override declarative `Tool` capability hooks when applicable instead of hardcoding tool IDs in the UI or CLI: `accepts_binary_input`, `supports_streaming_stdin`, `detect_bytes` (64 KiB bounded binary magic-byte detection), `accepts_directory`, `accepts_multi_file_manifest`, `supports_native_diff`, `supports_range_highlights`, `supports_change_jump`, and `supports_json_tree`.
- For multi-file and directory tools, consume the first-class `ToolInput::MultiFile` and `ToolInput::Directory` enum variants directly rather than parsing manual plain-text path manifests.

### 2. Register in the domain `mod.rs` + add locale keys

In `crates/ferkit-core/src/tools/<domain>/mod.rs`:

1. Add `pub mod reverse_text;` to the module list.
2. Add `pub use reverse_text::ReverseTextTool;` to the re-exports.
3. Add `registry.register(reverse_text::ReverseTextTool);` inside that category's `register(registry: &mut ToolRegistry)` function.

Then add the required translations for all 5 languages (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`) under `crates/ferkit-gpui/locales/`:
- `tool_name.<tool-id>`
- `tool_summary.<tool-id>`
- `option_label.<option-key>` for every option returned by `options_schema()` (optionally also `option_description.<option-key>` for help text)

The `i18n_coverage_all_tools_and_options` test fails the build if any locale is missing a tool name, summary, or option label. If a non-English `option_label` translation is identical to the English fallback string, the headless UI test reports it as a missing translation.

If the tool needs a new crate dependency:
- Prefer crates already in the workspace (and compatible with the workspace MSRV).
- Add the dependency as `optional = true` in `crates/ferkit-core/Cargo.toml` and add `"dep:<crate>"` to the appropriate domain feature(s) (and `full` already aggregates all domain features). All tools must remain 100% offline and compatible with `MIT OR Apache-2.0`.
- Verify isolated compilation: `cargo check -p ferkit-core --no-default-features --features <domain>`.

### 3. Add Tests & Verify Full Workspace Checks

Add unit/integration tests under `crates/ferkit-core/tests/` (e.g. `tools_text_dev_time_gen.rs` or a new focused test file) covering:
- Canonical RFC/spec vectors and malformed/empty input behavior;
- Backward compatibility of `Tool::id()`, option names, and structured JSON fields;
- Round-trip property tests if the tool participates in an inverse pair.

```bash
cargo fmt --all -- --check
python3 scripts/check-style.py
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
# ferkit-gpui requires Rust 1.100+ (gpui-kit 1.1 / gpui-macros uses str::trim_prefix_suffix)
cargo +1.100 check -p ferkit-gpui --all-targets
cargo bench -p ferkit-bench -- --test
cargo deny check bans licenses sources
cargo audit --deny warnings
```

## Architecture & Rust Style Guidelines

All contributions follow [docs/RUST_STYLE_GUIDE.md](./docs/RUST_STYLE_GUIDE.md) (adapted from the Google Rust Style Guide) and [AGENTS.md](./AGENTS.md). Key highlights:

- **Pure-Rust Core (`ferkit-core`)**: Never add UI or windowing dependencies to `ferkit-core`. Keep `#![forbid(unsafe_code)]` enforced across all crates.
- **100% Offline & Zero Telemetry**: Keep network calls out of tool execution. The optional desktop version check contacts GitHub only on request or after opt-in. Avoid remote schema fetching (`jsonschema` must stay `.offline()`), or telemetry. All tool execution must work without internet access.
- **No Production `.unwrap()` & No Poison Recovery**: Workspace lints deny `clippy::unwrap_used` outside tests, `std::panic::catch_unwind`, and recovering poisoned mutexes via `PoisonError::into_inner()`. Return `ToolError::InvalidInput` / `InvalidOption` / `Execution` instead.
- **Module & Import Hygiene**: Keep non-leaf `mod.rs` files free of business logic (declarations, re-exports, and `register()` only), avoid glob imports (except `use super::*;` in tests, focused local enum imports, and `use gpui_kit::*;` in `ferkit-gpui`), and keep one module per `use` statement.
- **Large-Payload Discipline**: Prefer `input.try_borrow_text()?` or `input.for_each_chunk(...)` over `input.to_text()`, omit multi-megabyte AST duplicates from `ToolOutput.structured`, and call `cancel.check()?` inside loops over large buffers so GPUI's background executor can abort superseded tasks cleanly.
- **Secret Hygiene**: Never persist `OptionSpec::secret == true` values (the GPUI config layer filters them explicitly). Use `zeroize::Zeroizing` for sensitive key/passphrase buffers and avoid printing secrets in error messages or structured output.
- **Domain Isolation**: Tools in one category module must compile when only that category's Cargo feature is enabled. Use `tools/util.rs` for cross-category helpers.
- **Test Isolation**: GPUI tests must use `FerKitWorkspace::new_for_test` (`WorkspaceOptions::isolated()`) so tests never modify the user's real OS configuration file, clipboard, or global hotkeys.
- **License**: All contributions are dual-licensed under `MIT OR Apache-2.0`.
