//! Multi-language internationalization (`i18n`) for `ferkit-gpui`.
//!
//! Supports English (`en`), Simplified Chinese (`zh-CN`), Traditional Chinese (`zh-TW`),
//! Japanese (`ja`), and Korean (`ko`) with instant live switching and localized search across
//! all built-in tools and toolbar parameters.

use ferkit_core::ToolCategory;

/// Supported desktop UI locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Locale {
    En,
    ZhCn,
    ZhTw,
    Ja,
    Ko,
}

impl Locale {
    pub const ALL: [Locale; 5] = [
        Locale::En,
        Locale::ZhCn,
        Locale::ZhTw,
        Locale::Ja,
        Locale::Ko,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::ZhCn => "简中",
            Self::ZhTw => "繁中",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase().replace('_', "-");
        if lower.is_empty() {
            return None;
        }
        if lower.starts_with("zh-tw")
            || lower.starts_with("zh-hk")
            || lower.starts_with("zh-mo")
            || lower.starts_with("zh-hant")
        {
            Some(Self::ZhTw)
        } else if lower.starts_with("zh") {
            Some(Self::ZhCn)
        } else if lower.starts_with("ja") {
            Some(Self::Ja)
        } else if lower.starts_with("ko") {
            Some(Self::Ko)
        } else if lower.starts_with("en") {
            Some(Self::En)
        } else {
            None
        }
    }

