//! Application bootstrap, global keybindings, and `gpui-kit` window lifecycle.

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::config::{WindowBoundsState, WorkspaceConfig, WorkspaceOptions};
use crate::i18n::Locale;
use crate::theme::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};
use crate::workspace::FerKitWorkspace;

actions!(
    ferkit,
    [
        QuitApp,
        HideApp,
        HideOtherApps,
        MinimizeWindow,
        ZoomWindow,
        OpenSettings,
        ToggleCommandPalette,
        CloseCommandPalette,
        RunTool,
        ToggleTheme,
        ToggleSidebar,
        ToggleSoftWrap,
        ZoomInEditor,
        ZoomOutEditor,
        ResetEditorZoom,
        OpenInputFile,
        SaveOutputFile,
        ClearInput,
        NewTab,
        CloseActiveTab,
        NextTab,
        PrevTab,
        RefreshClipboard,
        ApplySmartDetect,
        CopyOutput,
        PaletteNext,
        PalettePrev,
        PaletteConfirm,
    ]
);

/// Builds and installs the native OS application menu bar (`FerKit`, `File`, `Edit`, `View`, `Window`)
/// localized to `locale`. Safe to call again whenever the user switches UI languages live.
pub(crate) fn set_native_menus(locale: Locale, cx: &mut App) {
    let mut app_items = vec![
        MenuItem::action(locale.menu_settings(), OpenSettings),
        MenuItem::separator(),
    ];
    #[cfg(target_os = "macos")]
    {
        app_items.push(MenuItem::os_submenu("Services", SystemMenuType::Services));
        app_items.push(MenuItem::separator());
        app_items.push(MenuItem::action(locale.menu_hide(), HideApp));
        app_items.push(MenuItem::action(locale.menu_hide_others(), HideOtherApps));
        app_items.push(MenuItem::separator());
    }
    app_items.push(MenuItem::action(locale.menu_quit(), QuitApp));

    cx.set_menus(vec![
        Menu {
            name: "FerKit".into(),
            items: app_items,
            disabled: false,
        },
        Menu {
            name: locale.menu_file().into(),
            items: vec![
                MenuItem::action(locale.menu_new_tab(), NewTab),
                MenuItem::action(locale.menu_close_tab(), CloseActiveTab),
                MenuItem::separator(),
                MenuItem::action(locale.menu_open_file(), OpenInputFile),
                MenuItem::action(locale.menu_save_output(), SaveOutputFile),
            ],
            disabled: false,
        },
        Menu {
            name: locale.menu_edit().into(),
            items: vec![
                MenuItem::os_action(locale.menu_undo(), Undo, OsAction::Undo),
                MenuItem::os_action(locale.menu_redo(), Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(locale.menu_cut(), Cut, OsAction::Cut),
                MenuItem::os_action(locale.menu_copy(), Copy, OsAction::Copy),
                MenuItem::os_action(locale.menu_paste(), Paste, OsAction::Paste),
                MenuItem::os_action(locale.menu_select_all(), SelectAll, OsAction::SelectAll),
            ],
            disabled: false,
        },
        Menu {
            name: locale.menu_view().into(),
            items: vec![
                MenuItem::action(locale.menu_command_palette(), ToggleCommandPalette),
                MenuItem::action(locale.menu_run_now(), RunTool),
                MenuItem::separator(),
                MenuItem::action(locale.menu_toggle_wrap(), ToggleSoftWrap),
                MenuItem::action(locale.menu_zoom_in(), ZoomInEditor),
                MenuItem::action(locale.menu_zoom_out(), ZoomOutEditor),
                MenuItem::action(locale.menu_zoom_reset(), ResetEditorZoom),
                MenuItem::separator(),
                MenuItem::action(locale.menu_toggle_theme(), ToggleTheme),
            ],
            disabled: false,
        },
        Menu {
            name: locale.menu_window().into(),
            items: vec![
                MenuItem::action(locale.menu_minimize(), MinimizeWindow),
                MenuItem::action(locale.menu_zoom_window(), ZoomWindow),
                MenuItem::separator(),
                MenuItem::action(locale.menu_next_tab(), NextTab),
                MenuItem::action(locale.menu_prev_tab(), PrevTab),
            ],
            disabled: false,
        },
    ]);
}

/// Registers all global and palette keybindings using `KeyBinding::load` so `secondary-`
/// resolves cleanly to `Cmd` on macOS and `Ctrl` on Windows/Linux.
pub(crate) fn bind_ferkit_keys(cx: &mut App) {
    let specs: Vec<(&str, Box<dyn Action>, Option<&str>)> = vec![
        ("secondary-q", QuitApp.boxed_clone(), None),
        ("secondary-,", OpenSettings.boxed_clone(), None),
        ("secondary-k", ToggleCommandPalette.boxed_clone(), None),
        ("secondary-b", ToggleSidebar.boxed_clone(), None),
        ("secondary-enter", RunTool.boxed_clone(), None),
        ("secondary-o", OpenInputFile.boxed_clone(), None),
        ("secondary-s", SaveOutputFile.boxed_clone(), None),
        ("secondary-t", NewTab.boxed_clone(), None),
        ("secondary-w", CloseActiveTab.boxed_clone(), None),
        ("ctrl-tab", NextTab.boxed_clone(), None),
        ("ctrl-shift-tab", PrevTab.boxed_clone(), None),
        ("secondary-shift-]", NextTab.boxed_clone(), None),
        ("secondary-shift-[", PrevTab.boxed_clone(), None),
        ("secondary-shift-d", ToggleTheme.boxed_clone(), None),
        ("secondary-shift-c", CopyOutput.boxed_clone(), None),
        ("secondary-shift-k", ClearInput.boxed_clone(), None),
        ("secondary-shift-v", RefreshClipboard.boxed_clone(), None),
        ("alt-z", ToggleSoftWrap.boxed_clone(), None),
        ("secondary-=", ZoomInEditor.boxed_clone(), None),
        ("secondary-+", ZoomInEditor.boxed_clone(), None),
        ("secondary--", ZoomOutEditor.boxed_clone(), None),
        ("secondary-0", ResetEditorZoom.boxed_clone(), None),
        (
            "escape",
            CloseCommandPalette.boxed_clone(),
            Some("FerKitPalette > Input"),
        ),
        (
            "down",
            PaletteNext.boxed_clone(),
            Some("FerKitPalette > Input"),
        ),
        (
            "up",
            PalettePrev.boxed_clone(),
            Some("FerKitPalette > Input"),
        ),
        (
            "enter",
            PaletteConfirm.boxed_clone(),
            Some("FerKitPalette > Input"),
        ),
        (
            "escape",
            CloseCommandPalette.boxed_clone(),
            Some("FerKitPalette"),
        ),
        ("down", PaletteNext.boxed_clone(), Some("FerKitPalette")),
        ("up", PalettePrev.boxed_clone(), Some("FerKitPalette")),
        ("enter", PaletteConfirm.boxed_clone(), Some("FerKitPalette")),
        ("escape", CloseCommandPalette.boxed_clone(), Some("FerKit")),
        #[cfg(target_os = "macos")]
        ("secondary-h", HideApp.boxed_clone(), None),
        #[cfg(target_os = "macos")]
        ("secondary-alt-h", HideOtherApps.boxed_clone(), None),
        #[cfg(target_os = "macos")]
        ("secondary-m", MinimizeWindow.boxed_clone(), None),
    ];

    let bindings: Vec<KeyBinding> = specs
        .into_iter()
        .map(|(keys, action, ctx)| {
            let predicate = ctx.map(|c| {
                KeyBindingContextPredicate::parse(c)
                    .expect("valid FerKit keybinding context")
                    .into()
            });
            KeyBinding::load(keys, action, predicate, false, None, cx)
                .expect("valid FerKit keystroke")
        })
        .collect();

    cx.bind_keys(bindings);
}

/// Restores persisted window bounds when they are valid and intersect at least one connected display;
/// otherwise falls back safely to centered default bounds on the primary display.
fn resolve_initial_window_bounds(saved: Option<WindowBoundsState>, cx: &App) -> WindowBounds {
    let default_bounds = Bounds::centered(
        None,
        size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
        cx,
    );
    let Some(state) = saved else {
        return WindowBounds::Windowed(default_bounds);
    };
    if !state.is_valid(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT) {
        return WindowBounds::Windowed(default_bounds);
    }

    let candidate = Bounds::new(
        point(px(state.x), px(state.y)),
        size(px(state.width), px(state.height)),
    );
    let displays = cx.displays();
    let visible_on_display = displays.is_empty()
        || displays.iter().any(|display| {
            let db = display.bounds();
            let left = f32::from(candidate.origin.x).max(f32::from(db.origin.x));
            let top = f32::from(candidate.origin.y).max(f32::from(db.origin.y));
            let right = f32::from(candidate.origin.x + candidate.size.width)
                .min(f32::from(db.origin.x + db.size.width));
            let bottom = f32::from(candidate.origin.y + candidate.size.height)
                .min(f32::from(db.origin.y + db.size.height));
            (right - left) >= 80.0 && (bottom - top) >= 80.0
        });

    if !visible_on_display {
        tracing::info!(
            x = state.x,
            y = state.y,
            width = state.width,
            height = state.height,
            "persisted window bounds are off-screen; centering on primary display"
        );
        return WindowBounds::Windowed(default_bounds);
    }

    if state.maximized {
        WindowBounds::Maximized(candidate)
    } else {
        WindowBounds::Windowed(candidate)
    }
}

/// Launches the native GPU-accelerated FerKit desktop window via `gpui-kit`.
pub fn run() {
    let launch_req = match crate::launch::LaunchRequest::parse_args(std::env::args_os().skip(1)) {
        Ok(req) => req,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(2);
        }
    };
    let smoke = launch_req.smoke;
    let benchmark = launch_req.benchmark;
    let capture_requested = launch_req.capture_dir.is_some();
    let capture_dir = launch_req.capture_dir.clone();
    if benchmark && !cfg!(feature = "frame-bench") {
        eprintln!("Rebuild ferkit-gpui with --features frame-bench to measure rendering");
        std::process::exit(2);
    }
    if capture_requested && !cfg!(feature = "frame-bench") {
        eprintln!(
            "Rebuild ferkit-gpui with --features frame-bench to capture showcase screenshots"
        );
        std::process::exit(2);
    }

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let (saved_cfg, workspace_options) = if capture_requested {
                (
                    WorkspaceConfig {
                        dark_mode: true,
                        locale: Some("en".to_owned()),
                        ..WorkspaceConfig::default()
                    },
                    WorkspaceOptions::isolated(),
                )
            } else if smoke || benchmark {
                (WorkspaceConfig::default(), WorkspaceOptions::isolated())
            } else {
                (WorkspaceConfig::load(), WorkspaceOptions::desktop())
            };
            let initial_locale = saved_cfg
                .locale
                .as_deref()
                .and_then(Locale::from_code)
                .unwrap_or_else(Locale::detect_system);
            gpui_kit::component::set_locale(initial_locale.code());

            Theme::change(
                if saved_cfg.dark_mode {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );

            cx.on_action(|_: &QuitApp, cx| {
                WorkspaceConfig::flush_pending_saves();
                cx.quit();
            });
            cx.on_action(|_: &HideApp, cx| cx.hide());
            cx.on_action(|_: &HideOtherApps, cx| cx.hide_other_apps());

            bind_ferkit_keys(cx);
            set_native_menus(initial_locale, cx);

            let initial_bounds = if capture_requested {
                WindowBounds::Windowed(Bounds::centered(None, size(px(1400.0), px(880.0)), cx))
            } else {
                resolve_initial_window_bounds(saved_cfg.window_bounds, cx)
            };
            let options = WindowOptions {
                window_bounds: Some(initial_bounds),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                ..TitleBar::window_options()
            };

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title(&format!("FerKit — {}", initial_locale.app_subtitle()));
                let workspace = cx.new(|cx| {
                    FerKitWorkspace::new_with_options(saved_cfg, workspace_options, window, cx)
                });
                // open_window is asynchronous. Activate once the native window exists.
                let view = workspace.clone();
                window.defer(cx, move |window, cx| {
                    cx.activate(true);
                    window.activate_window();
                    if launch_req.has_handoff() {
                        view.update(cx, |ws, cx| {
                            crate::launch::apply_launch_request(ws, &launch_req, window, cx);
                        });
                    }
                    if smoke {
                        smoke_frame(window, view.clone(), 0, std::time::Instant::now());
                    }
                    #[cfg(feature = "frame-bench")]
                    if benchmark {
                        crate::frame_bench::start(view.clone(), window, cx);
                    }
                    #[cfg(feature = "frame-bench")]
                    if let Some(out_dir) = capture_dir {
                        crate::showcase_capture::start(view, window, out_dir, cx);
                    }
                    #[cfg(not(feature = "frame-bench"))]
                    let _ = capture_dir;
                });
                workspace
            })
            .detach_and_log_err(cx);
        });
}

