use ferkit_core::{Tool, ToolCategory, ToolRegistry};
use serde_json::{json, Map, Value};

use super::sandbox::PathSandbox;

fn generic_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "result": {}
        },
        "required": ["result"]
    })
}

fn build_tool_annotations(idempotent: bool, read_only: bool) -> Value {
    json!({
        "readOnlyHint": read_only,
        "destructiveHint": false,
        "idempotentHint": idempotent,
        "openWorldHint": false
    })
}

pub(super) fn build_tool_input_schema(tool: &dyn Tool, sandbox: &PathSandbox) -> Value {
    let allow_read = sandbox.has_read_access();
    let allow_write = sandbox.has_write_access();
    let mut props = Map::new();

    if tool.is_two_pane() {
        let (left_desc, right_desc) = if tool.accepts_directory() {
            (
                "Left / primary JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)",
                "Right / secondary JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)",
            )
        } else if tool.accepts_binary_pair() {
            (
                "Left / primary binary payload (Base64 Data URI such as `data:<mime>;base64,...` or text)",
                "Right / secondary binary payload (Base64 Data URI such as `data:<mime>;base64,...` or text)",
            )
        } else {
            (
                "Left / primary text buffer",
                "Right / secondary text buffer",
            )
        };
        props.insert(
            "left".to_owned(),
            json!({ "type": "string", "description": left_desc }),
        );
        props.insert(
            "right".to_owned(),
            json!({ "type": "string", "description": right_desc }),
        );
        if allow_read {
            props.insert(
                "left_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local path for left / primary input (mutually exclusive with `left`)"
                }),
            );
            props.insert(
                "right_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local path for right / secondary input (mutually exclusive with `right`)"
                }),
            );
        }
    } else {
        let input_desc = if tool.accepts_multi_file_manifest() {
            "JSON multi-file manifest (`{\"files\":[{\"data\":\"data:application/pdf;base64,...\"}]}`)"
        } else if tool.accepts_directory() {
            "JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)"
        } else {
            "Primary UTF-8 input payload (or Base64 Data URI `data:<mime>;base64,...` for binary tools)"
        };
        props.insert(
            "input".to_owned(),
            json!({ "type": "string", "description": input_desc }),
        );
        if allow_read {
            props.insert(
                "file_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local file path (mutually exclusive with `input`)"
                }),
            );
            if tool.accepts_multi_file_manifest() {
                props.insert(
                    "file_paths".to_owned(),
                    json!({
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered list of sandboxed local file paths (mutually exclusive with `input` and `file_path`)"
                    }),
                );
            }
            if tool.accepts_directory() {
                props.insert(
                    "dir_path".to_owned(),
                    json!({
                        "type": "string",
                        "description": "Sandboxed local directory path (mutually exclusive with `input` and `file_path`)"
                    }),
                );
            }
        }
    }

    if allow_write {
        props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the result atomically (bypasses 6 MiB JSON-RPC limit)"
            }),
        );
    }

    for spec in tool.options_schema() {
        props.insert(spec.key.to_owned(), spec.to_json_schema());
    }

    let required = if allow_read {
        json!([])
    } else if tool.is_two_pane() {
        json!(["left", "right"])
    } else if tool.accepts_empty_input() {
        json!([])
    } else {
        json!(["input"])
    };

    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false
    })
}

fn attach_tool_metadata(
    entry: &mut Value,
    idempotent: bool,
    read_only: bool,
    include_annotations: bool,
    include_output_schema: bool,
) {
    if include_annotations {
        entry["annotations"] = build_tool_annotations(idempotent, read_only);
    }
    if include_output_schema {
        entry["outputSchema"] = generic_output_schema();
    }
}