    /// Detects the host OS locale using `FERKIT_LANG` override, native OS APIs via `sys-locale`
    /// (Windows `GetUserDefaultLocaleName`, macOS `CFLocale`, Linux `LC_*`), and standard POSIX
    /// environment variables, defaulting to `En` when unset.
    pub fn detect_system() -> Self {
        if let Ok(val) = std::env::var("FERKIT_LANG") {
            if let Some(locale) = Self::from_code(&val) {
                return locale;
            }
        }
        if let Some(native) = sys_locale::get_locale() {
            if let Some(locale) = Self::from_code(&native) {
                return locale;
            }
        }
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "APPLELOCALE"] {
            if let Ok(val) = std::env::var(var) {
                if let Some(locale) = Self::from_code(&val) {
                    return locale;
                }
            }
        }
        Self::En
    }

    pub(crate) fn ui(self, key: &str) -> &'static str {
        lookup_prefixed(self, "ui", key)
            .or_else(|| lookup_prefixed_exact(Self::En.code(), "ui", key))
            .unwrap_or("")
    }

    fn ui_fmt(self, key: &str, args: &[(&str, &str)]) -> String {
        let template = self.ui(key);
        let mut out = String::with_capacity(template.len() + 16);
        let mut rest = template;
        while let Some(start) = rest.find("%{") {
            out.push_str(&rest[..start]);
            let after_open = &rest[start + 2..];
            if let Some(end) = after_open.find('}') {
                let placeholder = &after_open[..end];
                if let Some((_, val)) = args.iter().find(|(k, _)| *k == placeholder) {
                    out.push_str(val);
                } else {
                    out.push_str(&rest[start..start + 2 + end + 1]);
                }
                rest = &after_open[end + 1..];
            } else {
                out.push_str("%{");
                rest = after_open;
            }
        }
        out.push_str(rest);
        out
    }

    fn ui_fmt_count(self, key: &str, count: usize) -> String {
        let c = count.to_string();
        self.ui_fmt(key, &[("count", &c)])
    }

    // -------------------------------------------------------------------------
    // Window / TitleBar / General chrome
    // -------------------------------------------------------------------------

    pub fn app_subtitle(self) -> &'static str {
        self.ui("app_subtitle")
    }

    pub fn language_tooltip(self) -> &'static str {
        self.ui("language_tooltip")
    }

    pub fn offline_tools_mcp(self, count: usize) -> String {
        self.ui_fmt_count("offline_tools_mcp", count)
    }

    pub fn category_name(self, category: ToolCategory) -> &'static str {
        let slug = category.slug();
        lookup_prefixed(self, "category", slug)
            .or_else(|| lookup_prefixed_exact(Self::En.code(), "category", slug))
            .unwrap_or_else(|| category.display_name())
    }

    // -------------------------------------------------------------------------
    // Sidebar
    // -------------------------------------------------------------------------

    pub fn workflows_recipes(self) -> &'static str {
        self.ui("workflows_recipes")
    }

    pub fn recipe_pipeline_composer(self) -> &'static str {
        self.ui("recipe_pipeline_composer")
    }

    pub fn recipe_pipeline_short(self) -> &'static str {
        self.ui("recipe_pipeline_short")
    }

    pub fn pipeline_btn(self) -> &'static str {
        self.ui("pipeline_btn")
    }

    pub fn pipeline_tip(self) -> &'static str {
        self.ui("pipeline_tip")
    }

    pub fn favorites_label(self, count: usize) -> String {
        self.ui_fmt_count("favorites_label", count)
    }

    pub fn search_tools_hint(self, count: usize) -> String {
        self.ui_fmt_count("search_tools_hint", count)
    }

    pub fn pin_favorite_tip(self) -> &'static str {
        self.ui("pin_favorite_tip")
    }

    pub fn unpin_favorite_tip(self) -> &'static str {
        self.ui("unpin_favorite_tip")
    }

    pub fn smart_detect(self) -> &'static str {
        self.ui("smart_detect")
    }

    pub fn refresh_clipboard_tip(self) -> &'static str {
        self.ui("refresh_clipboard_tip")
    }

    pub fn paste_and_run(self) -> &'static str {
        self.ui("paste_and_run")
    }

    pub fn apply_clipboard(self) -> &'static str {
        self.ui("apply_clipboard")
    }

    pub fn clipboard_idle(self) -> &'static str {
        self.ui("clipboard_idle")
    }

    pub fn show_final(self) -> &'static str {
        self.ui("show_final")
    }

    pub fn patch_bytes(self, formatted_bytes: &str) -> String {
        self.ui_fmt("patch_bytes", &[("bytes", formatted_bytes)])
    }

    pub fn no_parameters(self) -> &'static str {
        self.ui("no_parameters")
    }

    pub fn options_key_val_hint(self, keys: &str) -> String {
        self.ui_fmt("options_key_val_hint", &[("keys", keys)])
    }

    pub fn add_pipeline_step_a11y(self) -> &'static str {
        self.ui("add_pipeline_step_a11y")
    }

    pub fn quick_step_label(self, tool_id: &str) -> &'static str {
        lookup_prefixed(self, "quick_step", tool_id)
            .or_else(|| lookup_prefixed_exact(Self::En.code(), "quick_step", tool_id))
            .unwrap_or("+ Step")
    }

    // -------------------------------------------------------------------------
    // Tabs & Theme
    // -------------------------------------------------------------------------

    pub fn new_tab_tip(self, shortcut: &str) -> String {
        self.ui_fmt("new_tab_tip", &[("shortcut", shortcut)])
    }

    pub fn theme_tip(self, shortcut: &str) -> String {
        self.ui_fmt("theme_tip", &[("shortcut", shortcut)])
    }

    pub fn dark_label(self) -> &'static str {
        self.ui("dark_label")
    }

    pub fn light_label(self) -> &'static str {
        self.ui("light_label")
    }

    // -------------------------------------------------------------------------
    // Toolbar
    // -------------------------------------------------------------------------

    pub fn auto_label(self) -> &'static str {
        self.ui("auto_label")
    }

    pub fn open_label(self) -> &'static str {
        self.ui("open_label")
    }

    pub fn open_tip(self, shortcut: &str) -> String {
        self.ui_fmt("open_tip", &[("shortcut", shortcut)])
    }

    pub fn clear_label(self) -> &'static str {
        self.ui("clear_label")
    }

    pub fn clear_tip(self, shortcut: &str) -> String {
        self.ui_fmt("clear_tip", &[("shortcut", shortcut)])
    }

    pub fn swap_label(self) -> &'static str {
        self.ui("swap_label")
    }

    pub fn swap_tip(self) -> &'static str {
        self.ui("swap_tip")
    }

    pub fn swap_flip_label(self) -> &'static str {
        self.ui("swap_flip_label")
    }

    pub fn swap_flip_tool_tip(self, inv_id: &str) -> String {
        self.ui_fmt("swap_flip_tool_tip", &[("inv_id", inv_id)])
    }

    pub fn swap_flip_dir_tip(self) -> &'static str {
        self.ui("swap_flip_dir_tip")
    }

    pub fn swap_lr_label(self) -> &'static str {
        self.ui("swap_lr_label")
    }

    pub fn swap_lr_tip(self) -> &'static str {
        self.ui("swap_lr_tip")
    }

    pub fn save_label(self) -> &'static str {
        self.ui("save_label")
    }

    pub fn saved_label(self) -> &'static str {
        self.ui("saved_label")
    }

    pub fn save_tip(self, shortcut: &str) -> String {
        self.ui_fmt("save_tip", &[("shortcut", shortcut)])
    }

    pub fn copy_label(self) -> &'static str {
        self.ui("copy_label")
    }

    pub fn copied_label(self) -> &'static str {
        self.ui("copied_label")
    }

    pub fn copy_tip(self, shortcut: &str) -> String {
        self.ui_fmt("copy_tip", &[("shortcut", shortcut)])
    }

    pub fn run_label(self) -> &'static str {
        self.ui("run_label")
    }

    pub fn run_tip(self, shortcut: &str) -> String {
        self.ui_fmt("run_tip", &[("shortcut", shortcut)])
    }

    pub fn running_status(self) -> &'static str {
        self.ui("running_status")
    }

    pub fn ready_status(self) -> &'static str {
        self.ui("ready_status")
    }

    pub fn completed_in(self, ms: f64) -> String {
        let formatted = format!("{ms:.2}");
        self.ui_fmt("completed_in", &[("ms", &formatted)])
    }

    pub fn error_prefix(self, err: &str) -> String {
        self.ui_fmt("error_prefix", &[("err", err)])
    }

    pub fn no_configurable_params(self) -> &'static str {
        self.ui("no_configurable_params")
    }

    pub fn more_options(&self, count: usize) -> String {
        let count_str = count.to_string();
        self.ui_fmt("more_options", &[("count", &count_str)])
    }

    pub fn less_options(&self) -> &'static str {
        self.ui("less_options")
    }

    pub fn pipeline_toolbar_hint(self) -> &'static str {
        self.ui("pipeline_toolbar_hint")
    }

    pub fn pipeline_summary(self) -> &'static str {
        self.ui("pipeline_summary")
    }

    pub fn sidebar_toggle_tip(self, shortcut: &str) -> String {
        format!("{} ({shortcut})", self.ui("sidebar_toggle"))
    }

    pub fn open_file_dialog_title(self) -> &'static str {
        self.ui("open_file_dialog_title")
    }

    pub fn menu_settings(self) -> &'static str {
        self.ui("menu_settings")
    }

    pub fn settings_title(self) -> &'static str {
        self.ui("settings_title")
    }

    pub fn settings_language(self) -> &'static str {
        self.ui("settings_language")
    }

    pub fn settings_appearance(self) -> &'static str {
        self.ui("settings_appearance")
    }

    pub fn settings_clipboard_auto(self) -> &'static str {
        self.ui("settings_clipboard_auto")
    }

    pub fn settings_clipboard_desc(self) -> &'static str {
        self.ui("settings_clipboard_desc")
    }

    pub fn settings_hotkey(self) -> &'static str {
        self.ui("settings_hotkey")
    }

    pub fn settings_hotkey_desc(self) -> &'static str {
        self.ui("settings_hotkey_desc")
    }

    pub fn settings_hotkey_preset(self) -> &'static str {
        self.ui("settings_hotkey_preset")
    }

    pub fn settings_hotkey_active(self) -> &'static str {
        self.ui("settings_hotkey_active")
    }

    pub fn settings_hotkey_disabled(self) -> &'static str {
        self.ui("settings_hotkey_disabled")
    }

    pub fn settings_hotkey_conflict(self) -> &'static str {
        self.ui("settings_hotkey_conflict")
    }

    pub fn settings_data(self) -> &'static str {
        self.ui("settings_data")
    }

    pub fn settings_clear_recents(self) -> &'static str {
        self.ui("settings_clear_recents")
    }

    pub fn settings_reset_options(self) -> &'static str {
        self.ui("settings_reset_options")
    }

    pub fn settings_close(self) -> &'static str {
        self.ui("settings_close")
    }

    pub fn smart_banner_msg(self, tool_name: &str, pct: f32) -> String {
        let pct_str = format!("{pct:.0}");
        self.ui_fmt(
            "smart_banner_msg",
            &[("tool_name", tool_name), ("pct", &pct_str)],
        )
    }

    // -------------------------------------------------------------------------
    // Editor panes & Diff
    // -------------------------------------------------------------------------

    pub fn input_label(self) -> &'static str {
        self.ui("input_label")
    }

    pub fn output_label(self) -> &'static str {
        self.ui("output_label")
    }

    pub fn original_left(self) -> &'static str {
        self.ui("original_left")
    }

    pub fn modified_right(self) -> &'static str {
        self.ui("modified_right")
    }

    pub fn two_pane_titles(
        self,
        tool_id: &str,
        core_default: (&'static str, &'static str, &'static str),
    ) -> (&'static str, &'static str, &'static str) {
        if self == Self::En {
            return core_default;
        }
        let left = lookup_compound(self, "two_pane", tool_id, ".", "left")
            .or_else(|| lookup_locale_static(self, "two_pane.default.left"))
            .unwrap_or(core_default.0);
        let right = lookup_compound(self, "two_pane", tool_id, ".", "right")
            .or_else(|| lookup_locale_static(self, "two_pane.default.right"))
            .unwrap_or(core_default.1);
        let output = lookup_compound(self, "two_pane", tool_id, ".", "output")
            .or_else(|| lookup_locale_static(self, "two_pane.default.output"))
            .unwrap_or(core_default.2);
        (left, right, output)
    }

    pub fn lines_and_bytes(self, lines: usize, formatted_bytes: &str) -> String {
        let lines_str = lines.to_string();
        self.ui_fmt(
            "lines_and_bytes",
            &[("lines", &lines_str), ("bytes", formatted_bytes)],
        )
    }

    pub fn binary_badge(self, name: &str, size: &str) -> String {
        self.ui_fmt("binary_badge", &[("name", name), ("size", size)])
    }

    pub fn detach_binary_tip(self) -> &'static str {
        self.ui("detach_binary_tip")
    }

    pub fn highlighted_matches(self, count: usize) -> String {
        self.ui_fmt_count("highlighted_matches", count)
    }

    pub fn hunks_label(self, count: usize) -> String {
        self.ui_fmt_count("hunks_label", count)
    }

    pub fn virtualized_diff_view(self) -> &'static str {
        self.ui("virtualized_diff_view")
    }

    pub fn split_mode(self) -> &'static str {
        self.ui("split_mode")
    }

    pub fn unified_mode(self) -> &'static str {
        self.ui("unified_mode")
    }

    pub fn computing_diff(self) -> &'static str {
        self.ui("computing_diff")
    }

    pub fn diff_error(self, err: &str) -> String {
        self.ui_fmt("diff_error", &[("err", err)])
    }

    pub fn buffers_identical(self) -> &'static str {
        self.ui("buffers_identical")
    }

    pub fn diff_ready_hint(self) -> &'static str {
        self.ui("diff_ready_hint")
    }

    pub fn input_placeholder(self, open_hint: &str) -> String {
        self.ui_fmt("input_placeholder", &[("open_hint", open_hint)])
    }

    pub fn right_placeholder(self) -> &'static str {
        self.ui("right_placeholder")
    }

    pub fn output_placeholder(self) -> &'static str {
        self.ui("output_placeholder")
    }

    // -------------------------------------------------------------------------
    // Command Palette
    // -------------------------------------------------------------------------

    pub fn palette_placeholder(self, count: usize) -> String {
        self.ui_fmt_count("palette_placeholder", count)
    }

    pub fn no_matching_tools(self) -> &'static str {
        self.ui("no_matching_tools")
    }

    pub fn palette_navigate(self) -> &'static str {
        self.ui("palette_navigate")
    }

    pub fn palette_open(self) -> &'static str {
        self.ui("palette_open")
    }

    pub fn palette_close(self) -> &'static str {
        self.ui("palette_close")
    }

    pub fn palette_results(self, count: usize) -> String {
        self.ui_fmt_count("palette_results", count)
    }

    // -------------------------------------------------------------------------
    // Pipeline Canvas
    // -------------------------------------------------------------------------

    pub fn recipe_steps(self, count: usize) -> String {
        self.ui_fmt_count("recipe_steps", count)
    }

    pub fn pipeline_add_placeholder(self, count: usize) -> String {
        self.ui_fmt_count("pipeline_add_placeholder", count)
    }

    pub fn pipeline_search_placeholder(self) -> &'static str {
        self.ui("pipeline_search_placeholder")
    }

    pub fn pipeline_empty(self) -> &'static str {
        self.ui("pipeline_empty")
    }

    pub fn viewing_label(self) -> &'static str {
        self.ui("viewing_label")
    }

    pub fn inspect_label(self) -> &'static str {
        self.ui("inspect_label")
    }

    pub fn equivalent_cli(self) -> &'static str {
        self.ui("equivalent_cli")
    }

    pub fn copy_cli(self) -> &'static str {
        self.ui("copy_cli")
    }

    pub fn pipeline_input_title(self) -> &'static str {
        self.ui("pipeline_input_title")
    }

    pub fn pipeline_final_output(self) -> &'static str {
        self.ui("pipeline_final_output")
    }

    pub fn pipeline_step_output(self, step_num: usize, tool_id: &str) -> String {
        let step_str = step_num.to_string();
        self.ui_fmt(
            "pipeline_step_output",
            &[("step_num", &step_str), ("tool_id", tool_id)],
        )
    }

    // -------------------------------------------------------------------------
    // Status Bar
    // -------------------------------------------------------------------------

    pub const fn shortcut_hint(self) -> &'static str {
        if cfg!(target_os = "macos") {
            match self {
                Self::En => "⌘K Search · ⌘T Tab · ⌘O Open · ⌘S Save · ⌘↵ Run",
                Self::ZhCn => "⌘K 搜索 · ⌘T 新标签 · ⌘O 打开 · ⌘S 保存 · ⌘↵ 运行",
                Self::ZhTw => "⌘K 搜尋 · ⌘T 新分頁 · ⌘O 開啟 · ⌘S 儲存 · ⌘↵ 執行",
                Self::Ja => "⌘K 検索 · ⌘T タブ · ⌘O 開く · ⌘S 保存 · ⌘↵ 実行",
                Self::Ko => "⌘K 검색 · ⌘T 탭 · ⌘O 열기 · ⌘S 저장 · ⌘↵ 실행",
            }
        } else {
            match self {
                Self::En => {
                    "Ctrl+K Search · Ctrl+T Tab · Ctrl+O Open · Ctrl+S Save · Ctrl+Enter Run"
                }
                Self::ZhCn => {
                    "Ctrl+K 搜索 · Ctrl+T 新标签 · Ctrl+O 打开 · Ctrl+S 保存 · Ctrl+Enter 运行"
                }
                Self::ZhTw => {
                    "Ctrl+K 搜尋 · Ctrl+T 新分頁 · Ctrl+O 開啟 · Ctrl+S 儲存 · Ctrl+Enter 執行"
                }
                Self::Ja => {
                    "Ctrl+K 検索 · Ctrl+T タブ · Ctrl+O 開く · Ctrl+S 保存 · Ctrl+Enter 実行"
                }
                Self::Ko => "Ctrl+K 검색 · Ctrl+T 탭 · Ctrl+O 열기 · Ctrl+S 저장 · Ctrl+Enter 실행",
            }
        }
    }

    pub fn pinned_count(self, count: usize) -> String {
        self.ui_fmt_count("pinned_count", count)
    }

    pub fn tools_mcp_count(self, count: usize) -> String {
        self.ui_fmt_count("tools_mcp_count", count)
    }

    pub fn idle_label(self) -> &'static str {
        self.ui("idle_label")
    }

    pub fn running_short(self) -> &'static str {
        self.ui("running_short")
    }

    pub fn in_out_bytes(self, in_b: &str, out_b: &str) -> String {
        self.ui_fmt("in_out_bytes", &[("in_b", in_b), ("out_b", out_b)])
    }

    // -------------------------------------------------------------------------
    // Localized names & summaries for all built-in tools
    // -------------------------------------------------------------------------

    pub fn tool_name(self, tool_id: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        lookup_prefixed(self, "tool_name", tool_id).unwrap_or(fallback)
    }

    pub fn tool_summary(self, tool_id: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        lookup_prefixed(self, "tool_summary", tool_id).unwrap_or(fallback)
    }

    pub fn option_label(self, key: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        if let Some(v) = lookup_compound(self, "option_label_ctx", key, "::", fallback) {
            return v;
        }
        lookup_prefixed(self, "option_label", key).unwrap_or(fallback)
    }

    /// Returns a localized tooltip / placeholder description for a tool parameter option.
    pub fn option_description(self, key: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        if let Some(v) = lookup_compound(self, "option_description_ctx", key, "::", fallback) {
            return v;
        }
        lookup_prefixed(self, "option_description", key).unwrap_or(fallback)
    }

    pub fn option_search_placeholder(self) -> &'static str {
        self.ui("option_search_placeholder")
    }

    /// Returns a human-friendly localized display label for an option's enum choice value
    /// while preserving technical identifiers (e.g. `HS256`, `SHA256`, `JSON`) unchanged.
    pub fn option_choice_label(self, choice: &'static str) -> &'static str {
        if self == Self::En {
            return choice;
        }
        lookup_prefixed(self, "option_choice", choice).unwrap_or(choice)
    }

    /// Localizes common `ferkit-core` error prefixes / phrases for non-English desktop users
    /// while preserving original technical context and path/line details.
    pub fn localize_error(self, err: &str) -> String {
        if self == Self::En {
            return err.to_owned();
        }
        let replacements: &[(&str, &str)] = match self {
            Self::En => &[],
            Self::ZhCn => &[
                ("pipeline step #", "流水线步骤 #"),
                (") failed: ", ") 失败："),
                ("invalid input:", "输入无效："),
                ("Invalid input:", "输入无效："),
                ("invalid option ", "参数无效 "),
                ("Invalid option:", "参数无效："),
                ("execution failed:", "执行失败："),
                ("Execution failed:", "执行失败："),
                ("unknown tool ", "未知工具 "),
                ("Unknown tool", "未知工具"),
                ("operation cancelled", "操作已取消"),
                ("empty input payload", "输入内容为空"),
                ("Empty input", "输入内容为空"),
                ("Input is empty", "输入内容为空"),
                ("Failed to save output:", "保存输出失败："),
                ("Failed to read file:", "读取文件失败："),
                ("Failed to read dropped files:", "读取拖入文件失败："),
                ("Failed to decode", "解码失败"),
                ("invalid JSON:", "JSON 格式无效："),
                ("Invalid JSON", "JSON 格式无效"),
                ("invalid YAML:", "YAML 格式无效："),
                ("invalid TOML:", "TOML 格式无效："),
                ("invalid Base64", "Base64 格式无效"),
                ("invalid hex", "Hex 十六进制格式无效"),
                ("invalid URL", "URL 格式无效"),
                ("Invalid UTF-8", "UTF-8 编码无效"),
                (
                    "decoded bytes are not UTF-8:",
                    "解码后的字节不是有效的 UTF-8：",
                ),
                ("Signature verification failed", "签名验证失败"),
                ("checksum mismatch", "校验和不匹配"),
            ],
            Self::ZhTw => &[
                ("pipeline step #", "流水線步驟 #"),
                (") failed: ", ") 失敗："),
                ("invalid input:", "輸入無效："),
                ("Invalid input:", "輸入無效："),
                ("invalid option ", "參數無效 "),
                ("Invalid option:", "參數無效："),
                ("execution failed:", "執行失敗："),
                ("Execution failed:", "執行失敗："),
                ("unknown tool ", "未知工具 "),
                ("Unknown tool", "未知工具"),
                ("operation cancelled", "操作已取消"),
                ("empty input payload", "輸入內容為空"),
                ("Empty input", "輸入內容為空"),
                ("Input is empty", "輸入內容為空"),
                ("Failed to save output:", "儲存輸出失敗："),
                ("Failed to read file:", "讀取檔案失敗："),
                ("Failed to read dropped files:", "讀取拖入檔案失敗："),
                ("Failed to decode", "解碼失敗"),
                ("invalid JSON:", "JSON 格式無效："),
                ("Invalid JSON", "JSON 格式無效"),
                ("invalid YAML:", "YAML 格式無效："),
                ("invalid TOML:", "TOML 格式無效："),
                ("invalid Base64", "Base64 格式無效"),
                ("invalid hex", "Hex 十六進位格式無效"),
                ("invalid URL", "URL 格式無效"),
                ("Invalid UTF-8", "UTF-8 編碼無效"),
                (
                    "decoded bytes are not UTF-8:",
                    "解碼後的位元組不是有效的 UTF-8：",
                ),
                ("Signature verification failed", "簽章驗證失敗"),
                ("checksum mismatch", "校驗和不相符"),
            ],
            Self::Ja => &[
                ("pipeline step #", "パイプライン手順 #"),
                (") failed: ", ") 失敗: "),
                ("invalid input:", "入力エラー:"),
                ("Invalid input:", "入力エラー:"),
                ("invalid option ", "オプションエラー "),
                ("Invalid option:", "オプションエラー:"),
                ("execution failed:", "実行失敗:"),
                ("Execution failed:", "実行失敗:"),
                ("unknown tool ", "不明なツール "),
                ("Unknown tool", "不明なツール"),
                ("operation cancelled", "操作がキャンセルされました"),
                ("empty input payload", "入力が空です"),
                ("Empty input", "入力が空です"),
                ("Input is empty", "入力が空です"),
                ("Failed to save output:", "出力の保存に失敗:"),
                ("Failed to read file:", "ファイルの読み込みに失敗:"),
                (
                    "Failed to read dropped files:",
                    "ドロップされたファイルの読み込みに失敗:",
                ),
                ("Failed to decode", "復号に失敗"),
                ("invalid JSON:", "無効な JSON:"),
                ("Invalid JSON", "無効な JSON"),
                ("invalid YAML:", "無効な YAML:"),
                ("invalid TOML:", "無効な TOML:"),
                ("invalid Base64", "無効な Base64"),
                ("invalid hex", "無効な 16 進数"),
                ("invalid URL", "無効な URL"),
                ("Invalid UTF-8", "無効な UTF-8"),
                (
                    "decoded bytes are not UTF-8:",
                    "デコード結果が有効な UTF-8 ではありません:",
                ),
                ("Signature verification failed", "署名検証に失敗しました"),
                ("checksum mismatch", "チェックサム不一致"),
            ],
            Self::Ko => &[
                ("pipeline step #", "파이프라인 단계 #"),
                (") failed: ", ") 실패: "),
                ("invalid input:", "잘못된 입력:"),
                ("Invalid input:", "잘못된 입력:"),
                ("invalid option ", "잘못된 옵션 "),
                ("Invalid option:", "잘못된 옵션:"),
                ("execution failed:", "실행 실패:"),
                ("Execution failed:", "실행 실패:"),
                ("unknown tool ", "알 수 없는 도구 "),
                ("Unknown tool", "알 수 없는 도구"),
                ("operation cancelled", "작업이 취소되었습니다"),
                ("empty input payload", "입력이 비어 있습니다"),
                ("Empty input", "입력이 비어 있습니다"),
                ("Input is empty", "입력이 비어 있습니다"),
                ("Failed to save output:", "출력 저장 실패:"),
                ("Failed to read file:", "파일 읽기 실패:"),
                ("Failed to read dropped files:", "드롭된 파일 읽기 실패:"),
                ("Failed to decode", "디코딩 실패"),
                ("invalid JSON:", "잘못된 JSON:"),
                ("Invalid JSON", "잘못된 JSON"),
                ("invalid YAML:", "잘못된 YAML:"),
                ("invalid TOML:", "잘못된 TOML:"),
                ("invalid Base64", "잘못된 Base64"),
                ("invalid hex", "잘못된 16진수"),
                ("invalid URL", "잘못된 URL"),
                ("Invalid UTF-8", "잘못된 UTF-8"),
                (
                    "decoded bytes are not UTF-8:",
                    "디코딩된 바이트가 유효한 UTF-8이 아닙니다:",
                ),
                ("Signature verification failed", "서명 검증 실패"),
                ("checksum mismatch", "체크섬 불일치"),
            ],
        };
        let mut out = err.to_owned();
        for (en, loc) in replacements {
            if out.contains(en) {
                out = out.replacen(en, loc, 1);
            }
        }
        out
    }

    // -------------------------------------------------------------------------
    // Native OS App Menus, Editor Soft-Wrap / Zoom, Recents, Preview & Recipes
    // -------------------------------------------------------------------------

    pub fn menu_file(self) -> &'static str {
        self.ui("menu_file")
    }

    pub fn menu_edit(self) -> &'static str {
        self.ui("menu_edit")
    }

    pub fn menu_view(self) -> &'static str {
        self.ui("menu_view")
    }

    pub fn menu_window(self) -> &'static str {
        self.ui("menu_window")
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn menu_hide(self) -> &'static str {
        self.ui("menu_hide")
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn menu_hide_others(self) -> &'static str {
        self.ui("menu_hide_others")
    }

    pub fn menu_quit(self) -> &'static str {
        self.ui("menu_quit")
    }

    pub fn menu_new_tab(self) -> &'static str {
        self.ui("menu_new_tab")
    }

    pub fn menu_close_tab(self) -> &'static str {
        self.ui("menu_close_tab")
    }

    pub fn menu_open_file(self) -> &'static str {
        self.ui("menu_open_file")
    }

    pub fn menu_save_output(self) -> &'static str {
        self.ui("menu_save_output")
    }

    pub fn menu_undo(self) -> &'static str {
        self.ui("menu_undo")
    }

    pub fn menu_redo(self) -> &'static str {
        self.ui("menu_redo")
    }

    pub fn menu_cut(self) -> &'static str {
        self.ui("menu_cut")
    }

    pub fn menu_copy(self) -> &'static str {
        self.ui("menu_copy")
    }

    pub fn menu_paste(self) -> &'static str {
        self.ui("menu_paste")
    }

    pub fn menu_select_all(self) -> &'static str {
        self.ui("menu_select_all")
    }

    pub fn menu_command_palette(self) -> &'static str {
        self.ui("menu_command_palette")
    }

    pub fn menu_run_now(self) -> &'static str {
        self.ui("menu_run_now")
    }

    pub fn menu_toggle_wrap(self) -> &'static str {
        self.ui("menu_toggle_wrap")
    }

    pub fn menu_zoom_in(self) -> &'static str {
        self.ui("menu_zoom_in")
    }

    pub fn menu_zoom_out(self) -> &'static str {
        self.ui("menu_zoom_out")
    }

    pub fn menu_zoom_reset(self) -> &'static str {
        self.ui("menu_zoom_reset")
    }

    pub fn menu_toggle_theme(self) -> &'static str {
        self.ui("menu_toggle_theme")
    }

    pub fn menu_minimize(self) -> &'static str {
        self.ui("menu_minimize")
    }

    pub fn menu_next_tab(self) -> &'static str {
        self.ui("menu_next_tab")
    }

    pub fn menu_prev_tab(self) -> &'static str {
        self.ui("menu_prev_tab")
    }

    pub fn menu_zoom_window(self) -> &'static str {
        self.ui("menu_zoom_window")
    }

    pub fn wrap_label(self) -> &'static str {
        self.ui("wrap_label")
    }

    pub fn wrap_tip(self, key: &str) -> String {
        self.ui_fmt("wrap_tip", &[("key", key)])
    }

    pub fn preview_label(self) -> &'static str {
        self.ui("preview_label")
    }

    pub fn code_label(self) -> &'static str {
        self.ui("code_label")
    }

    pub fn visual_preview_title(self) -> &'static str {
        self.ui("visual_preview_title")
    }

    pub fn color_contrast_white(self) -> &'static str {
        self.ui("color_contrast_white")
    }

    pub fn color_contrast_black(self) -> &'static str {
        self.ui("color_contrast_black")
    }

    pub fn save_binary_hint(self) -> &'static str {
        self.ui("save_binary_hint")
    }

    pub fn recents_label(self, count: usize) -> String {
        self.ui_fmt_count("recents_label", count)
    }

    pub fn saved_recipes_label(self, count: usize) -> String {
        self.ui_fmt_count("saved_recipes_label", count)
    }

    pub fn project_recipes_label(self, count: usize) -> String {
        self.ui_fmt_count("project_recipes_label", count)
    }

    pub fn history_section(self) -> &'static str {
        self.ui("history_section")
    }

    pub fn clear_history(self) -> &'static str {
        self.ui("clear_history")
    }

    #[allow(dead_code)]
    pub fn replay_history_tip(self) -> &'static str {
        self.ui("replay_history_tip")
    }

    pub fn add_to_pipeline_tip(self) -> &'static str {
        self.ui("add_to_pipeline_tip")
    }

    pub fn recipe_name_placeholder(self) -> &'static str {
        self.ui("recipe_name_placeholder")
    }

    pub fn save_recipe_btn(self) -> &'static str {
        self.ui("save_recipe_btn")
    }

    pub fn delete_recipe_tip(self) -> &'static str {
        self.ui("delete_recipe_tip")
    }

    pub fn binary_placeholder(self, name: &str, size: &str, path_display: &str) -> String {
        self.ui_fmt(
            "binary_placeholder",
            &[("name", name), ("size", size), ("path", path_display)],
        )
    }

    pub fn font_zoom_dec_tip(self, key: &str) -> String {
        self.ui_fmt("font_zoom_dec_tip", &[("key", key)])
    }

    pub fn font_zoom_reset_tip(self, key: &str) -> String {
        self.ui_fmt("font_zoom_reset_tip", &[("key", key)])
    }

    pub fn font_zoom_inc_tip(self, key: &str) -> String {
        self.ui_fmt("font_zoom_inc_tip", &[("key", key)])
    }
}

