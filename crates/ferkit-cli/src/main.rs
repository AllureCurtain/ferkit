//! `ferkit` — Fast Unix-pipe & AI-Agent friendly CLI powered by `ferkit-core`.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![warn(clippy::wildcard_imports)]

mod airlock_cmd;
mod hooks;
mod mcp;
mod open_gui;
mod scan;
mod setup;

use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use ferkit_core::{
    discover_project_recipes, evaluate_assertions, parse_inline_assertion, BinarySource,
    CancellationToken, Pipeline, ProjectRecipe, RecipeAssertion, RecipeOverride, SmartDetector,
    StepCapture, Tool, ToolCategory, ToolError, ToolInput, ToolOptions, ToolRegistry,
};
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "ferkit",
    version,
    about = "FerKit — Blazing-fast Rust + GPUI developer toolbox (162 offline tools, CLI & MCP engine)"
)]
struct Cli {
    /// Emit all built-in tool JSON Schemas (shortcut for AI Coding Agent discovery)
    #[arg(long, global = true)]
    describe: bool,

    /// Output rendering mode (`text` for human / Unix pipes, `json` for AI Coding Agents)
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Text)]
    output: OutputFormat,

    /// Do not append a trailing newline in `text` output mode (ideal for exact Unix pipes)
    #[arg(short = 'n', long = "no-newline", global = true)]
    no_newline: bool,

    /// Write tool output directly to a file (automatically decodes binary outputs such as PNG/JPEG/SVG unless `--output json` or `.txt`)
    #[arg(short = 'O', long = "out", global = true)]
    out_file: Option<PathBuf>,

    /// Emit raw decoded binary bytes directly to stdout (e.g. `ferkit run qr-generate "hi" -o render=png-data-uri --raw-binary > qr.png`)
    #[arg(long = "raw-binary", global = true)]
    raw_binary: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run a single atomic tool (reads from INPUT argument, `--file`, or `stdin`)
    Run {
        /// Tool ID or alias (e.g. `json-format`, `jq`, `jwt`, `jwt-sign`, `webhook-verify`, `qr`, `msgpack`, `diff`)
        tool: String,

        /// Inline input text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "files")]
        input: Option<String>,

        /// Read input from one or more file or directory paths (repeatable, e.g. `-f a.pdf -f b.pdf`)
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        files: Vec<PathBuf>,

        /// Second inline text input (used by two-pane tools like `text-diff`, `json-diff`, `list-compare`, `json-schema-validate`)
        #[arg(long = "right", conflicts_with = "right_file")]
        right: Option<String>,

        /// Second file path (used by two-pane tools like `text-diff`, `json-diff`, `list-compare`, `json-schema-validate`)
        #[arg(long = "right-file", conflicts_with = "right")]
        right_file: Option<PathBuf>,

        /// Tool options as `key=value` pairs (repeatable, e.g. `-o indent=4 -o sort_keys=true`)
        #[arg(short = 'o', long = "opt")]
        options: Vec<String>,
    },

    /// Execute a multi-tool Recipe pipeline (e.g. `"url-decode | base64-decode | json-format"`)
    Pipe {
        /// Pipe-separated recipe specification
        recipe: String,

        /// Inline input text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Read input from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

        /// Second inline text input when the first pipeline step is a two-pane tool
        #[arg(long = "right", conflicts_with = "right_file")]
        right: Option<String>,

        /// Second file path when the first pipeline step is a two-pane tool
        #[arg(long = "right-file", conflicts_with = "right")]
        right_file: Option<PathBuf>,

        /// Deterministic gate assertion (`jq_expr` or `name:jq_expr`, repeatable; exits 3 on failure)
        #[arg(long = "assert")]
        assertions: Vec<String>,
    },

    /// Run <5ms Smart Detection on input or stdin (optionally `--apply` top tool immediately)
    Detect {
        /// Inline sample text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Read sample from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

        /// Automatically execute the highest-confidence matched tool
        #[arg(long)]
        apply: bool,
    },

    /// Discover and execute project-level recipes in `.ferkit/recipes/`
    Recipes {
        #[command(subcommand)]
        action: RecipesAction,
    },

    /// Inspect registered tools and export JSON Schemas
    Tools {
        #[command(subcommand)]
        action: Option<ToolsAction>,
    },

    /// Start a Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio or HTTP for Claude Code / Cursor / Codex
    Mcp {
        /// Optional comma-separated or repeatable category slugs to expose (`json-data`, `crypto-auth`, `codec`, `network-web`, `text-diff`, `format-dev`, `time-schedule`, `generator`, `table-data`, `image-design`, `file-docs`)
        #[arg(short = 'c', long = "categories", value_delimiter = ',')]
        categories: Vec<String>,

        /// Preset category profile (`full`, `core`, `web`, `crypto`, `data`, `docs`, `minimal`)
        #[arg(long = "profile", value_enum)]
        profile: Option<mcp::McpProfile>,

        /// Tool exposure mode (`all` exposes every tool; `router` exposes 6 compact meta-tools)
        #[arg(long = "mode", value_enum, default_value_t = mcp::McpMode::All)]
        mode: mcp::McpMode,

        /// Allow read-only filesystem access within these directories (repeatable)
        #[arg(long = "allow-dir")]
        allow_dirs: Vec<PathBuf>,

        /// Allow filesystem writes within these directories (repeatable)
        #[arg(long = "allow-write-dir")]
        allow_write_dirs: Vec<PathBuf>,

        /// Directory containing `.ferkit/recipes/` to expose as MCP prompts/tools
        #[arg(long = "recipes-dir")]
        recipes_dir: Option<PathBuf>,

        /// Optional bind address for Streamable HTTP transport (e.g. `127.0.0.1:8787`)
        #[arg(long = "http")]
        http_bind: Option<String>,

        #[command(subcommand)]
        action: Option<McpAction>,

        /// Concurrent tool calls. The default preserves FIFO response order.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=8))]
        jobs: u8,
    },

    /// Offline Reversible Privacy Airlock: seal secrets into `__FK_*__` tokens locally and unseal after AI edits
    Airlock {
        #[command(subcommand)]
        action: AirlockAction,
    },

    /// AI Coding Agent & Git safety hooks (`install`, `check-tool-use`, `check-prompt`, `pre-commit`)
    #[command(visible_alias = "hooks")]
    Hook {
        #[command(subcommand)]
        action: HookAction,
    },

    /// One-command AI Coding Agent setup (MCP Router config, bundled SKILL.md, optional hooks)
    Setup {
        /// Target AI client (`claude-code`, `cursor`, `codex`, `claude-desktop`)
        #[arg(long)]
        client: String,

        /// Project directory to configure (defaults to current working directory)
        #[arg(long)]
        dir: Option<PathBuf>,

        /// Also install safety hooks for supported clients (`claude-code`, `cursor`)
        #[arg(long = "with-hooks")]
        with_hooks: bool,

        /// Allow read-only filesystem access within these directories (repeatable)
        #[arg(long = "allow-dir")]
        allow_dirs: Vec<PathBuf>,

        /// Allow filesystem writes within these directories (repeatable)
        #[arg(long = "allow-write-dir")]
        allow_write_dirs: Vec<PathBuf>,

        /// Directory containing `.ferkit/recipes/` to embed in the MCP server args
        #[arg(long = "recipes-dir")]
        recipes_dir: Option<PathBuf>,

        /// Preview planned changes without writing any files
        #[arg(long = "dry-run")]
        dry_run: bool,
    },

    /// Offline repository secret & PII scanner with Text, JSON, and SARIF 2.1.0 output (exits 3 on findings)
    Scan {
        /// Files or directories to scan (defaults to `.`)
        paths: Vec<PathBuf>,

        /// Optional glob patterns to filter scanned files (repeatable, e.g. `--glob "*.env"`)
        #[arg(long = "glob")]
        globs: Vec<String>,

        /// Report format (`text`, `json`, `sarif`; defaults to `json` when `--output json`, else `text`)
        #[arg(long = "format", value_enum)]
        format: Option<scan::ScanFormat>,

        /// Also detect PII (emails, phones, SSNs, credit cards)
        #[arg(long = "include-pii")]
        include_pii: bool,
    },

    /// Hand off files, diffs, or recipes from CLI to the `ferkit-gui` desktop app
    Open {
        /// Optional tool ID or alias (auto-detected from the first file when omitted)
        tool: Option<String>,

        /// Input file path(s) to open in the GUI (repeatable)
        #[arg(short = 'f', long = "file")]
        files: Vec<PathBuf>,

        /// Second file path for two-pane diff/compare tools
        #[arg(long = "right-file")]
        right_file: Option<PathBuf>,

        /// Project recipe name to open in the GUI
        #[arg(short = 'r', long = "recipe")]
        recipe: Option<String>,

        /// Directory containing `.ferkit/recipes/`
        #[arg(long = "recipes-dir")]
        recipes_dir: Option<PathBuf>,

        /// Tool options as `key=value` pairs (repeatable)
        #[arg(short = 'o', long = "opt")]
        options: Vec<String>,

        /// Open the tool in the GUI without immediately running it
        #[arg(long = "no-run")]
        no_run: bool,

        /// Print the planned `ferkit-gui` invocation without launching it
        #[arg(long = "dry-run")]
        dry_run: bool,
    },

    /// Generate shell auto-completion scripts (`bash`, `zsh`, `fish`, `elvish`, `powershell`)
    Completions {
        /// Target shell
        shell: Shell,
    },
}

