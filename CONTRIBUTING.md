# Contributing to FerKit (`ferkit`)

FerKit is designed so a contributor can add a new tool in **under 5 minutes** and immediately get:
1. **CLI subcommand** (`ferkit run <tool-id> -o key=val` & `ferkit pipe`)
2. **AI Coding Agent / MCP tool** (`ferkit mcp`, `ferkit --describe`, & `ferkit tools describe <tool-id>`)
3. **GPUI Desktop UI** (Sidebar entry, `Cmd+K` / `Ctrl+K` search, auto-generated parameter toolbar with `Switch` / `NumberInput` / `Select` / masked secret `Input`, zero-copy `Rope` dual-pane editor, and Visual Pipeline Composer step)

## Adding a New Tool in 3 Steps

### 1. Implement `ferkit_core::Tool`

Add a struct in `crates/ferkit-core/src/tools/` (zero UI dependencies!):

```rust
use crate::cancel::CancellationToken;
use crate::error::ToolResult;
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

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

Tips for schema & tool traits:
- Override `fn accepts_empty_input(&self) -> bool { true }` for generator/clock/lookup tools that work without stdin; both `ferkit-cli` and `ferkit mcp` derive optional `input` from this method.
- Mark sensitive options (passphrases, HMAC keys, PEM private keys) with `.as_secret()` so `ferkit-gui` renders a masked password input with a reveal toggle, and mark long patterns/queries with `.as_wide()`.

### 2. Register in `register_builtin_tools`

Add `registry.register(ReverseTextTool);` inside `crates/ferkit-core/src/tools/mod.rs`, and add a curated default sample input in `crates/ferkit-gpui/src/workspace/samples.rs` (plus optional syntax highlighter routing in `crates/ferkit-gpui/src/theme.rs`).

### 3. Add Tests & Verify Full Workspace Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Architecture Guidelines

- **Pure-Rust Core (`ferkit-core`)**: Never add UI or windowing dependencies to `ferkit-core`. Keep `#![forbid(unsafe_code)]` enforced across all crates.
- **Large-Payload Discipline**: Prefer `input.try_borrow_text()?` or `input.for_each_chunk(...)` over `input.to_text()`, omit multi-megabyte AST duplicates from `ToolOutput.structured`, and call `cancel.check()?` inside loops over large buffers so GPUI's background executor can abort superseded tasks cleanly.
- **Test Isolation**: GPUI tests must use `FerKitWorkspace::new_for_test` (`WorkspaceOptions::isolated()`) so tests never modify the user's real OS configuration file, clipboard, or global hotkeys.
- **License**: All contributions are dual-licensed under `MIT OR Apache-2.0`.