/// Exercise an installed binary with real window draws and isolated configuration.
fn smoke_frame(
    window: &Window,
    workspace: Entity<FerKitWorkspace>,
    frame: usize,
    start: std::time::Instant,
) {
    window.on_next_frame(move |window, cx| {
        let start = if frame == 10 {
            std::time::Instant::now()
        } else {
            start
        };
        if frame == 70 {
            let ws = workspace.read(cx);
            let output_len = ws.output_editor.read(cx).text().len();
            assert!(
                ws.last_error.is_none() && output_len > 0,
                "smoke frame expected clean initial tool execution with non-empty output, got last_error={:?}, output_len={output_len}",
                ws.last_error,
            );
            println!(
                "FerKit GUI ready, 60 frame intervals in {:.2} ms (callbacks, active={}, visible={}, power={:?}, thermal={:?})",
                start.elapsed().as_secs_f64() * 1000.0,
                window.is_window_active(),
                window.is_visible(),
                cx.power_mode(),
                cx.thermal_state()
            );
            cx.quit();
            return;
        }
        workspace.update(cx, |ws, cx| {
            match frame {
                1 => ws.open_settings(cx),
                3 => ws.close_settings(window, cx),
                4 => ws.help_open = true,
                6 => ws.help_open = false,
                _ => {}
            }
            cx.notify();
        });
        smoke_frame(window, workspace, frame + 1, start);
    });
}