#[derive(Debug, Subcommand)]
enum McpAction {
    /// Print ready-to-paste MCP client configuration snippet (`claude-code`, `claude-desktop`, cursor, codex, generic)
    PrintConfig {
        /// Target AI client format
        #[arg(long, default_value = "claude-desktop")]
        client: String,

        /// Optional category allowlist to embed in the generated MCP args
        #[arg(short = 'c', long = "categories", value_delimiter = ',')]
        categories: Vec<String>,

        /// Preset category profile to embed in the generated MCP args
        #[arg(long = "profile", value_enum)]
        profile: Option<mcp::McpProfile>,

        /// Tool exposure mode to embed in the generated MCP args
        #[arg(long = "mode", value_enum)]
        mode: Option<mcp::McpMode>,

        /// Allow read-only filesystem access within these directories (repeatable)
        #[arg(long = "allow-dir")]
        allow_dirs: Vec<PathBuf>,

        /// Allow filesystem writes within these directories (repeatable)
        #[arg(long = "allow-write-dir")]
        allow_write_dirs: Vec<PathBuf>,

        /// Directory containing `.ferkit/recipes/` to embed in the generated MCP args
        #[arg(long = "recipes-dir")]
        recipes_dir: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
#[allow(clippy::large_enum_variant)]
enum RecipesAction {
    /// List project-level recipes discovered from `.ferkit/recipes/`
    List {
        /// Root directory to search for `.ferkit/recipes/` (defaults to current working directory)
        #[arg(long = "dir")]
        dir: Option<PathBuf>,
    },
    /// Run a named project-level recipe from `.ferkit/recipes/`
    Run {
        /// Recipe name (exact match, case-insensitive fallback, with or without `.json`)
        name: String,

        /// Root directory to search for `.ferkit/recipes/` (defaults to current working directory)
        #[arg(long = "dir")]
        dir: Option<PathBuf>,

        /// Read input from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

        /// Inline input text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Second inline text input when the first recipe step is a two-pane tool
        #[arg(long = "right", conflicts_with = "right_file")]
        right: Option<String>,

        /// Second file path when the first recipe step is a two-pane tool
        #[arg(long = "right-file", conflicts_with = "right")]
        right_file: Option<PathBuf>,

        /// Override step options as `[step|tool-id.]key=value` (repeatable)
        #[arg(short = 'o', long = "opt")]
        options: Vec<String>,

        /// Override step options from environment variables as `[step|tool-id.]key=ENV_VAR` (repeatable)
        #[arg(long = "opt-env")]
        opt_env: Vec<String>,

        /// Additional deterministic gate assertions (`jq_expr` or `name:jq_expr`, repeatable; exits 3 on failure)
        #[arg(long = "assert")]
        assertions: Vec<String>,

        /// Skip the recipe's built-in gate assertions
        #[arg(long = "no-assert")]
        no_assert: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ToolsAction {
    /// List available tools (optionally filtered by category or search query)
    List {
        /// Filter by category slug (`json-data`, `crypto-auth`, `codec`, `network-web`, `text-diff`, `format-dev`, `time-schedule`, `generator`, `table-data`, `image-design`, `file-docs`)
        #[arg(short, long)]
        category: Option<String>,

        /// Fuzzy search query across IDs, names, aliases, and keywords
        #[arg(short, long)]
        search: Option<String>,
    },
    /// Show detailed option schema for one tool (or all tools if omitted)
    Describe {
        /// Optional tool ID or alias
        tool: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum AirlockAction {
    /// Seal secrets in text/file/stdin into deterministic `__FK_*__` tokens
    Seal {
        /// Inline input text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Read input from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

        /// Reuse an existing session ID (auto-generated when omitted)
        #[arg(long = "session")]
        session: Option<String>,

        /// Environment variable holding a passphrase to encrypt the session vault
        #[arg(long = "key-env")]
        key_env: Option<String>,

        /// Also seal PII (emails, phones, SSNs, credit cards)
        #[arg(long = "include-pii")]
        include_pii: bool,

        /// Also seal sensitive `.env` key-value assignments
        #[arg(long = "dotenv-keys")]
        dotenv_keys: bool,
    },
    /// Restore previously sealed `__FK_*__` tokens from a local Airlock session
    Unseal {
        /// Inline sealed text (omit to read from `--file` or `stdin`)
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Read sealed text from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

        /// Airlock session ID to unseal with
        #[arg(long = "session")]
        session: String,

        /// Environment variable holding the passphrase used to encrypt the session vault
        #[arg(long = "key-env")]
        key_env: Option<String>,
    },
    /// Inspect non-sensitive token metadata stored in an Airlock session
    Inspect {
        /// Airlock session ID to inspect
        #[arg(long = "session")]
        session: String,

        /// Environment variable holding the passphrase used to encrypt the session vault
        #[arg(long = "key-env")]
        key_env: Option<String>,
    },
    /// Securely remove one or all encrypted Airlock sessions from disk
    Purge {
        /// Specific Airlock session ID to purge
        #[arg(long = "session")]
        session: Option<String>,

        /// Purge all stored Airlock sessions
        #[arg(long = "all")]
        all: bool,
    },
}

#[derive(Debug, Subcommand)]
enum HookAction {
    /// Idempotently install FerKit safety hooks (`claude-code`, `cursor`, `git-pre-commit`)
    Install {
        /// Target client (`claude-code`, `cursor`, `git-pre-commit`)
        #[arg(long)]
        client: String,

        /// Project directory (defaults to current working directory)
        #[arg(long)]
        dir: Option<PathBuf>,

        /// Preview planned hook installation without writing any files
        #[arg(long = "dry-run")]
        dry_run: bool,
    },
    /// Evaluate a Claude Code / Cursor PreToolUse JSON payload from stdin
    CheckToolUse,
    /// Evaluate a UserPromptSubmit / beforeSubmitPrompt JSON payload from stdin
    CheckPrompt,
    /// Scan staged Git files (or explicit file paths) for secrets and invisible bidi chars
    PreCommit {
        /// Optional explicit file paths to scan instead of `git diff --cached`
        files: Vec<PathBuf>,
    },
}

use tracing_subscriber::EnvFilter;

fn init_logging() {
    if std::env::var_os("FERKIT_LOG").is_some() {
        let filter =
            EnvFilter::try_from_env("FERKIT_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(io::stderr)
            .with_target(false)
            .try_init();
    }
}

fn main() -> ExitCode {
    init_logging();
    let cli = Cli::parse();
    let registry = ToolRegistry::with_builtin_tools();

    match dispatch(&cli, &registry) {
        Ok(code) => ExitCode::from(code),
        Err(err)
            if err.chain().any(|cause| {
                cause
                    .downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            }) =>
        {
            ExitCode::SUCCESS
        }
        Err(err) => {
            if cli.output == OutputFormat::Json {
                let payload = json!({
                    "ok": false,
                    "error": format!("{err:#}"),
                });
                let _ = writeln!(
                    io::stdout().lock(),
                    "{}",
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                );
            } else {
                eprintln!("error: {err:#}");
            }
            ExitCode::from(1)
        }
    }
}

fn reject_raw_binary_only(cli: &Cli, context_label: &str) -> Result<()> {
    if cli.raw_binary {
        anyhow::bail!(
            "`--raw-binary` is only supported with `run`, `pipe`, `recipes run`, or `detect --apply` (not `{context_label}`)"
        );
    }
    Ok(())
}

fn reject_unsupported_output_flags(cli: &Cli, context_label: &str) -> Result<()> {
    if cli.out_file.is_some() {
        anyhow::bail!(
            "`--out` / `-O` is only supported with `run`, `pipe`, `recipes run`, `detect --apply`, `airlock seal|unseal`, or `scan` (not `{context_label}`)"
        );
    }
    reject_raw_binary_only(cli, context_label)?;
    Ok(())
}

fn reject_conflicting_raw_binary(cli: &Cli) -> Result<()> {
    if cli.raw_binary && cli.output == OutputFormat::Json {
        anyhow::bail!("`--raw-binary` cannot be combined with `--output json`");
    }
    Ok(())
}

fn parse_mcp_categories(categories: &[String]) -> Result<Option<Vec<ToolCategory>>> {
    if categories.is_empty() {
        return Ok(None);
    }
    let mut parsed = Vec::with_capacity(categories.len());
    for slug in categories {
        let cat = ToolCategory::from_slug(slug).ok_or_else(|| {
            let valid = ToolCategory::ALL
                .iter()
                .map(ToolCategory::slug)
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::anyhow!("unknown MCP category `{slug}` (valid: {valid})")
        })?;
        if !parsed.contains(&cat) {
            parsed.push(cat);
        }
    }
    Ok(Some(parsed))
}

fn resolve_mcp_categories(
    categories: &[String],
    profile: Option<mcp::McpProfile>,
) -> Result<Option<Vec<ToolCategory>>> {
    if profile.is_some() && !categories.is_empty() {
        anyhow::bail!("`--profile` and `--categories` cannot be used together; specify only one");
    }
    if let Some(p) = profile {
        return Ok(p.categories());
    }
    parse_mcp_categories(categories)
}

fn parse_recipe_overrides(
    raw_opts: &[String],
    raw_opt_envs: &[String],
) -> Result<Vec<RecipeOverride>> {
    let mut overrides = Vec::with_capacity(raw_opts.len() + raw_opt_envs.len());
    for spec in raw_opts {
        overrides.push(RecipeOverride::parse(spec)?);
    }
    for env_spec in raw_opt_envs {
        let (lhs, env_var) = env_spec.split_once('=').ok_or_else(|| {
            ToolError::InvalidInput(format!(
                "invalid `--opt-env` value `{env_spec}` (expected `[target.]key=ENV_VAR_NAME`)"
            ))
        })?;
        let lhs = lhs.trim();
        let env_var = env_var.trim();
        if lhs.is_empty() || env_var.is_empty() {
            return Err(ToolError::InvalidInput(format!(
                "invalid `--opt-env` value `{env_spec}` (expected `[target.]key=ENV_VAR_NAME`)"
            ))
            .into());
        }
        let val = std::env::var(env_var).with_context(|| {
            format!("environment variable `{env_var}` referenced by `--opt-env {lhs}={env_var}` is not set")
        })?;
        overrides.push(RecipeOverride::parse(&format!("{lhs}={val}"))?);
    }
    Ok(overrides)
}

fn detect_input_best(
    registry: &ToolRegistry,
    tool_input: &ToolInput,
    want_json: bool,
) -> Option<&'static str> {
    if !want_json {
        return None;
    }
    match tool_input {
        ToolInput::File(_)
        | ToolInput::Bytes(_)
        | ToolInput::MultiFile(_)
        | ToolInput::Directory(_)
        | ToolInput::Pair { .. }
        | ToolInput::BinaryPair { .. }
        | ToolInput::RopePair { .. } => None,
        other => other
            .try_borrow_text()
            .ok()
            .and_then(|s| SmartDetector::detect_best(registry, &s).map(|m| m.tool_id)),
    }
}

fn parse_inline_assertions(raw: &[String]) -> Result<Vec<RecipeAssertion>> {
    let mut out = Vec::with_capacity(raw.len());
    for spec in raw {
        out.push(parse_inline_assertion(spec)?);
    }
    Ok(out)
}

fn dispatch(cli: &Cli, registry: &ToolRegistry) -> Result<u8> {
    if cli.describe {
        reject_unsupported_output_flags(cli, "--describe")?;
        let descriptors = registry.describe_all();
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&descriptors)?
        )?;
        return Ok(0);
    }

    let Some(cmd) = &cli.command else {
        reject_unsupported_output_flags(cli, "tools list")?;
        print_tools_table(registry, None, None, cli.output)?;
        return Ok(0);
    };

    match cmd {
        Commands::Run {
            tool,
            input,
            files,
            right,
            right_file,
            options,
        } => {
            reject_conflicting_raw_binary(cli)?;
            let resolved = registry
                .get(tool)
                .ok_or_else(|| ToolError::UnknownTool(tool.clone()))?;

            let schema = resolved.options_schema();
            let parsed_pairs = parse_kv_flags(options)?;
            let pair_refs: Vec<(&str, &str)> = parsed_pairs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let tool_opts = ToolOptions::from_pairs(&schema, pair_refs)?;

            let tool_input = if files.len() > 1 {
                if right.is_some() || right_file.is_some() {
                    anyhow::bail!("cannot combine multiple --file flags with --right/--right-file");
                }
                if resolved.accepts_multi_file_manifest() {
                    ToolInput::from_multi_file(files.clone())
                } else if resolved.is_two_pane() && files.len() == 2 {
                    if resolved.accepts_binary_pair() {
                        ToolInput::BinaryPair {
                            left: BinarySource::File(files[0].clone()),
                            right: BinarySource::File(files[1].clone()),
                        }
                    } else {
                        let left_text = fs::read_to_string(&files[0]).with_context(|| {
                            format!("failed to read input file `{}`", files[0].display())
                        })?;
                        let right_text = fs::read_to_string(&files[1]).with_context(|| {
                            format!("failed to read input file `{}`", files[1].display())
                        })?;
                        ToolInput::from_pair(left_text, right_text)
                    }
                } else {
                    anyhow::bail!(
                        "tool `{}` does not accept multiple `--file` inputs (received {} files)",
                        resolved.id(),
                        files.len()
                    );
                }
            } else if files.len() == 1 && right.is_none() && right_file.is_none() {
                if resolved.accepts_directory() && files[0].is_dir() {
                    ToolInput::from_directory(&files[0])
                } else {
                    // Pass file handle directly so streaming tools (hash, hex-encode) run in O(1) memory.
                    ToolInput::from_file(&files[0])
                }
            } else if resolved.accepts_binary_pair() && (right.is_some() || right_file.is_some()) {
                let left = match files.first() {
                    Some(path) => BinarySource::File(path.clone()),
                    None => match input.as_deref() {
                        Some(text) => BinarySource::from_inline(text)?,
                        None => {
                            BinarySource::Bytes(read_tool_input_optional(None)?.try_to_bytes()?)
                        }
                    },
                };
                let right = match right_file {
                    Some(path) => BinarySource::File(path.clone()),
                    None => BinarySource::from_inline(right.as_deref().unwrap_or_default())?,
                };
                ToolInput::BinaryPair { left, right }
            } else if right.is_some() || right_file.is_some() {
                let left_text =
                    read_input_optional(input.as_deref(), files.first().map(PathBuf::as_path))?;
                let right_text = read_right_input(right.as_deref(), right_file.as_deref())?;
                ToolInput::from_pair(left_text, right_text)
            } else {
                read_run_input(input.as_deref(), resolved.as_ref(), cli.output)?
            };

            let detected =
                detect_input_best(registry, &tool_input, cli.output == OutputFormat::Json);

            let start = Instant::now();
            let out = resolved.execute(&tool_input, &tool_opts, &CancellationToken::new())?;
            let duration_ms = start.elapsed().as_secs_f64() * 1000.0;

            emit_tool_output(cli, resolved.id(), &out, duration_ms, detected)?;
        }

        Commands::Pipe {
            recipe,
            input,
            file,
            right,
            right_file,
            assertions,
        } => {
            let pipeline = Pipeline::parse(recipe)?;
            let parsed_assertions = parse_inline_assertions(assertions)?;
            let args = PipelineInputArgs {
                input: input.as_deref(),
                file: file.as_deref(),
                right: right.as_deref(),
                right_file: right_file.as_deref(),
            };
            return execute_pipeline(cli, registry, &pipeline, &args, &parsed_assertions);
        }

        Commands::Recipes { action } => match action {
            RecipesAction::List { dir } => {
                reject_unsupported_output_flags(cli, "recipes list")?;
                let root = resolve_recipe_root(dir.as_deref())?;
                let recipes = discover_project_recipes(&root, registry);
                print_recipes_list(&root, &recipes, cli.output)?;
            }
            RecipesAction::Run {
                name,
                dir,
                file,
                input,
                right,
                right_file,
                options,
                opt_env,
                assertions,
                no_assert,
            } => {
                let root = resolve_recipe_root(dir.as_deref())?;
                let recipes = discover_project_recipes(&root, registry);
                let recipe = find_project_recipe(&recipes, name).ok_or_else(|| {
                    if recipes.is_empty() {
                        anyhow::anyhow!(
                            "recipe `{name}` not found (no project recipes discovered under `{}`)",
                            root.display()
                        )
                    } else {
                        let available = recipes
                            .iter()
                            .map(|r| r.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        anyhow::anyhow!("recipe `{name}` not found (available: {available})")
                    }
                })?;
                let overrides = parse_recipe_overrides(options, opt_env)?;
                let pipeline = Pipeline::parse(&recipe.recipe_expr)?
                    .with_option_overrides(registry, &overrides)?;
                let mut effective_assertions: Vec<RecipeAssertion> = if *no_assert {
                    Vec::new()
                } else {
                    recipe.assertions.clone()
                };
                effective_assertions.extend(parse_inline_assertions(assertions)?);
                let args = PipelineInputArgs {
                    input: input.as_deref(),
                    file: file.as_deref(),
                    right: right.as_deref(),
                    right_file: right_file.as_deref(),
                };
                return execute_pipeline(cli, registry, &pipeline, &args, &effective_assertions);
            }
        },

        Commands::Detect { input, file, apply } => {
            if !*apply {
                reject_unsupported_output_flags(cli, "detect (pass `--apply` to export output)")?;
            } else {
                reject_conflicting_raw_binary(cli)?;
            }

            let start = Instant::now();
            let (matches, apply_input) = if let Some(path) = file.as_deref() {
                let matches = SmartDetector::detect_file(registry, path)?;
                (matches, ToolInput::from_file(path))
            } else if let Some(text) = input.as_deref() {
                let matches = SmartDetector::detect(registry, text);
                (matches, ToolInput::from_text(text))
            } else if !io::stdin().is_terminal() {
                let mut bytes = Vec::new();
                io::stdin()
                    .read_to_end(&mut bytes)
                    .context("failed to read stdin")?;
                if bytes.is_empty() {
                    anyhow::bail!(
                        "no input provided (pass an inline argument, `--file <path>`, or pipe via stdin)"
                    );
                }
                let matches = SmartDetector::detect_bytes(registry, &bytes);
                let tool_input = match String::from_utf8(bytes) {
                    Ok(text) => ToolInput::from_text(text),
                    Err(err) => ToolInput::from_bytes(err.into_bytes()),
                };
                (matches, tool_input)
            } else {
                anyhow::bail!(
                    "no input provided (pass an inline argument, `--file <path>`, or pipe via stdin)"
                );
            };
            let detect_ms = start.elapsed().as_secs_f64() * 1000.0;

            if *apply {
                let top = matches.first().ok_or_else(|| {
                    ToolError::InvalidInput("no matching tool detected for input".to_owned())
                })?;
                let resolved = registry
                    .get(top.tool_id)
                    .ok_or_else(|| ToolError::UnknownTool(top.tool_id.to_owned()))?;
                let opts = ToolOptions::from_defaults(&resolved.options_schema());
                let exec_start = Instant::now();
                let out = resolved.execute(&apply_input, &opts, &CancellationToken::new())?;
                let duration_ms = detect_ms + exec_start.elapsed().as_secs_f64() * 1000.0;
                emit_tool_output(cli, resolved.id(), &out, duration_ms, Some(top.tool_id))?;
                return Ok(0);
            }

            if cli.output == OutputFormat::Json {
                let envelope = json!({
                    "ok": true,
                    "data": matches,
                    "meta": {
                        "duration_ms": detect_ms,
                        "detected_type": matches.first().map(|m| m.tool_id),
                    }
                });
                writeln!(
                    io::stdout().lock(),
                    "{}",
                    serde_json::to_string_pretty(&envelope)?
                )?;
            } else if matches.is_empty() {
                writeln!(
                    io::stdout().lock(),
                    "No high-confidence tool match detected."
                )?;
            } else {
                for m in &matches {
                    writeln!(
                        io::stdout().lock(),
                        "{:<18} {:>5.1}%  {} ({})",
                        m.tool_id,
                        m.confidence * 100.0,
                        m.tool_name,
                        m.category.slug()
                    )?;
                }
            }
        }

        Commands::Tools { action } => {
            reject_unsupported_output_flags(cli, "tools")?;
            match action {
                None => print_tools_table(registry, None, None, cli.output)?,
                Some(ToolsAction::List { category, search }) => {
                    print_tools_table(
                        registry,
                        category.as_deref(),
                        search.as_deref(),
                        cli.output,
                    )?;
                }
                Some(ToolsAction::Describe { tool }) => {
                    if let Some(name) = tool {
                        let resolved = registry
                            .get(name)
                            .ok_or_else(|| ToolError::UnknownTool(name.clone()))?;
                        writeln!(
                            io::stdout().lock(),
                            "{}",
                            serde_json::to_string_pretty(&resolved.descriptor())?
                        )?;
                    } else {
                        writeln!(
                            io::stdout().lock(),
                            "{}",
                            serde_json::to_string_pretty(&registry.describe_all())?
                        )?;
                    }
                }
            }
        }

        Commands::Mcp {
            categories,
            profile,
            mode,
            allow_dirs,
            allow_write_dirs,
            recipes_dir,
            http_bind,
            action,
            jobs,
        } => {
            reject_unsupported_output_flags(cli, "mcp")?;
            match action {
                Some(McpAction::PrintConfig {
                    client,
                    categories: sub_categories,
                    profile: sub_profile,
                    mode: sub_mode,
                    allow_dirs: sub_allow_dirs,
                    allow_write_dirs: sub_allow_write_dirs,
                    recipes_dir: sub_recipes_dir,
                }) => {
                    let combined: Vec<String> = categories
                        .iter()
                        .chain(sub_categories.iter())
                        .cloned()
                        .collect();
                    let effective_profile = match (*profile, *sub_profile) {
                        (Some(a), Some(b)) if a != b => {
                            anyhow::bail!("conflicting `--profile` values provided");
                        }
                        (a, b) => b.or(a),
                    };
                    if effective_profile.is_some() && !combined.is_empty() {
                        anyhow::bail!(
                            "`--profile` and `--categories` cannot be used together; specify only one"
                        );
                    }
                    let parsed = parse_mcp_categories(&combined)?.unwrap_or_default();
                    let effective_mode = sub_mode.unwrap_or(*mode);
                    let combined_allow_dirs: Vec<PathBuf> = allow_dirs
                        .iter()
                        .chain(sub_allow_dirs.iter())
                        .cloned()
                        .collect();
                    let combined_allow_write_dirs: Vec<PathBuf> = allow_write_dirs
                        .iter()
                        .chain(sub_allow_write_dirs.iter())
                        .cloned()
                        .collect();
                    let effective_recipes_dir =
                        match (recipes_dir.as_deref(), sub_recipes_dir.as_deref()) {
                            (Some(a), Some(b)) if a != b => {
                                anyhow::bail!("conflicting `--recipes-dir` values provided");
                            }
                            (a, b) => b.or(a),
                        };
                    let opts = mcp::ClientConfigOptions {
                        categories: &parsed,
                        profile: effective_profile,
                        mode: effective_mode,
                        allow_dirs: &combined_allow_dirs,
                        allow_write_dirs: &combined_allow_write_dirs,
                        recipes_dir: effective_recipes_dir,
                    };
                    writeln!(
                        io::stdout().lock(),
                        "{}",
                        mcp::render_client_config_with_options(client, &opts)?
                    )?;
                }
                None => {
                    let filter = resolve_mcp_categories(categories, *profile)?;
                    mcp::run_server(
                        registry,
                        &mcp::McpServerConfig {
                            allowed_categories: filter,
                            mode: *mode,
                            jobs: *jobs,
                            allow_dirs: allow_dirs.clone(),
                            allow_write_dirs: allow_write_dirs.clone(),
                            recipes_dir: recipes_dir.clone(),
                            http_bind: http_bind.clone(),
                        },
                    )?;
                }
            }
        }

        Commands::Airlock { action } => match action {
            AirlockAction::Seal {
                input,
                file,
                session,
                key_env,
                include_pii,
                dotenv_keys,
            } => {
                reject_raw_binary_only(cli, "airlock seal")?;
                airlock_cmd::run_seal(&airlock_cmd::SealRequest {
                    input: input.as_deref(),
                    file: file.as_deref(),
                    session_id: session.as_deref(),
                    key_env: key_env.as_deref(),
                    include_pii: *include_pii,
                    include_dotenv_keys: *dotenv_keys,
                    out_file: cli.out_file.as_deref(),
                    output_json: cli.output == OutputFormat::Json,
                })?;
            }
            AirlockAction::Unseal {
                input,
                file,
                session,
                key_env,
            } => {
                reject_raw_binary_only(cli, "airlock unseal")?;
                airlock_cmd::run_unseal(
                    input.as_deref(),
                    file.as_deref(),
                    session,
                    key_env.as_deref(),
                    cli.out_file.as_deref(),
                    cli.output == OutputFormat::Json,
                )?;
            }
            AirlockAction::Inspect { session, key_env } => {
                reject_unsupported_output_flags(cli, "airlock inspect")?;
                airlock_cmd::run_inspect(
                    session,
                    key_env.as_deref(),
                    cli.output == OutputFormat::Json,
                )?;
            }
            AirlockAction::Purge { session, all } => {
                reject_unsupported_output_flags(cli, "airlock purge")?;
                airlock_cmd::run_purge(session.as_deref(), *all, cli.output == OutputFormat::Json)?;
            }
        },

        Commands::Hook { action } => match action {
            HookAction::Install {
                client,
                dir,
                dry_run,
            } => {
                reject_unsupported_output_flags(cli, "hook install")?;
                let root = resolve_recipe_root(dir.as_deref())?;
                hooks::run_install_hook(client, &root, *dry_run, cli.output == OutputFormat::Json)?;
            }
            HookAction::CheckToolUse => {
                reject_unsupported_output_flags(cli, "hook check-tool-use")?;
                let mut buf = String::new();
                io::stdin()
                    .read_to_string(&mut buf)
                    .context("failed to read hook payload from stdin")?;
                return hooks::run_check_tool_use(&buf);
            }
            HookAction::CheckPrompt => {
                reject_unsupported_output_flags(cli, "hook check-prompt")?;
                let mut buf = String::new();
                io::stdin()
                    .read_to_string(&mut buf)
                    .context("failed to read hook payload from stdin")?;
                return hooks::run_check_prompt(&buf);
            }
            HookAction::PreCommit { files } => {
                reject_unsupported_output_flags(cli, "hook pre-commit")?;
                return hooks::run_pre_commit(files, cli.output == OutputFormat::Json);
            }
        },

        Commands::Setup {
            client,
            dir,
            with_hooks,
            allow_dirs,
            allow_write_dirs,
            recipes_dir,
            dry_run,
        } => {
            reject_unsupported_output_flags(cli, "setup")?;
            let root = resolve_recipe_root(dir.as_deref())?;
            setup::run_setup(&setup::SetupRequest {
                client,
                project_dir: &root,
                with_hooks: *with_hooks,
                allow_dirs,
                allow_write_dirs,
                recipes_dir: recipes_dir.as_deref(),
                dry_run: *dry_run,
                output_json: cli.output == OutputFormat::Json,
            })?;
        }

        Commands::Scan {
            paths,
            globs,
            format,
            include_pii,
        } => {
            reject_raw_binary_only(cli, "scan")?;
            let effective_fmt = format.unwrap_or(if cli.output == OutputFormat::Json {
                scan::ScanFormat::Json
            } else {
                scan::ScanFormat::Text
            });
            return scan::run_scan(
                paths,
                globs,
                effective_fmt,
                *include_pii,
                cli.out_file.as_deref(),
            );
        }

        Commands::Open {
            tool,
            files,
            right_file,
            recipe,
            recipes_dir,
            options,
            no_run,
            dry_run,
        } => {
            reject_unsupported_output_flags(cli, "open")?;
            open_gui::run_open(
                registry,
                &open_gui::OpenGuiRequest {
                    tool: tool.as_deref(),
                    recipe: recipe.as_deref(),
                    recipes_dir: recipes_dir.as_deref(),
                    files,
                    right_file: right_file.as_deref(),
                    options,
                    no_run: *no_run,
                },
                *dry_run,
                cli.output == OutputFormat::Json,
            )?;
        }

        Commands::Completions { shell } => {
            reject_unsupported_output_flags(cli, "completions")?;
            let mut cmd = Cli::command();
            let mut script = Vec::new();
            clap_complete::generate(*shell, &mut cmd, "ferkit", &mut script);
            io::stdout().lock().write_all(&script)?;
        }
    }

    Ok(0)
}

struct PipelineInputArgs<'a> {
    input: Option<&'a str>,
    file: Option<&'a Path>,
    right: Option<&'a str>,
    right_file: Option<&'a Path>,
}

fn execute_pipeline(
    cli: &Cli,
    registry: &ToolRegistry,
    pipeline: &Pipeline,
    args: &PipelineInputArgs<'_>,
    assertions: &[RecipeAssertion],
) -> Result<u8> {
    let &PipelineInputArgs {
        input,
        file,
        right,
        right_file,
    } = args;
    reject_conflicting_raw_binary(cli)?;
    let first = pipeline
        .steps()
        .first()
        .and_then(|s| registry.get(&s.tool_id));
    let first_accepts_empty = first.as_ref().is_some_and(|t| t.accepts_empty_input());
    let tool_input = if right.is_some() || right_file.is_some() {
        let Some(first_tool) = first.as_ref() else {
            let first_id = pipeline
                .steps()
                .first()
                .map(|s| s.tool_id.as_str())
                .unwrap_or_default();
            return Err(ToolError::UnknownTool(first_id.to_owned()).into());
        };
        if !first_tool.is_two_pane() {
            anyhow::bail!(
                "`--right`/`--right-file` requires the first pipeline step (`{}`) to be a two-pane tool",
                first_tool.id()
            );
        }
        if first_tool.accepts_binary_pair() {
            let left = match file {
                Some(path) => BinarySource::File(path.to_path_buf()),
                None => match input {
                    Some(text) => BinarySource::from_inline(text)?,
                    None => BinarySource::Bytes(read_tool_input_optional(None)?.try_to_bytes()?),
                },
            };
            let right_src = match right_file {
                Some(path) => BinarySource::File(path.to_path_buf()),
                None => BinarySource::from_inline(right.unwrap_or_default())?,
            };
            ToolInput::BinaryPair {
                left,
                right: right_src,
            }
        } else {
            let left_text = read_input_optional(input, file)?;
            let right_text = read_right_input(right, right_file)?;
            ToolInput::from_pair(left_text, right_text)
        }
    } else if let Some(p) = file {
        if first.as_ref().is_some_and(|t| t.accepts_directory()) && p.is_dir() {
            ToolInput::from_directory(p)
        } else {
            ToolInput::from_file(p)
        }
    } else if input.is_none()
        && !io::stdin().is_terminal()
        && cli.output == OutputFormat::Text
        && first.as_ref().is_some_and(|t| t.supports_streaming_stdin())
    {
        use std::io::BufRead;
        if !first_accepts_empty && io::stdin().lock().fill_buf()?.is_empty() {
            anyhow::bail!(
                "no input provided (pass an inline argument, --file <path>, or pipe via stdin)"
            );
        }
        ToolInput::Stdin
    } else if first_accepts_empty {
        read_tool_input_optional(input)?
    } else {
        read_tool_input_required(input)?
    };

    let want_json = cli.output == OutputFormat::Json;
    let detected = detect_input_best(registry, &tool_input, want_json);

    let capture = if want_json {
        StepCapture::Capture
    } else {
        StepCapture::Skip
    };
    let report =
        pipeline.execute_with_trace(registry, &tool_input, &CancellationToken::new(), capture)?;

    let gate = if assertions.is_empty() {
        None
    } else {
        Some(evaluate_assertions(&report.final_output, assertions)?)
    };
    let gate_passed = gate.as_ref().is_none_or(|g| g.passed);

    if want_json {
        let mut envelope = json!({
            "ok": gate_passed,
            "data": report.final_output.to_agent_data(),
            "meta": {
                "duration_ms": (report.total_duration_us as f64) / 1000.0,
                "detected_type": detected,
                "steps": report.steps,
            }
        });
        if let Some(gate_report) = &gate {
            if let Some(obj) = envelope.as_object_mut() {
                obj.insert("gate".to_owned(), serde_json::to_value(gate_report)?);
            }
        }
        let rendered = serde_json::to_string_pretty(&envelope)?;
        if let Some(path) = cli.out_file.as_deref() {
            write_output_file(path, rendered.as_bytes())?;
        } else {
            writeln!(io::stdout().lock(), "{rendered}")?;
        }
    } else {
        emit_binary_or_text(
            &report.final_output,
            cli.no_newline,
            cli.out_file.as_deref(),
            cli.raw_binary,
        )?;
        if let Some(gate_report) = &gate {
            if !gate_report.passed {
                for res in gate_report.results.iter().filter(|r| !r.passed) {
                    let detail = res.message.as_deref().unwrap_or(&res.expr);
                    eprintln!("gate failed: {} ({detail})", res.name);
                }
            }
        }
    }
    Ok(if gate_passed {
        0
    } else {
        hooks::GATE_EXIT_CODE
    })
}

fn resolve_recipe_root(dir: Option<&Path>) -> Result<PathBuf> {
    match dir {
        Some(path) => Ok(path.to_path_buf()),
        None => std::env::current_dir().context("failed to determine current working directory"),
    }
}

fn strip_json_suffix(s: &str) -> &str {
    if s.len() >= 5 {
        let split = s.len() - 5;
        if s.is_char_boundary(split) && s[split..].eq_ignore_ascii_case(".json") {
            return &s[..split];
        }
    }
    s
}

fn find_project_recipe<'a>(recipes: &'a [ProjectRecipe], query: &str) -> Option<&'a ProjectRecipe> {
    let normalized = strip_json_suffix(query);
    recipes
        .iter()
        .find(|r| r.name == query || r.name == normalized)
        .or_else(|| {
            recipes.iter().find(|r| {
                r.path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|stem| stem == normalized)
            })
        })
        .or_else(|| {
            recipes.iter().find(|r| {
                r.name.eq_ignore_ascii_case(query) || r.name.eq_ignore_ascii_case(normalized)
            })
        })
        .or_else(|| {
            recipes.iter().find(|r| {
                r.path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(normalized))
            })
        })
}

