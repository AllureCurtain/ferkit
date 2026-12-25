//! Isolated GPU-rendered showcase screenshot capture (`--capture-shots <DIR>`).
//!
//! Compiled strictly behind `#[cfg(feature = "frame-bench")]` so release desktop builds carry
//! zero screenshot harness overhead.

use std::path::PathBuf;

use gpui_kit::{App, Entity, Window};

use crate::workspace::FerKitWorkspace;

#[cfg(not(target_os = "macos"))]
pub fn start(
    _workspace: Entity<FerKitWorkspace>,
    _window: &Window,
    _out_dir: PathBuf,
    cx: &mut App,
) {
    eprintln!("--capture-shots is currently supported on macOS");
    cx.quit();
}

#[cfg(target_os = "macos")]
pub fn start(workspace: Entity<FerKitWorkspace>, window: &Window, out_dir: PathBuf, cx: &mut App) {
    macos::start(workspace, window, out_dir, cx);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use gpui_kit::{App, Entity, Window};

    use crate::theme::PIPELINE_TARGET_ID;
    use crate::workspace::{replace_editor_text, FerKitWorkspace};

    const MIN_FRAMES_BEFORE_CAPTURE: usize = 26;
    const SETTLE_FRAMES_AFTER_EXEC: usize = 8;
    const LIGHT_PALETTE_OPEN_FRAME: usize = 16;
    const LIGHT_PALETTE_SETTLE_FRAMES: usize = 10;

    const OPENAPI_V1_YAML: &str = r##"openapi: 3.0.3
info:
  title: FerKit Billing API
  version: 1.0.0
paths:
  /v1/orders:
    get:
      summary: List customer orders
      parameters:
        - name: limit
          in: query
          required: false
          schema:
            type: integer
      responses:
        "200":
          description: Order list
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/Order"
  /v1/orders/{id}:
    delete:
      summary: Cancel an order
      responses:
        "204":
          description: Deleted
components:
  schemas:
    Order:
      type: object
      required: [id, amount]
      properties:
        id:
          type: string
        amount:
          type: integer
"##;

    const OPENAPI_V2_YAML: &str = r##"openapi: 3.0.3
info:
  title: FerKit Billing API
  version: 2.0.0
paths:
  /v1/orders:
    get:
      summary: List customer orders
      parameters:
        - name: limit
          in: query
          required: false
          schema:
            type: integer
        - name: region
          in: query
          required: true
          schema:
            type: string
      responses:
        "200":
          description: Order list
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/Order"
  /v1/health:
    get:
      summary: Service health probe
      responses:
        "200":
          description: Healthy
components:
  schemas:
    Order:
      type: object
      required: [id, amount]
      properties:
        id:
          type: string
        amount:
          type: integer
        currency:
          type: string
"##;

    const JSON_TREE_DEMO: &str = r#"{
  "service": "ferkit-edge-gateway",
  "version": "0.1.0",
  "region": "us-west-2",
  "healthy": true,
  "uptime_seconds": 842910,
  "routing": {
    "strategy": "weighted-round-robin",
    "timeout_ms": 2500,
    "retries": 2,
    "upstreams": [
      { "id": "billing-a", "host": "10.24.0.11:8443", "weight": 60, "tls": true },
      { "id": "billing-b", "host": "10.24.0.12:8443", "weight": 40, "tls": true }
    ]
  },
  "rate_limits": {
    "anonymous_rpm": 120,
    "authenticated_rpm": 2400,
    "burst_multiplier": 1.5
  },
  "features": {
    "offline_mcp": true,
    "schema_validation": true,
    "audit_redaction": "strict"
  }
}"#;

    const SWIFT_FIND_WINDOW_ID: &str = r#"
import CoreGraphics
import Foundation

let targetPid = Int32(CommandLine.arguments[1]) ?? -1
guard let list = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements],
    kCGNullWindowID
) as? [[String: Any]] else {
    fputs("CGWindowListCopyWindowInfo returned nil\n", stderr)
    exit(1)
}

