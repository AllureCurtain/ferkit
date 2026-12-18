//! Application bootstrap, global keybindings, and `gpui-kit` window lifecycle.

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::config::{WorkspaceConfig, WorkspaceOptions};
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
        ToggleCommandPalette,
        CloseCommandPalette,
        RunTool,
        ToggleTheme,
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
    cx.set_menus(vec![
        Menu {
            name: "FerKit".into(),
            items: vec![
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action(locale.menu_hide(), HideApp),
                MenuItem::action(locale.menu_hide_others(), HideOtherApps),
                MenuItem::separator(),
                MenuItem::action(locale.menu_quit(), QuitApp),
            ],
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
    let specs: [(&str, Box<dyn Action>, Option<&str>); 33] = [
        ("secondary-q", QuitApp.boxed_clone(), None),
        ("secondary-h", HideApp.boxed_clone(), None),
        ("secondary-alt-h", HideOtherApps.boxed_clone(), None),
        ("secondary-m", MinimizeWindow.boxed_clone(), None),
        ("secondary-k", ToggleCommandPalette.boxed_clone(), None),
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
        ("secondary-shift-w", ToggleSoftWrap.boxed_clone(), None),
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

/// Launches the native GPU-accelerated FerKit desktop window via `gpui-kit`.
pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let saved_cfg = WorkspaceConfig::load();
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

            cx.on_action(|_: &QuitApp, cx| cx.quit());
            cx.on_action(|_: &HideApp, cx| cx.hide());
            cx.on_action(|_: &HideOtherApps, cx| cx.hide_other_apps());

            bind_ferkit_keys(cx);
            set_native_menus(initial_locale, cx);

            let bounds = Bounds::centered(
                None,
                size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                cx,
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                ..TitleBar::window_options()
            };

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title(&format!("FerKit — {}", initial_locale.app_subtitle()));
                cx.new(|cx| {
                    FerKitWorkspace::new_with_options(
                        saved_cfg,
                        WorkspaceOptions::desktop(),
                        window,
                        cx,
                    )
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