fn print_recipes_list(root: &Path, recipes: &[ProjectRecipe], mode: OutputFormat) -> Result<()> {
    if mode == OutputFormat::Json {
        let payload: Vec<_> = recipes
            .iter()
            .map(|r| {
                json!({
                    "name": r.name,
                    "path": r.path,
                    "steps": r.steps,
                    "recipe_expr": r.recipe_expr,
                    "description": r.description,
                    "when_to_use": r.when_to_use,
                    "inputs": r.inputs,
                    "assertions": r.assertions,
                })
            })
            .collect();
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
        return Ok(());
    }

    if recipes.is_empty() {
        writeln!(
            io::stdout().lock(),
            "No project recipes found under `{}` (create `.ferkit/recipes/*.json` to add one).",
            root.display()
        )?;
        return Ok(());
    }

    writeln!(
        io::stdout().lock(),
        "{:<24} {:<6} {:<6} DESCRIPTION",
        "NAME",
        "STEPS",
        "GATES"
    )?;
    for r in recipes {
        let summary = r.description.as_deref().unwrap_or(&r.recipe_expr);
        writeln!(
            io::stdout().lock(),
            "{:<24} {:<6} {:<6} {}",
            r.name,
            r.steps.len(),
            r.assertions.len(),
            summary
        )?;
    }
    Ok(())
}

