//! `ferkit` — Fast Unix-pipe & AI-Agent friendly CLI powered by `ferkit-core`.

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

mod mcp;

use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use ferkit_core::{
    discover_project_recipes, CancellationToken, Pipeline, ProjectRecipe, SmartDetector,
    ToolCategory, ToolError, ToolInput, ToolOptions, ToolRegistry,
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
        #[arg(conflicts_with = "file")]
        input: Option<String>,

        /// Read input from a file path
        #[arg(short = 'f', long = "file", conflicts_with = "input")]
        file: Option<PathBuf>,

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

    /// Start a Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio for Claude Code / Cursor / Codex
    Mcp {
        /// Optional comma-separated or repeatable category slugs to expose (`json-data`, `crypto-auth`, `codec`, `network-web`, `text-diff`, `format-dev`, `time-schedule`, `generator`, `table-data`, `image-design`, `file-docs`)
        #[arg(short = 'c', long = "categories", value_delimiter = ',')]
        categories: Vec<String>,

        /// Preset category profile (`full`, `core`, `web`, `crypto`, `data`, `docs`, `minimal`)
        #[arg(long = "profile", value_enum)]
        profile: Option<mcp::McpProfile>,

        /// Tool exposure mode (`all` exposes every tool; `router` exposes 5 compact meta-tools)
        #[arg(long = "mode", value_enum, default_value_t = mcp::McpMode::All)]
        mode: mcp::McpMode,

        #[command(subcommand)]
        action: Option<McpAction>,

        /// Concurrent tool calls. The default preserves FIFO response order.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=8))]
        jobs: u8,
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
    },
}

#[derive(Debug, Subcommand)]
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
        Ok(()) => ExitCode::SUCCESS,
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

fn reject_unsupported_output_flags(cli: &Cli, context_label: &str) -> Result<()> {
    if cli.out_file.is_some() {
        anyhow::bail!(
            "`--out` / `-O` is only supported with `run`, `pipe`, `recipes run`, or `detect --apply` (not `{context_label}`)"
        );
    }
    if cli.raw_binary {
        anyhow::bail!(
            "`--raw-binary` is only supported with `run`, `pipe`, `recipes run`, or `detect --apply` (not `{context_label}`)"
        );
    }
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

fn dispatch(cli: &Cli, registry: &ToolRegistry) -> Result<()> {
    if cli.describe {
        reject_unsupported_output_flags(cli, "--describe")?;
        let descriptors = registry.describe_all();
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&descriptors)?
        )?;
        return Ok(());
    }

    let Some(cmd) = &cli.command else {
        reject_unsupported_output_flags(cli, "tools list")?;
        print_tools_table(registry, None, None, cli.output)?;
        return Ok(());
    };

    match cmd {
        Commands::Run {
            tool,
            input,
            file,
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

            let tool_input =
                if resolved.accepts_binary_pair() && (right.is_some() || right_file.is_some()) {
                    use ferkit_core::BinarySource;
                    let left = match file {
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
                    let left_text = read_input_optional(input.as_deref(), file.as_deref())?;
                    let right_text = read_right_input(right.as_deref(), right_file.as_deref())?;
                    ToolInput::from_pair(left_text, right_text)
                } else if let Some(p) = file.as_deref() {
                    // Pass file handle directly so streaming tools (hash, hex-encode) run in O(1) memory.
                    ToolInput::from_file(p)
                } else {
                    read_run_input(input.as_deref(), resolved.id(), cli.output)?
                };

            // Only run SmartDetector when JSON metadata actually includes `detected_type`.
            let detected = if cli.output == OutputFormat::Json {
                match &tool_input {
                    ToolInput::File(_)
                    | ToolInput::Bytes(_)
                    | ToolInput::Pair { .. }
                    | ToolInput::BinaryPair { .. }
                    | ToolInput::RopePair { .. } => None,
                    other => other
                        .try_borrow_text()
                        .ok()
                        .and_then(|s| SmartDetector::detect_best(registry, &s).map(|m| m.tool_id)),
                }
            } else {
                None
            };

            let start = Instant::now();
            let out = resolved.execute(&tool_input, &tool_opts, &CancellationToken::new())?;
            let duration_ms = start.elapsed().as_secs_f64() * 1000.0;

            emit_tool_output(
                resolved.id(),
                &out,
                duration_ms,
                detected,
                cli.output,
                cli.no_newline,
                cli.out_file.as_deref(),
                cli.raw_binary,
            )?;
        }

        Commands::Pipe {
            recipe,
            input,
            file,
        } => {
            let pipeline = Pipeline::parse(recipe)?;
            execute_pipeline(cli, registry, &pipeline, input.as_deref(), file.as_deref())?;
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
                let pipeline = Pipeline::parse(&recipe.recipe_expr)?;
                execute_pipeline(cli, registry, &pipeline, input.as_deref(), file.as_deref())?;
            }
        },

        Commands::Detect { input, file, apply } => {
            if !*apply {
                reject_unsupported_output_flags(cli, "detect (pass `--apply` to export output)")?;
            } else {
                reject_conflicting_raw_binary(cli)?;
            }
            let raw = read_input_required(input.as_deref(), file.as_deref())?;
            let start = Instant::now();
            let matches = SmartDetector::detect(registry, &raw);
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
                let out = resolved.execute(
                    &ToolInput::from_text(raw),
                    &opts,
                    &CancellationToken::new(),
                )?;
                let duration_ms = detect_ms + exec_start.elapsed().as_secs_f64() * 1000.0;
                emit_tool_output(
                    resolved.id(),
                    &out,
                    duration_ms,
                    Some(top.tool_id),
                    cli.output,
                    cli.no_newline,
                    cli.out_file.as_deref(),
                    cli.raw_binary,
                )?;
                return Ok(());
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
                    writeln!(
                        io::stdout().lock(),
                        "{}",
                        mcp::render_client_config(
                            client,
                            &parsed,
                            effective_profile,
                            effective_mode,
                        )?
                    )?;
                }
                None => {
                    let filter = resolve_mcp_categories(categories, *profile)?;
                    mcp::run_stdio_server(registry, filter, *mode, *jobs)?;
                }
            }
        }

        Commands::Completions { shell } => {
            reject_unsupported_output_flags(cli, "completions")?;
            let mut cmd = Cli::command();
            let mut script = Vec::new();
            clap_complete::generate(*shell, &mut cmd, "ferkit", &mut script);
            io::stdout().lock().write_all(&script)?;
        }
    }

    Ok(())
}