fn lookup_static_exact(locale_code: &str, key: &str) -> Option<&'static str> {
    match crate::_rust_i18n_backend().translate(locale_code, key)? {
        std::borrow::Cow::Borrowed(s) => Some(s),
        std::borrow::Cow::Owned(_) => None,
    }
}

fn lookup_locale_static(locale: Locale, key: &str) -> Option<&'static str> {
    if let Some(v) = lookup_static_exact(locale.code(), key) {
        return Some(v);
    }
    if locale == Locale::ZhTw {
        return lookup_static_exact(Locale::ZhCn.code(), key);
    }
    None
}

/// Zero-heap-allocation lookup for `"{prefix}.{key}"` using a 128-byte stack buffer,
/// falling back to a heap `String` only when the combined key exceeds 128 bytes.
fn lookup_prefixed_exact(locale_code: &str, prefix: &str, key: &str) -> Option<&'static str> {
    let total = prefix.len() + 1 + key.len();
    if total <= 128 {
        let mut buf = [0u8; 128];
        buf[..prefix.len()].copy_from_slice(prefix.as_bytes());
        buf[prefix.len()] = b'.';
        buf[prefix.len() + 1..total].copy_from_slice(key.as_bytes());
        if let Ok(full) = std::str::from_utf8(&buf[..total]) {
            return lookup_static_exact(locale_code, full);
        }
    }
    let full = format!("{prefix}.{key}");
    lookup_static_exact(locale_code, &full)
}