fn emit_plain_text(text: &str, no_newline: bool) -> Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    if !no_newline && !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    out.flush()?;
    Ok(())
}

fn write_output_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create output directory `{}`", parent.display()))?;
    }
    fs::write(path, bytes)
        .with_context(|| format!("failed to write output file `{}`", path.display()))
}

fn emit_binary_or_text(
    out: &ferkit_core::ToolOutput,
    no_newline: bool,
    out_file: Option<&Path>,
    raw_binary: bool,
) -> Result<()> {
    let wants_raw_text_file = out_file
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"));

    if raw_binary {
        let owned;
        let bytes: &[u8] = if let Some((bin_bytes, _mime)) = out.resolved_binary() {
            owned = bin_bytes.into_owned();
            &owned
        } else {
            out.text.as_bytes()
        };
        if let Some(path) = out_file {
            write_output_file(path, bytes)?;
        } else {
            let mut stdout = io::stdout().lock();
            stdout
                .write_all(bytes)
                .context("failed to write binary stdout")?;
            stdout.flush().context("failed to flush binary stdout")?;
        }
        return Ok(());
    }

    if let Some(path) = out_file {
        if !wants_raw_text_file
            || out
                .binary
                .as_ref()
                .is_some_and(|b| b.mime.starts_with("text/plain; charset="))
        {
            if let Some((bin_bytes, _mime)) = out.resolved_binary() {
                return write_output_file(path, &bin_bytes);
            }
        }
        return write_output_file(path, out.text.as_bytes());
    }

    emit_plain_text(&out.text, no_newline)
}