fn execute_pipeline(
    cli: &Cli,
    registry: &ToolRegistry,
    pipeline: &Pipeline,
    input: Option<&str>,
    file: Option<&Path>,
) -> Result<()> {
    reject_conflicting_raw_binary(cli)?;
    let first = pipeline
        .steps()
        .first()
        .and_then(|s| registry.get(&s.tool_id));
    let first_accepts_empty = first.as_ref().is_some_and(|t| t.accepts_empty_input());
    let tool_input = if let Some(p) = file {
        ToolInput::from_file(p)
    } else if input.is_none()
        && !io::stdin().is_terminal()
        && cli.output == OutputFormat::Text
        && first.as_ref().is_some_and(|t| can_stream(t.id()))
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
    let detected = if want_json {
        match &tool_input {
            ToolInput::File(_) | ToolInput::Bytes(_) => None,
            other => other
                .try_borrow_text()
                .ok()
                .and_then(|s| SmartDetector::detect_best(registry, &s).map(|m| m.tool_id)),
        }
    } else {
        None
    };

    let report =
        pipeline.execute_with_trace(registry, &tool_input, &CancellationToken::new(), want_json)?;

    if want_json {
        let envelope = json!({
            "ok": true,
            "data": report.final_output.to_agent_data(),
            "meta": {
                "duration_ms": (report.total_duration_us as f64) / 1000.0,
                "detected_type": detected,
                "steps": report.steps,
            }
        });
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
    }
    Ok(())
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

    writeln!(io::stdout().lock(), "{:<24} {:<7} RECIPE", "NAME", "STEPS")?;
    for r in recipes {
        writeln!(
            io::stdout().lock(),
            "{:<24} {:<7} {}",
            r.name,
            r.steps.len(),
            r.recipe_expr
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

#[allow(clippy::too_many_arguments)]
fn emit_tool_output(
    tool_id: &str,
    out: &ferkit_core::ToolOutput,
    duration_ms: f64,
    detected_type: Option<&str>,
    mode: OutputFormat,
    no_newline: bool,
    out_file: Option<&Path>,
    raw_binary: bool,
) -> Result<()> {
    if mode == OutputFormat::Json {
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
        if let Some(path) = out_file {
            write_output_file(path, rendered.as_bytes())?;
        } else {
            writeln!(io::stdout().lock(), "{rendered}")?;
        }
    } else {
        emit_binary_or_text(out, no_newline, out_file, raw_binary)?;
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

fn can_stream(id: &str) -> bool {
    matches!(
        id,
        "hash" | "hex-encode" | "base64-encode" | "jsonl-convert" | "csv-query"
    )
}

fn read_run_input(inline: Option<&str>, id: &str, format: OutputFormat) -> Result<ToolInput> {
    if inline.is_none()
        && !io::stdin().is_terminal()
        && format == OutputFormat::Text
        && can_stream(id)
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

fn read_input_required(inline: Option<&str>, file: Option<&std::path::Path>) -> Result<String> {
    let text = read_input_optional(inline, file)?;
    if text.is_empty() && inline.is_none() && file.is_none() {
        anyhow::bail!(
            "no input provided (pass an inline argument, `--file <path>`, or pipe via stdin)"
        );
    }
    Ok(text)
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
