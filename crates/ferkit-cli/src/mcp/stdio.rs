use std::io::{BufRead, Write};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use ferkit_core::{CancellationToken, ToolCategory, ToolRegistry};
use serde_json::{json, Value};

use super::handlers::handle_tool_call;
use super::sandbox::PathSandbox;
use super::session::{remove_in_flight, rpc_err, CallContext, IncomingAction, McpSession};
use super::{run_server, McpMode, McpServerConfig};

/// Shared line-delimited JSON-RPC frame writer protected by a mutex so concurrent worker
/// threads never interleave partial frames.
pub(super) type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

enum WorkerJob {
    Emit(Value),
    ToolCall {
        req_id: Value,
        req_key: String,
        req_seq: u64,
        params: Value,
        ctx: Box<CallContext>,
        cancel: CancellationToken,
    },
}

/// Legacy stdio entry point kept for backwards compatibility.
#[allow(dead_code)]
pub fn run_stdio_server(
    registry: &ToolRegistry,
    allowed_categories: Option<Vec<ToolCategory>>,
    mode: McpMode,
    jobs: u8,
) -> Result<()> {
    run_server(
        registry,
        &McpServerConfig {
            allowed_categories,
            mode,
            jobs,
            ..Default::default()
        },
    )
}

/// Runs the line-delimited JSON-RPC 2.0 MCP server loop over arbitrary `BufRead` / `Write`
/// streams (used by both `run_server` over stdio and integration tests).
pub fn run_stdio_with_io<R: BufRead>(
    registry: &ToolRegistry,
    config: &McpServerConfig,
    reader: R,
    writer: Box<dyn Write + Send>,
) -> Result<()> {
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs)?;
    let jobs = config.jobs.clamp(1, 8);
    let mut session = McpSession::from_server_config(config, sandbox);
    let shared_writer: SharedWriter = Arc::new(Mutex::new(writer));

    let (tx, rx) = mpsc::sync_channel::<WorkerJob>(32);
    let receiver = Mutex::new(rx);
    let rx = &receiver;

    std::thread::scope(move |scope| -> Result<()> {
        let mut workers = Vec::with_capacity(usize::from(jobs));
        for _ in 0..jobs {
            let in_flight = Arc::clone(&session.in_flight);
            let out_writer = Arc::clone(&shared_writer);
            workers.push(scope.spawn(move || -> Result<()> {
                loop {
                    let job = rx.lock().expect("MCP stdio receiver mutex poisoned").recv();
                    let Ok(job) = job else { break };
                    let resp = match job {
                        WorkerJob::Emit(v) => v,
                        WorkerJob::ToolCall {
                            req_id,
                            req_key,
                            req_seq,
                            params,
                            ctx,
                            cancel,
                        } => {
                            let started = Instant::now();
                            let resp = handle_tool_call(
                                req_id,
                                &params,
                                registry,
                                &ctx,
                                &cancel,
                                Some(&out_writer),
                            );
                            remove_in_flight(&in_flight, &req_key, req_seq);
                            tracing::debug!(
                                request_id = %req_key,
                                elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
                                cancelled = cancel.is_cancelled(),
                                "completed MCP tools/call"
                            );
                            resp
                        }
                    };
                    write_frame(&out_writer, &resp)?;
                }
                Ok(())
            }));
        }

        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            let req: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(err) => {
                    tracing::warn!(?err, "failed to parse incoming MCP JSON-RPC frame");
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": {
                            "code": -32700,
                            "message": format!("Parse error: {err}"),
                        }
                    });
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session, &shared_writer)? {
                        break;
                    }
                    continue;
                }
            };

            match session.classify_message(&req, registry) {
                IncomingAction::None => {}
                IncomingAction::Respond(resp) => {
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session, &shared_writer)? {
                        break;
                    }
                }
                IncomingAction::ExecuteToolCall {
                    req_id,
                    req_key,
                    req_seq,
                    params,
                    ctx,
                    cancel,
                } => {
                    let job = WorkerJob::ToolCall {
                        req_id,
                        req_key,
                        req_seq,
                        params,
                        ctx,
                        cancel,
                    };
                    if !queue_job(&tx, job, &session, &shared_writer)? {
                        break;
                    }
                }
            }
        }

        drop(tx);
        for worker in workers {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("MCP worker panicked"))??;
        }
        Ok(())
    })
}

fn queue_job(
    tx: &mpsc::SyncSender<WorkerJob>,
    job: WorkerJob,
    session: &McpSession,
    writer: &SharedWriter,
) -> Result<bool> {
    match tx.try_send(job) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Disconnected(_)) => return Ok(false),
        Err(mpsc::TrySendError::Full(WorkerJob::Emit(resp))) => write_frame(writer, &resp)?,
        Err(mpsc::TrySendError::Full(WorkerJob::ToolCall {
            req_id,
            req_key,
            req_seq,
            ..
        })) => {
            remove_in_flight(&session.in_flight, &req_key, req_seq);
            write_frame(writer, &rpc_err(req_id, -32000, "Server busy, retry later"))?;
        }
    }
    Ok(true)
}

fn write_frame(writer: &SharedWriter, frame: &Value) -> Result<()> {
    let line = serde_json::to_string(frame)?;
    let mut guard = writer.lock().expect("MCP stdio writer mutex poisoned");
    writeln!(guard, "{line}")?;
    guard.flush()?;
    Ok(())
}

pub(super) fn emit_progress(
    writer: Option<&SharedWriter>,
    token: Option<&Value>,
    progress: usize,
    total: usize,
    message: &str,
) {
    if let (Some(w), Some(tok)) = (writer, token) {
        let frame = json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": {
                "progressToken": tok,
                "progress": progress,
                "total": total,
                "message": message,
            }
        });
        let _ = write_frame(w, &frame);
    }
}