fn emit_tool_output(
    cli: &Cli,
    tool_id: &str,
    out: &ferkit_core::ToolOutput,
    duration_ms: f64,
    detected_type: Option<&str>,
) -> Result<()> {
    if cli.output == OutputFormat::Json {
        let envelope = json!({
            "ok": true,
            "tool": tool_id,
            "data": out.to_agent_data(),
            "meta": {
                "duration_ms": (duration_ms * 1000.0).round() / 1000.0,
                "detected_type": detected_type,
            }
        });
        let rendered = serde_json::to_string_pretty(&envelope)?;
        if let Some(path) = cli.out_file.as_deref() {
            write_output_file(path, rendered.as_bytes())?;
        } else {
            writeln!(io::stdout().lock(), "{rendered}")?;
        }
    } else {
        emit_binary_or_text(out, cli.no_newline, cli.out_file.as_deref(), cli.raw_binary)?;
    }
    Ok(())
}

fn print_tools_table(
    registry: &ToolRegistry,
    category: Option<&str>,
    search: Option<&str>,
    mode: OutputFormat,
) -> Result<()> {
    let parsed_category = match category {
        Some(slug) => Some(ToolCategory::from_slug(slug).ok_or_else(|| {
            let valid: Vec<&str> = ToolCategory::ALL.iter().map(|c| c.slug()).collect();
            ToolError::InvalidOption {
                key: "category".to_owned(),
                reason: format!(
                    "unknown category `{slug}` (valid categories: {})",
                    valid.join(", ")
                ),
            }
        })?),
        None => None,
    };

    let mut list = match search {
        Some(q) => registry.search(q),
        None => registry.list().to_vec(),
    };
    if let Some(cat) = parsed_category {
        list.retain(|t| t.category() == cat);
    }

    if mode == OutputFormat::Json {
        let descriptors: Vec<_> = list.iter().map(|t| t.descriptor()).collect();
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&descriptors)?
        )?;
        return Ok(());
    }

    writeln!(
        io::stdout().lock(),
        "{:<18} {:<15} {:<32} SUMMARY",
        "TOOL ID",
        "CATEGORY",
        "NAME"
    )?;
    for t in list {
        writeln!(
            io::stdout().lock(),
            "{:<18} {:<15} {:<32} {}",
            t.id(),
            t.category().slug(),
            t.name(),
            t.summary()
        )?;
    }
    Ok(())
}