fn lookup_prefixed(locale: Locale, prefix: &str, key: &str) -> Option<&'static str> {
    if let Some(v) = lookup_prefixed_exact(locale.code(), prefix, key) {
        return Some(v);
    }
    if locale == Locale::ZhTw {
        return lookup_prefixed_exact(Locale::ZhCn.code(), prefix, key);
    }
    None
}

/// Zero-heap-allocation lookup for `"{prefix}.{part1}{sep}{part2}"` using a 192-byte stack buffer,
/// falling back to a heap `String` only when the combined key exceeds 192 bytes.
fn lookup_compound(
    locale: Locale,
    prefix: &str,
    part1: &str,
    sep: &str,
    part2: &str,
) -> Option<&'static str> {
    let total = prefix.len() + 1 + part1.len() + sep.len() + part2.len();
    if total <= 192 {
        let mut buf = [0u8; 192];
        let mut pos = 0;
        buf[pos..pos + prefix.len()].copy_from_slice(prefix.as_bytes());
        pos += prefix.len();
        buf[pos] = b'.';
        pos += 1;
        buf[pos..pos + part1.len()].copy_from_slice(part1.as_bytes());
        pos += part1.len();
        buf[pos..pos + sep.len()].copy_from_slice(sep.as_bytes());
        pos += sep.len();
        buf[pos..pos + part2.len()].copy_from_slice(part2.as_bytes());
        if let Ok(full) = std::str::from_utf8(&buf[..total]) {
            return lookup_locale_static(locale, full);
        }
    }
    let full = format!("{prefix}.{part1}{sep}{part2}");
    lookup_locale_static(locale, &full)
}