fn build_pipeline_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut props = Map::new();
    props.insert(
        "recipe".to_owned(),
        json!({
            "type": "string",
            "description": "Pipe-separated tool chain (e.g. `url-decode | base64-decode | json-query filter='.user'`; mutually exclusive with `recipe_name`)"
        }),
    );
    props.insert(
        "recipe_name".to_owned(),
        json!({
            "type": "string",
            "description": "Name of a discovered project recipe in `.ferkit/recipes/*.json` (mutually exclusive with `recipe`)"
        }),
    );
    props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Initial input payload fed into step 1"
        }),
    );
    props.insert(
        "left".to_owned(),
        json!({
            "type": "string",
            "description": "Optional left / primary input when step 1 is a two-pane tool"
        }),
    );
    props.insert(
        "right".to_owned(),
        json!({
            "type": "string",
            "description": "Optional right / secondary input when step 1 is a two-pane tool"
        }),
    );
    props.insert(
        "overrides".to_owned(),
        json!({
            "type": "object",
            "description": "Optional step option overrides object (e.g. `{\"1.indent\": 2, \"sort_keys\": true}`)"
        }),
    );
    props.insert(
        "include_trace".to_owned(),
        json!({
            "type": "boolean",
            "description": "Include per-step timing and output byte counts in the result"
        }),
    );
    props.insert(
        "assertions".to_owned(),
        json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Optional inline jq gate assertions (`\"expr\"` or `\"name:expr\"`) evaluated against the final pipeline output"
        }),
    );
    props.insert(
        "skip_assertions".to_owned(),
        json!({
            "type": "boolean",
            "default": false,
            "description": "Skip evaluating recipe and inline gate assertions (default false)"
        }),
    );
    if sandbox.has_read_access() {
        props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path fed into step 1 (mutually exclusive with `input`)"
            }),
        );
        props.insert(
            "left_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for left input when step 1 is a two-pane tool"
            }),
        );
        props.insert(
            "right_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for right input when step 1 is a two-pane tool"
            }),
        );
    }
    if sandbox.has_write_access() {
        props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the final pipeline result atomically"
            }),
        );
    }

    let mut entry = json!({
        "name": "ferkit_pipeline",
        "description": "Execute a multi-step deterministic FerKit recipe pipeline (inline `recipe` or saved `recipe_name`)",
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        false,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_detect_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut props = Map::new();
    props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Sample text or Base64 Data URI (`data:<mime>;base64,...`) to classify"
        }),
    );
    if sandbox.has_read_access() {
        props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path to inspect via magic bytes & heuristics (mutually exclusive with `input`)"
            }),
        );
    }
    let required = if sandbox.has_read_access() {
        json!([])
    } else {
        json!(["input"])
    };

    let mut entry = json!({
        "name": "ferkit_detect",
        "description": "Run <5ms heuristic Smart Detection on an unknown string, Data URI, or sandboxed file to identify JWT, Gzip, PNG, PDF, X.509 PEM, TOTP, HTTP headers, .env, CIDR, SQL, XML, JSON, YAML, TOML, Cron, Timestamp, Base64, etc.",
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        true,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_list_recipes_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut entry = json!({
        "name": "ferkit_list_recipes",
        "description": "List discovered project recipes from `.ferkit/recipes/*.json` allowed by the active category policy.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        true,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_airlock_seal_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut props = Map::new();
    props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Inline UTF-8 text to seal into reversible `__FK_<KIND>_<NN>__` tokens (mutually exclusive with `file_path`)"
        }),
    );
    if sandbox.has_read_access() {
        props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path to seal (mutually exclusive with `input`)"
            }),
        );
    }
    props.insert(
        "session_id".to_owned(),
        json!({
            "type": "string",
            "description": "Optional airlock session ID (`[A-Za-z0-9_-]`, 1..=64 chars). Omit to create a new session; pass an existing ID to reuse deterministic tokens across files."
        }),
    );
    props.insert(
        "include_pii".to_owned(),
        json!({
            "type": "boolean",
            "default": false,
            "description": "Also seal common PII patterns (emails, IPv4 addresses, phone numbers, Luhn credit cards)"
        }),
    );
    props.insert(
        "include_dotenv_keys".to_owned(),
        json!({
            "type": "boolean",
            "description": "Also seal `.env`-style secret key values (defaults to `true` when sealing a `.env*` file)"
        }),
    );
    let required = if sandbox.has_read_access() {
        json!([])
    } else {
        json!(["input"])
    };

    let mut entry = json!({
        "name": "ferkit_airlock_seal",
        "description": "Seal secrets (and optional `.env` keys / PII) into deterministic `__FK_<KIND>_<NN>__` tokens backed by a local AES-256-GCM encrypted session vault. Raw secrets are never returned over MCP.",
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        false,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_airlock_apply_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut entry = json!({
        "name": "ferkit_airlock_apply",
        "description": "Restore `__FK_<KIND>_<NN>__` tokens from an encrypted airlock session and atomically write the unsealed result to a sandboxed `--allow-write-dir` path. Raw secrets are never returned over MCP.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "session_id": {
                    "type": "string",
                    "description": "Airlock session ID returned by `ferkit_airlock_seal`"
                },
                "input": {
                    "type": "string",
                    "description": "Edited text containing `__FK_<KIND>_<NN>__` tokens to unseal and write to disk"
                },
                "output_path": {
                    "type": "string",
                    "description": "Sandboxed local output file path (`--allow-write-dir`) where unsealed text is written atomically"
                }
            },
            "required": ["session_id", "input", "output_path"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        false,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

pub(super) fn build_mcp_router_tool_list(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let read_only = !sandbox.has_write_access();
    let mut search_entry = json!({
        "name": "ferkit_search_tools",
        "description": "Search allowed FerKit tools by keyword or category slug; returns compact tool IDs, names, aliases, summaries, and input modes.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Optional fuzzy search query across tool IDs, names, aliases, and keywords"
                },
                "category": {
                    "type": "string",
                    "description": "Optional category slug filter (e.g. `json-data`, `codec`, `crypto-auth`, `table-data`, `file-docs`)"
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "default": 20,
                    "description": "Maximum number of matching tools to return (1..=200, default 20)"
                }
            },
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut search_entry,
        true,
        read_only,
        include_annotations,
        include_output_schema,
    );

    let mut describe_entry = json!({
        "name": "ferkit_describe_tool",
        "description": "Return the full JSON Schema, options, and input capabilities for one allowed FerKit tool before calling `ferkit_run`.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "description": "Tool ID, alias, or MCP name (e.g. `json-format`, `jq`, or `ferkit_json_format`)"
                }
            },
            "required": ["tool"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut describe_entry,
        true,
        read_only,
        include_annotations,
        include_output_schema,
    );

    let mut run_props = Map::new();
    run_props.insert(
        "tool".to_owned(),
        json!({
            "type": "string",
            "description": "Tool ID, alias, or MCP name (e.g. `json-format`, `base64-encode`, `text-diff`)"
        }),
    );
    run_props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Primary input payload for single-pane tools"
        }),
    );
    run_props.insert(
        "left".to_owned(),
        json!({
            "type": "string",
            "description": "Left / primary payload for two-pane tools"
        }),
    );
    run_props.insert(
        "right".to_owned(),
        json!({
            "type": "string",
            "description": "Right / secondary payload for two-pane tools"
        }),
    );
    run_props.insert(
        "options".to_owned(),
        json!({
            "type": "object",
            "description": "Optional key-value options object matching the tool's option schema"
        }),
    );
    if sandbox.has_read_access() {
        run_props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for single-pane tools"
            }),
        );
        run_props.insert(
            "file_paths".to_owned(),
            json!({
                "type": "array",
                "items": { "type": "string" },
                "description": "Ordered list of sandboxed local file paths for multi-file tools"
            }),
        );
        run_props.insert(
            "dir_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local directory path for directory tools"
            }),
        );
        run_props.insert(
            "left_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local path for left / primary input on two-pane tools"
            }),
        );
        run_props.insert(
            "right_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local path for right / secondary input on two-pane tools"
            }),
        );
    }
    if sandbox.has_write_access() {
        run_props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the result atomically"
            }),
        );
    }

    let mut run_entry = json!({
        "name": "ferkit_run",
        "description": "Execute any single allowed FerKit tool by ID with validated options (use `ferkit_search_tools` and `ferkit_describe_tool` to discover tools and options).",
        "inputSchema": {
            "type": "object",
            "properties": run_props,
            "required": ["tool"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut run_entry,
        false,
        read_only,
        include_annotations,
        include_output_schema,
    );

    vec![
        search_entry,
        describe_entry,
        run_entry,
        build_pipeline_tool_entry(sandbox, include_annotations, include_output_schema),
        build_detect_tool_entry(sandbox, include_annotations, include_output_schema),
        build_list_recipes_tool_entry(sandbox, include_annotations, include_output_schema),
        build_airlock_seal_tool_entry(sandbox, include_annotations, include_output_schema),
        build_airlock_apply_tool_entry(sandbox, include_annotations, include_output_schema),
    ]
}

pub(super) fn build_mcp_tool_list(
    registry: &ToolRegistry,
    allowed_categories: Option<&[ToolCategory]>,
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let read_only = !sandbox.has_write_access();
    let mut tools = Vec::with_capacity(registry.list().len() + 5);

    for tool in registry.list() {
        if let Some(allowed) = allowed_categories {
            if !allowed.contains(&tool.category()) {
                continue;
            }
        }
        let mcp_name = format!("ferkit_{}", tool.id().replace('-', "_"));
        let mut entry = json!({
            "name": mcp_name,
            "description": format!("[{}] {}", tool.name(), tool.summary()),
            "inputSchema": build_tool_input_schema(tool.as_ref(), sandbox)
        });
        attach_tool_metadata(
            &mut entry,
            tool.is_deterministic(),
            read_only,
            include_annotations,
            include_output_schema,
        );
        tools.push(entry);
    }

    tools.push(build_pipeline_tool_entry(
        sandbox,
        include_annotations,
        include_output_schema,
    ));
    tools.push(build_detect_tool_entry(
        sandbox,
        include_annotations,
        include_output_schema,
    ));
    tools.push(build_list_recipes_tool_entry(
        sandbox,
        include_annotations,
        include_output_schema,
    ));
    if allowed_categories.is_none_or(|allowed| allowed.contains(&ToolCategory::CryptoAuth)) {
        tools.push(build_airlock_seal_tool_entry(
            sandbox,
            include_annotations,
            include_output_schema,
        ));
        tools.push(build_airlock_apply_tool_entry(
            sandbox,
            include_annotations,
            include_output_schema,
        ));
    }

    tools
}