fn parse_kv_flags(raw_flags: &[String]) -> Result<Vec<(String, String)>> {
    let mut out = Vec::with_capacity(raw_flags.len());
    for item in raw_flags {
        let (k, v) = item.split_once('=').ok_or_else(|| {
            ToolError::InvalidInput(format!("option `{item}` must use `key=value` syntax"))
        })?;
        out.push((k.trim().to_owned(), v.to_owned()));
    }
    Ok(out)
}

fn read_run_input(
    inline: Option<&str>,
    tool: &dyn Tool,
    format: OutputFormat,
) -> Result<ToolInput> {
    if inline.is_none()
        && !io::stdin().is_terminal()
        && format == OutputFormat::Text
        && tool.supports_streaming_stdin()
    {
        return Ok(ToolInput::Stdin);
    }
    read_tool_input_optional(inline)
}

/// Reads optional inline text or raw stdin bytes, returning `ToolInput::Bytes` when
/// piped stdin contains non-UTF-8 binary data (e.g. PNG/JPEG/Gzip/DER streams).
fn read_tool_input_optional(inline: Option<&str>) -> Result<ToolInput> {
    if let Some(s) = inline {
        return Ok(ToolInput::from_text(s));
    }
    if !io::stdin().is_terminal() {
        let mut bytes = Vec::new();
        io::stdin()
            .read_to_end(&mut bytes)
            .context("failed to read stdin")?;
        return Ok(match String::from_utf8(bytes) {
            Ok(text) => ToolInput::from_text(text),
            Err(err) => ToolInput::from_bytes(err.into_bytes()),
        });
    }
    Ok(ToolInput::from_text(""))
}