/// Returns all localized names and summaries for `tool_id` across non-English locales.
pub fn localized_search_texts(tool_id: &str) -> Vec<&'static str> {
    let mut out = Vec::with_capacity(8);
    for locale in [Locale::ZhCn, Locale::ZhTw, Locale::Ja, Locale::Ko] {
        if let Some(v) = lookup_prefixed(locale, "tool_name", tool_id) {
            out.push(v);
        }
        if let Some(v) = lookup_prefixed(locale, "tool_summary", tool_id) {
            out.push(v);
        }
    }
    out
}

/// Checks if a search query matches ANY localized name or summary of `tool_id`
/// (enables typing Chinese/Japanese/Korean keywords in `Cmd+K` regardless of active locale).
pub fn tool_matches_localized_query(tool_id: &str, query_lower: &str) -> bool {
    localized_search_texts(tool_id)
        .into_iter()
        .any(|text| text.to_lowercase().contains(query_lower))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferkit_core::ToolRegistry;
    use std::collections::{BTreeMap, BTreeSet};

    fn parse_locale_yaml_sections(
        raw: &str,
        locale_name: &str,
    ) -> BTreeMap<String, BTreeSet<String>> {
        let mut sections: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut current_section: Option<String> = None;
        for (line_idx, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if !line.starts_with(' ') && trimmed.ends_with(':') {
                let sec = trimmed.trim_end_matches(':').to_owned();
                let prev = sections.insert(sec.clone(), BTreeSet::new());
                assert!(
                    prev.is_none(),
                    "duplicate top-level section `{sec}` in locales/{locale_name}.yml at line {}",
                    line_idx + 1
                );
                current_section = Some(sec);
                continue;
            }
            if let Some(sec) = current_section.as_deref() {
                if let Some(rest) = trimmed.strip_prefix('"') {
                    if let Some((key, _)) = rest.split_once("\":") {
                        let inserted = sections
                            .get_mut(sec)
                            .expect("section exists")
                            .insert(key.to_owned());
                        assert!(
                            inserted,
                            "duplicate key `{sec}.{key}` in locales/{locale_name}.yml at line {}",
                            line_idx + 1
                        );
                    }
                }
            }
        }
        sections
    }

    #[test]
    fn i18n_coverage_all_tools_and_options() {
        let registry = ToolRegistry::with_builtin_tools();
        let backend = crate::_rust_i18n_backend();

        for locale in Locale::ALL {
            let code = locale.code();
            for tool in registry.list() {
                let name_key = format!("tool_name.{}", tool.id());
                assert!(
                    backend.translate(code, &name_key).is_some(),
                    "missing `{name_key}` in locales/{code}.yml"
                );
                let summary_key = format!("tool_summary.{}", tool.id());
                assert!(
                    backend.translate(code, &summary_key).is_some(),
                    "missing `{summary_key}` in locales/{code}.yml"
                );
                for spec in tool.options_schema() {
                    let opt_key = format!("option_label.{}", spec.key);
                    let translated = backend.translate(code, &opt_key);
                    assert!(
                        translated.is_some(),
                        "missing `{opt_key}` (used by `{}`) in locales/{code}.yml",
                        tool.id()
                    );
                    assert!(
                        !translated.unwrap().contains("as_compact"),
                        "`{opt_key}` in locales/{code}.yml contains corrupted `.as_compact` suffix"
                    );
                    if locale != Locale::En {
                        let desc_ctx_key =
                            format!("option_description_ctx.{}::{}", spec.key, spec.description);
                        let desc_key = format!("option_description.{}", spec.key);
                        let desc_translated = backend
                            .translate(code, &desc_ctx_key)
                            .or_else(|| backend.translate(code, &desc_key));
                        assert!(
                            desc_translated.as_deref().is_some_and(|s| !s.trim().is_empty()),
                            "missing `{desc_ctx_key}` or `{desc_key}` (used by `{}`) in locales/{code}.yml",
                            tool.id()
                        );
                    }
                }
            }
            for key in [
                "ui.sidebar_toggle",
                "ui.open_file_dialog_title",
                "ui.menu_settings",
                "ui.settings_title",
                "ui.settings_hotkey",
                "ui.settings_clipboard_auto",
                "ui.pipeline_toolbar_hint",
                "ui.pipeline_summary",
                "ui.key_capture",
                "ui.history_section",
                "ui.clear_history",
                "ui.replay_history_tip",
                "ui.add_to_pipeline_tip",
                "ui.project_recipes_label",
                "ui.preview_prev_page",
                "ui.preview_next_page",
                "ui.preview_side_by_side",
                "ui.preview_split_view",
                "ui.preview_zoom_fit",
                "ui.preview_reset_crop",
                "ui.preview_crop_hint",
                "ui.preview_toc",
                "ui.preview_extract_selected",
            ] {
                assert!(
                    backend.translate(code, key).is_some(),
                    "missing `{key}` in locales/{code}.yml"
                );
            }
        }
    }

    #[test]
    fn locale_yaml_key_sets_aligned() {
        let locale_files = [
            ("en", include_str!("../locales/en.yml")),
            ("zh-CN", include_str!("../locales/zh-CN.yml")),
            ("zh-TW", include_str!("../locales/zh-TW.yml")),
            ("ja", include_str!("../locales/ja.yml")),
            ("ko", include_str!("../locales/ko.yml")),
        ];
        let parsed: Vec<(&str, BTreeMap<String, BTreeSet<String>>)> = locale_files
            .into_iter()
            .map(|(code, raw)| (code, parse_locale_yaml_sections(raw, code)))
            .collect();

        let en_sections = &parsed[0].1;
        for section in [
            "ui",
            "category",
            "quick_step",
            "two_pane",
            "option_label_ctx",
        ] {
            let expected = en_sections
                .get(section)
                .unwrap_or_else(|| panic!("missing section `{section}` in locales/en.yml"));
            assert!(
                !expected.is_empty(),
                "section `{section}` should not be empty"
            );
            for (code, sections) in &parsed[1..] {
                let actual = sections
                    .get(section)
                    .unwrap_or_else(|| panic!("missing section `{section}` in locales/{code}.yml"));
                assert_eq!(
                    actual, expected,
                    "section `{section}` key set mismatch between en.yml and {code}.yml"
                );
            }
        }

        for (code, sections) in &parsed {
            let ui = &sections["ui"];
            assert!(
                ui.contains("key_capture"),
                "missing ui.key_capture in {code}.yml"
            );
            for dead in ["code", "native_name", "short_badge"] {
                assert!(
                    !ui.contains(dead),
                    "dead key ui.{dead} should be removed from {code}.yml"
                );
            }
        }

        for locale in Locale::ALL {
            for cat in ToolCategory::ALL {
                assert!(!locale.category_name(cat).is_empty());
            }
            for rendered in [
                locale.offline_tools_mcp(162),
                locale.favorites_label(3),
                locale.search_tools_hint(162),
                locale.smart_banner_msg("JSON", 95.0),
                locale.completed_in(1.25),
                locale.binary_placeholder("a.png", "4 KB", "/tmp/a.png"),
                locale.wrap_tip("Alt+Z"),
                locale.font_zoom_inc_tip("Cmd++"),
                locale.project_recipes_label(2),
            ] {
                assert!(
                    !rendered.contains("%{"),
                    "unreplaced placeholder in `{rendered}` for locale {}",
                    locale.code()
                );
            }
        }
    }
}