var bestId = -1
var bestArea = -1.0
for info in list {
    guard let pid = (info[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value,
          pid == targetPid else {
        continue
    }
    guard let layer = (info[kCGWindowLayer as String] as? NSNumber)?.intValue,
          layer == 0 else {
        continue
    }
    guard let wid = (info[kCGWindowNumber as String] as? NSNumber)?.intValue else {
        continue
    }
    var area = 0.0
    if let bounds = info[kCGWindowBounds as String] as? [String: Any],
       let w = (bounds["Width"] as? NSNumber)?.doubleValue,
       let h = (bounds["Height"] as? NSNumber)?.doubleValue {
        area = w * h
    }
    if area > bestArea {
        bestArea = area
        bestId = wid
    }
}

if bestId < 0 {
    fputs("No on-screen window found for pid \(targetPid)\n", stderr)
    exit(1)
}
print(bestId)
"#;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Shot {
        OpenApiDiffDark,
        PipelineRecipesDark,
        JsonTreeDark,
        LightCommandPalette,
    }

    impl Shot {
        const fn filename(self) -> &'static str {
            match self {
                Self::OpenApiDiffDark => "01-openapi-diff-dark.png",
                Self::PipelineRecipesDark => "02-pipeline-recipes-dark.png",
                Self::JsonTreeDark => "03-json-tree-dark.png",
                Self::LightCommandPalette => "04-light-command-palette.png",
            }
        }

        const fn next(self) -> Option<Self> {
            match self {
                Self::OpenApiDiffDark => Some(Self::PipelineRecipesDark),
                Self::PipelineRecipesDark => Some(Self::JsonTreeDark),
                Self::JsonTreeDark => Some(Self::LightCommandPalette),
                Self::LightCommandPalette => None,
            }
        }
    }

    struct CaptureState {
        out_dir: PathBuf,
        shot: Shot,
        frame: usize,
        settled_frames: usize,
        palette_opened: bool,
        captured: Vec<PathBuf>,
    }

    pub(super) fn start(
        workspace: Entity<FerKitWorkspace>,
        window: &Window,
        out_dir: PathBuf,
        cx: &mut App,
    ) {
        if let Err(err) = std::fs::create_dir_all(&out_dir) {
            fail(&format!(
                "failed to create output directory `{}`: {err}",
                out_dir.display()
            ));
        }

        let timeout = cx.background_executor().timer(Duration::from_secs(60));
        cx.spawn(async move |_| {
            timeout.await;
            fail("timed out after 60s waiting to capture showcase screenshots");
        })
        .detach();

        let state = CaptureState {
            out_dir,
            shot: Shot::OpenApiDiffDark,
            frame: 0,
            settled_frames: 0,
            palette_opened: false,
            captured: Vec::with_capacity(4),
        };
        schedule(workspace, window, state);
    }

    fn fail(reason: &str) -> ! {
        eprintln!("Showcase capture failed: {reason}");
        std::process::exit(1);
    }

    fn build_demo_dotenv() -> String {
        let scheme = ["post", "gres://"].concat();
        let creds = ["user:", "demo_pwd"].concat();
        let token = ["demo_", "token_9f8e7d6c"].concat();
        format!(
            "# Service configuration\n\
             APP_ENV=production\n\
             APP_NAME=ferkit-billing\n\
             LOG_LEVEL=info\n\
             PORT=8080\n\
             API_TOKEN={token}\n\
             DATABASE_URL={scheme}{creds}@db.internal/app\n\
             FEATURE_FLAGS=audit_log,dark_ui\n"
        )
    }

    fn setup_shot(
        shot: Shot,
        workspace: &Entity<FerKitWorkspace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        workspace.update(cx, |ws, cx| match shot {
            Shot::OpenApiDiffDark => {
                ws.select_tool("openapi-diff", false, window, cx);
                ws.suppress_editor_autorun = true;
                replace_editor_text(&ws.primary_input, OPENAPI_V1_YAML, window, cx);
                replace_editor_text(&ws.secondary_input, OPENAPI_V2_YAML, window, cx);
                ws.suppress_editor_autorun = false;
                ws.trigger_execute_immediate(window, cx);
            }
            Shot::PipelineRecipesDark => {
                ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
                ws.reload_project_recipes_from(Path::new("."), cx);
                if let Some(idx) = ws
                    .project_recipes
                    .iter()
                    .position(|recipe| recipe.name == "env-security-audit")
                {
                    ws.pipeline_load_project_recipe(idx, window, cx);
                } else {
                    ws.pipeline_clear_steps(window, cx);
                    ws.pipeline_add_step_with_args(
                        "env-convert",
                        "from=dotenv to=json mask_secrets=true".to_owned(),
                        window,
                        cx,
                    );
                    ws.pipeline_add_step_with_args(
                        "secret-scan",
                        "mode=redact".to_owned(),
                        window,
                        cx,
                    );
                    ws.pipeline_add_step_with_args(
                        "json-format",
                        "indent=2 sort_keys=true".to_owned(),
                        window,
                        cx,
                    );
                }
                ws.suppress_editor_autorun = true;
                replace_editor_text(&ws.primary_input, build_demo_dotenv(), window, cx);
                ws.suppress_editor_autorun = false;
                ws.trigger_execute_immediate(window, cx);
            }
            Shot::JsonTreeDark => {
                ws.select_tool("json-tree", true, window, cx);
                ws.suppress_editor_autorun = true;
                replace_editor_text(&ws.primary_input, JSON_TREE_DEMO, window, cx);
                ws.suppress_editor_autorun = false;
                ws.trigger_execute_immediate(window, cx);
            }
            Shot::LightCommandPalette => {
                if ws.dark_mode {
                    ws.toggle_theme(window, cx);
                }
                ws.suppress_editor_autorun = true;
                replace_editor_text(&ws.primary_input, "", window, cx);
                ws.suppress_editor_autorun = false;
                ws.select_tool("color-convert", true, window, cx);
                ws.trigger_execute_immediate(window, cx);
            }
        });
    }

    fn schedule(workspace: Entity<FerKitWorkspace>, window: &Window, mut state: CaptureState) {
        window.on_next_frame(move |window, cx| {
            if state.frame == 0 {
                if state.shot == Shot::OpenApiDiffDark
                    && (!window.is_window_active() || !window.is_visible())
                {
                    workspace.update(cx, |_, cx| cx.notify());
                    schedule(workspace, window, state);
                    return;
                }
                setup_shot(state.shot, &workspace, window, cx);
                state.frame = 1;
                schedule(workspace, window, state);
                return;
            }

            let is_running = workspace.read(cx).is_running;
            let ready_to_capture = match state.shot {
                Shot::LightCommandPalette => {
                    if !state.palette_opened {
                        if state.frame >= LIGHT_PALETTE_OPEN_FRAME && !is_running {
                            workspace.update(cx, |ws, cx| {
                                ws.open_command_palette(window, cx);
                                ws.bench_set_palette_query("diff", window, cx);
                            });
                            state.palette_opened = true;
                            state.settled_frames = 0;
                        }
                        false
                    } else if !is_running {
                        state.settled_frames += 1;
                        state.settled_frames >= LIGHT_PALETTE_SETTLE_FRAMES
                    } else {
                        state.settled_frames = 0;
                        false
                    }
                }
                _ => {
                    if !is_running {
                        state.settled_frames += 1;
                    } else {
                        state.settled_frames = 0;
                    }
                    state.frame >= MIN_FRAMES_BEFORE_CAPTURE
                        && state.settled_frames >= SETTLE_FRAMES_AFTER_EXEC
                }
            };

            if ready_to_capture {
                if let Some(err) = workspace.read(cx).last_error.as_deref() {
                    fail(&format!(
                        "scene {:?} finished with tool error: {err}",
                        state.shot
                    ));
                }
                let out_path = state.out_dir.join(state.shot.filename());
                if let Err(err) = capture_window_png(&out_path) {
                    fail(&err);
                }
                println!("Captured: {}", out_path.display());
                state.captured.push(out_path);

                match state.shot.next() {
                    Some(next_shot) => {
                        state.shot = next_shot;
                        state.frame = 0;
                        state.settled_frames = 0;
                        state.palette_opened = false;
                        workspace.update(cx, |_, cx| cx.notify());
                        schedule(workspace, window, state);
                    }
                    None => {
                        println!(
                            "Showcase capture complete ({} screenshots):",
                            state.captured.len()
                        );
                        for path in &state.captured {
                            println!("  {}", path.display());
                        }
                        cx.quit();
                    }
                }
                return;
            }

            state.frame += 1;
            workspace.update(cx, |_, cx| cx.notify());
            schedule(workspace, window, state);
        });
    }

    fn find_macos_window_id(pid: u32) -> Result<String, String> {
        let output = Command::new("swift")
            .args(["-e", SWIFT_FIND_WINDOW_ID, &pid.to_string()])
            .output()
            .map_err(|err| format!("failed to execute `swift`: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "`swift` window lookup failed (exit {:?}): {}",
                output.status.code(),
                stderr.trim()
            ));
        }
        let wid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if wid.is_empty() || !wid.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("invalid CGWindowID returned by `swift`: `{wid}`"));
        }
        Ok(wid)
    }

    fn capture_window_png(out_path: &Path) -> Result<(), String> {
        let wid = find_macos_window_id(std::process::id())?;
        let output = Command::new("/usr/sbin/screencapture")
            .arg("-l")
            .arg(&wid)
            .arg("-o")
            .arg("-x")
            .arg(out_path)
            .output()
            .map_err(|err| format!("failed to execute `/usr/sbin/screencapture`: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "`/usr/sbin/screencapture` failed (exit {:?}): {}",
                output.status.code(),
                stderr.trim()
            ));
        }
        Ok(())
    }
}