fn read_tool_input_required(inline: Option<&str>) -> Result<ToolInput> {
    let input = read_tool_input_optional(inline)?;
    let is_empty = match &input {
        ToolInput::Empty => true,
        ToolInput::Text(s) => s.is_empty(),
        ToolInput::Bytes(b) => b.is_empty(),
        _ => false,
    };
    if is_empty && inline.is_none() {
        anyhow::bail!(
            "no input provided (pass an inline argument, `--file <path>`, or pipe via stdin)"
        );
    }
    Ok(input)
}

fn read_input_optional(inline: Option<&str>, file: Option<&std::path::Path>) -> Result<String> {
    if let Some(s) = inline {
        return Ok(s.to_owned());
    }
    if let Some(p) = file {
        return fs::read_to_string(p)
            .with_context(|| format!("failed to read input file `{}`", p.display()));
    }
    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .context("failed to read stdin")?;
        return Ok(buf);
    }
    Ok(String::new())
}

fn read_right_input(inline: Option<&str>, file: Option<&std::path::Path>) -> Result<String> {
    if let Some(s) = inline {
        return Ok(s.to_owned());
    }
    if let Some(p) = file {
        return fs::read_to_string(p)
            .with_context(|| format!("failed to read right file `{}`", p.display()));
    }
    Ok(String::new())
}
