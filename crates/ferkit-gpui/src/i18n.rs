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
        let full = format!("ui.{key}");
        lookup_locale_static(self, &full)
            .or_else(|| lookup_static_exact(Self::En.code(), &full))
            .unwrap_or("")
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
        match self {
            Self::En => format!("{count} offline tools + MCP"),
            Self::ZhCn => format!("{count} 个离线工具 + MCP"),
            Self::ZhTw => format!("{count} 個離線工具 + MCP"),
            Self::Ja => format!("{count} オフラインツール + MCP"),
            Self::Ko => format!("{count}개 오프라인 도구 + MCP"),
        }
    }

    pub const fn category_name(self, category: ToolCategory) -> &'static str {
        match (self, category) {
            (Self::En, ToolCategory::JsonData) => "JSON & Data",
            (Self::En, ToolCategory::CryptoAuth) => "Crypto & Auth",
            (Self::En, ToolCategory::Codec) => "Encoders & Codecs",
            (Self::En, ToolCategory::NetworkWeb) => "Network & Web",
            (Self::En, ToolCategory::TextDiff) => "Text & Diff",
            (Self::En, ToolCategory::FormatDev) => "Format & Dev",
            (Self::En, ToolCategory::TimeSchedule) => "Time & Schedule",
            (Self::En, ToolCategory::TableData) => "Tables & Analysis",
            (Self::En, ToolCategory::FileDocs) => "Files & Documents",
            (Self::En, ToolCategory::ImageDesign) => "Images & Design",
            (Self::En, ToolCategory::Generator) => "Generators & Media",

            (Self::ZhCn, ToolCategory::JsonData) => "JSON 与数据",
            (Self::ZhCn, ToolCategory::CryptoAuth) => "加密与认证",
            (Self::ZhCn, ToolCategory::Codec) => "编码与解码",
            (Self::ZhCn, ToolCategory::NetworkWeb) => "网络与 Web",
            (Self::ZhCn, ToolCategory::TextDiff) => "文本与对比",
            (Self::ZhCn, ToolCategory::FormatDev) => "格式化与开发",
            (Self::ZhCn, ToolCategory::TimeSchedule) => "时间与调度",
            (Self::ZhCn, ToolCategory::TableData) => "表格与数据分析",
            (Self::ZhCn, ToolCategory::FileDocs) => "文件与文档",
            (Self::ZhCn, ToolCategory::ImageDesign) => "图片与设计",
            (Self::ZhCn, ToolCategory::Generator) => "生成与媒体",

            (Self::ZhTw, ToolCategory::JsonData) => "JSON 與資料",
            (Self::ZhTw, ToolCategory::CryptoAuth) => "加密與驗證",
            (Self::ZhTw, ToolCategory::Codec) => "編碼與解碼",
            (Self::ZhTw, ToolCategory::NetworkWeb) => "網路與 Web",
            (Self::ZhTw, ToolCategory::TextDiff) => "文字與比對",
            (Self::ZhTw, ToolCategory::FormatDev) => "格式化與開發",
            (Self::ZhTw, ToolCategory::TimeSchedule) => "時間與排程",
            (Self::ZhTw, ToolCategory::TableData) => "表格與資料分析",
            (Self::ZhTw, ToolCategory::FileDocs) => "檔案與文件",
            (Self::ZhTw, ToolCategory::ImageDesign) => "圖片與設計",
            (Self::ZhTw, ToolCategory::Generator) => "產生與媒體",

            (Self::Ja, ToolCategory::JsonData) => "JSON・データ",
            (Self::Ja, ToolCategory::CryptoAuth) => "暗号・認証",
            (Self::Ja, ToolCategory::Codec) => "エンコード・変換",
            (Self::Ja, ToolCategory::NetworkWeb) => "ネットワーク・Web",
            (Self::Ja, ToolCategory::TextDiff) => "テキスト・差分",
            (Self::Ja, ToolCategory::FormatDev) => "整形・開発",
            (Self::Ja, ToolCategory::TimeSchedule) => "日時・スケジュール",
            (Self::Ja, ToolCategory::TableData) => "表とデータ分析",
            (Self::Ja, ToolCategory::FileDocs) => "ファイルと文書",
            (Self::Ja, ToolCategory::ImageDesign) => "画像とデザイン",
            (Self::Ja, ToolCategory::Generator) => "生成・メディア",

            (Self::Ko, ToolCategory::JsonData) => "JSON 및 데이터",
            (Self::Ko, ToolCategory::CryptoAuth) => "암호화 및 인증",
            (Self::Ko, ToolCategory::Codec) => "인코딩 및 코덱",
            (Self::Ko, ToolCategory::NetworkWeb) => "네트워크 및 웹",
            (Self::Ko, ToolCategory::TextDiff) => "텍스트 및 비교",
            (Self::Ko, ToolCategory::FormatDev) => "포맷 및 개발",
            (Self::Ko, ToolCategory::TimeSchedule) => "시간 및 스케줄",
            (Self::Ko, ToolCategory::TableData) => "표 및 데이터 분석",
            (Self::Ko, ToolCategory::FileDocs) => "파일 및 문서",
            (Self::Ko, ToolCategory::ImageDesign) => "이미지 및 디자인",
            (Self::Ko, ToolCategory::Generator) => "생성 및 미디어",
        }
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
        match self {
            Self::En => format!("Favorites ({count})"),
            Self::ZhCn => format!("收藏 ({count})"),
            Self::ZhTw => format!("收藏 ({count})"),
            Self::Ja => format!("お気に入り ({count})"),
            Self::Ko => format!("즐겨찾기 ({count})"),
        }
    }

    pub fn search_tools_hint(self, count: usize) -> String {
        match self {
            Self::En => format!("Search {count} tools..."),
            Self::ZhCn => format!("搜索 {count} 个工具..."),
            Self::ZhTw => format!("搜尋 {count} 個工具..."),
            Self::Ja => format!("{count} ツールを検索..."),
            Self::Ko => format!("{count}개 도구 검색..."),
        }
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
        match self {
            Self::En => format!("patch {formatted_bytes}"),
            Self::ZhCn => format!("补丁 {formatted_bytes}"),
            Self::ZhTw => format!("補丁 {formatted_bytes}"),
            Self::Ja => format!("パッチ {formatted_bytes}"),
            Self::Ko => format!("패치 {formatted_bytes}"),
        }
    }

    pub fn no_parameters(self) -> &'static str {
        self.ui("no_parameters")
    }

    pub fn options_key_val_hint(self, keys: &str) -> String {
        match self {
            Self::En => format!("Options (key=val): {keys}"),
            Self::ZhCn => format!("参数 (key=val): {keys}"),
            Self::ZhTw => format!("參數 (key=val): {keys}"),
            Self::Ja => format!("オプション (key=val): {keys}"),
            Self::Ko => format!("옵션 (key=val): {keys}"),
        }
    }

    pub fn add_pipeline_step_a11y(self) -> &'static str {
        self.ui("add_pipeline_step_a11y")
    }

    pub fn quick_step_label(self, tool_id: &str) -> &'static str {
        match (self, tool_id) {
            (Self::ZhCn, "url-decode") => "+ URL 解码",
            (Self::ZhCn, "base64-decode") => "+ Base64 解码",
            (Self::ZhCn, "gzip-decompress") => "+ Gzip 解压",
            (Self::ZhCn, "json-format") => "+ JSON 美化",
            (Self::ZhCn, "json-query") => "+ jq 查询",
            (Self::ZhCn, "json-schema-gen") => "+ JSON→代码",
            (Self::ZhCn, "html-decode") => "+ HTML 解码",
            (Self::ZhCn, "unicode-unescape") => "+ Unicode 反转义",
            (Self::ZhCn, "line-tools") => "+ 行去重",
            (Self::ZhCn, "hash") => "+ SHA-256",
            (Self::ZhCn, "base64-encode") => "+ Base64 编码",

            (Self::ZhTw, "url-decode") => "+ URL 解碼",
            (Self::ZhTw, "base64-decode") => "+ Base64 解碼",
            (Self::ZhTw, "gzip-decompress") => "+ Gzip 解壓",
            (Self::ZhTw, "json-format") => "+ JSON 美化",
            (Self::ZhTw, "json-query") => "+ jq 查詢",
            (Self::ZhTw, "json-schema-gen") => "+ JSON→程式碼",
            (Self::ZhTw, "html-decode") => "+ HTML 解碼",
            (Self::ZhTw, "unicode-unescape") => "+ Unicode 反跳脫",
            (Self::ZhTw, "line-tools") => "+ 行去重",
            (Self::ZhTw, "hash") => "+ SHA-256",
            (Self::ZhTw, "base64-encode") => "+ Base64 編碼",

            (Self::Ja, "url-decode") => "+ URL デコード",
            (Self::Ja, "base64-decode") => "+ Base64 デコード",
            (Self::Ja, "gzip-decompress") => "+ Gzip 展開",
            (Self::Ja, "json-format") => "+ JSON 整形",
            (Self::Ja, "json-query") => "+ jq クエリ",
            (Self::Ja, "json-schema-gen") => "+ JSON→コード",
            (Self::Ja, "html-decode") => "+ HTML デコード",
            (Self::Ja, "unicode-unescape") => "+ Unicode 復元",
            (Self::Ja, "line-tools") => "+ 行重複削除",
            (Self::Ja, "hash") => "+ SHA-256",
            (Self::Ja, "base64-encode") => "+ Base64 エンコード",

            (Self::Ko, "url-decode") => "+ URL 디코드",
            (Self::Ko, "base64-decode") => "+ Base64 디코드",
            (Self::Ko, "gzip-decompress") => "+ Gzip 해제",
            (Self::Ko, "json-format") => "+ JSON 정렬",
            (Self::Ko, "json-query") => "+ jq 쿼리",
            (Self::Ko, "json-schema-gen") => "+ JSON→코드",
            (Self::Ko, "html-decode") => "+ HTML 디코드",
            (Self::Ko, "unicode-unescape") => "+ Unicode 복원",
            (Self::Ko, "line-tools") => "+ 줄 중복 제거",
            (Self::Ko, "hash") => "+ SHA-256",
            (Self::Ko, "base64-encode") => "+ Base64 인코드",

            (_, "url-decode") => "+ URL Decode",
            (_, "base64-decode") => "+ Base64 Decode",
            (_, "gzip-decompress") => "+ Gzip Decompress",
            (_, "json-format") => "+ JSON Format",
            (_, "json-query") => "+ jq Query",
            (_, "json-schema-gen") => "+ JSON→Rust/TS",
            (_, "html-decode") => "+ HTML Decode",
            (_, "unicode-unescape") => "+ Unicode Unescape",
            (_, "line-tools") => "+ Line Dedupe",
            (_, "hash") => "+ SHA-256",
            (_, "base64-encode") => "+ Base64 Encode",
            _ => "+ Step",
        }
    }

    // -------------------------------------------------------------------------
    // Tabs & Theme
    // -------------------------------------------------------------------------

    pub fn new_tab_tip(self, shortcut: &str) -> String {
        match self {
            Self::En => format!("Open new tool tab ({shortcut})"),
            Self::ZhCn => format!("新建工具标签页 ({shortcut})"),
            Self::ZhTw => format!("開啟新工具分頁 ({shortcut})"),
            Self::Ja => format!("新しいタブを開く ({shortcut})"),
            Self::Ko => format!("새 도구 탭 열기 ({shortcut})"),
        }
    }

    pub fn theme_tip(self, shortcut: &str) -> String {
        match self {
            Self::En => format!("Toggle Dark / Light theme ({shortcut})"),
            Self::ZhCn => format!("切换深色 / 浅色主题 ({shortcut})"),
            Self::ZhTw => format!("切換深色 / 淺色主題 ({shortcut})"),
            Self::Ja => format!("ダーク / ライトテーマ切替 ({shortcut})"),
            Self::Ko => format!("다크 / 라이트 테마 전환 ({shortcut})"),
        }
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
        match self {
            Self::En => {
                format!("Load local text or binary file ({shortcut}) — or drag & drop anywhere")
            }
            Self::ZhCn => format!("打开本地文本或二进制文件 ({shortcut})，或直接拖拽到窗口"),
            Self::ZhTw => format!("開啟本機文字或二進位檔案 ({shortcut})，或直接拖曳到視窗"),
            Self::Ja => {
                format!("テキスト/バイナリファイルを開く ({shortcut}) またはドラッグ＆ドロップ")
            }
            Self::Ko => format!("로컬 텍스트/바이너리 파일 열기 ({shortcut}) 또는 드래그 앤 드롭"),
        }
    }

    pub fn clear_label(self) -> &'static str {
        self.ui("clear_label")
    }

    pub fn clear_tip(self, shortcut: &str) -> String {
        match self {
            Self::En => format!("Clear input buffer ({shortcut})"),
            Self::ZhCn => format!("清空输入内容 ({shortcut})"),
            Self::ZhTw => format!("清空輸入內容 ({shortcut})"),
            Self::Ja => format!("入力バッファをクリア ({shortcut})"),
            Self::Ko => format!("입력 내용 지우기 ({shortcut})"),
        }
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
        match self {
            Self::En => format!("Move Output → Input and flip to `{inv_id}`"),
            Self::ZhCn => format!("将输出移至输入并切换到反向工具 `{inv_id}`"),
            Self::ZhTw => format!("將輸出移至輸入並切換至反向工具 `{inv_id}`"),
            Self::Ja => format!("出力を入力へ移し `{inv_id}` へ切り替え"),
            Self::Ko => format!("출력을 입력으로 옮기고 `{inv_id}`로 전환"),
        }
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
        match self {
            Self::En => format!("Export output buffer to file ({shortcut})"),
            Self::ZhCn => format!("将输出结果保存到文件 ({shortcut})"),
            Self::ZhTw => format!("將輸出結果儲存到檔案 ({shortcut})"),
            Self::Ja => format!("出力結果をファイルに保存 ({shortcut})"),
            Self::Ko => format!("출력 결과를 파일로 저장 ({shortcut})"),
        }
    }

    pub fn copy_label(self) -> &'static str {
        self.ui("copy_label")
    }

    pub fn copied_label(self) -> &'static str {
        self.ui("copied_label")
    }

    pub fn copy_tip(self, shortcut: &str) -> String {
        match self {
            Self::En => format!("Copy output buffer ({shortcut})"),
            Self::ZhCn => format!("复制输出结果 ({shortcut})"),
            Self::ZhTw => format!("複製輸出結果 ({shortcut})"),
            Self::Ja => format!("出力結果をコピー ({shortcut})"),
            Self::Ko => format!("출력 결과 복사 ({shortcut})"),
        }
    }

    pub fn run_label(self) -> &'static str {
        self.ui("run_label")
    }

    pub fn run_tip(self, shortcut: &str) -> String {
        match self {
            Self::En => format!("Execute tool immediately ({shortcut})"),
            Self::ZhCn => format!("立即执行当前工具 ({shortcut})"),
            Self::ZhTw => format!("立即執行目前工具 ({shortcut})"),
            Self::Ja => format!("ツールを今すぐ実行 ({shortcut})"),
            Self::Ko => format!("도구 즉시 실행 ({shortcut})"),
        }
    }

    pub fn running_status(self) -> &'static str {
        self.ui("running_status")
    }

    pub fn ready_status(self) -> &'static str {
        self.ui("ready_status")
    }

    pub fn completed_in(self, ms: f64) -> String {
        match self {
            Self::En => format!("Completed in {ms:.2} ms"),
            Self::ZhCn => format!("耗时 {ms:.2} ms"),
            Self::ZhTw => format!("耗時 {ms:.2} ms"),
            Self::Ja => format!("{ms:.2} ms で完了"),
            Self::Ko => format!("{ms:.2} ms 완료"),
        }
    }

    pub fn error_prefix(self, err: &str) -> String {
        match self {
            Self::En => format!("Error: {err}"),
            Self::ZhCn => format!("错误：{err}"),
            Self::ZhTw => format!("錯誤：{err}"),
            Self::Ja => format!("エラー: {err}"),
            Self::Ko => format!("오류: {err}"),
        }
    }

    pub fn no_configurable_params(self) -> &'static str {
        self.ui("no_configurable_params")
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
        match self {
            Self::En => {
                format!("Smart Detection: Clipboard looks like {tool_name} ({pct:.0}% confidence)")
            }
            Self::ZhCn => format!("智能识别：剪贴板内容匹配「{tool_name}」（置信度 {pct:.0}%）"),
            Self::ZhTw => format!("智慧識別：剪貼簿內容符合「{tool_name}」（信心度 {pct:.0}%）"),
            Self::Ja => {
                format!("スマート検出: クリップボードは「{tool_name}」と一致（信頼度 {pct:.0}%）")
            }
            Self::Ko => {
                format!("스마트 감지: 클립보드가 '{tool_name}'과(와) 일치합니다 ({pct:.0}%)")
            }
        }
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
        let left = lookup_locale_static(self, &format!("two_pane.{tool_id}.left"))
            .or_else(|| lookup_locale_static(self, "two_pane.default.left"))
            .unwrap_or(core_default.0);
        let right = lookup_locale_static(self, &format!("two_pane.{tool_id}.right"))
            .or_else(|| lookup_locale_static(self, "two_pane.default.right"))
            .unwrap_or(core_default.1);
        let output = lookup_locale_static(self, &format!("two_pane.{tool_id}.output"))
            .or_else(|| lookup_locale_static(self, "two_pane.default.output"))
            .unwrap_or(core_default.2);
        (left, right, output)
    }

    pub fn lines_and_bytes(self, lines: usize, formatted_bytes: &str) -> String {
        match self {
            Self::En => format!("{lines} lines · {formatted_bytes}"),
            Self::ZhCn => format!("{lines} 行 · {formatted_bytes}"),
            Self::ZhTw => format!("{lines} 行 · {formatted_bytes}"),
            Self::Ja => format!("{lines} 行 · {formatted_bytes}"),
            Self::Ko => format!("{lines}줄 · {formatted_bytes}"),
        }
    }

    pub fn binary_badge(self, name: &str, size: &str) -> String {
        match self {
            Self::En => format!("Binary: {name} ({size})"),
            Self::ZhCn => format!("二进制文件：{name} ({size})"),
            Self::ZhTw => format!("二進位檔案：{name} ({size})"),
            Self::Ja => format!("バイナリ: {name} ({size})"),
            Self::Ko => format!("바이너리: {name} ({size})"),
        }
    }

    pub fn detach_binary_tip(self) -> &'static str {
        self.ui("detach_binary_tip")
    }

    pub fn highlighted_matches(self, count: usize) -> String {
        match self {
            Self::En => format!("{count} highlighted matches"),
            Self::ZhCn => format!("{count} 处高亮匹配"),
            Self::ZhTw => format!("{count} 處高亮符合"),
            Self::Ja => format!("{count} 件一致"),
            Self::Ko => format!("{count}개 일치"),
        }
    }

    pub fn hunks_label(self, count: usize) -> String {
        match self {
            Self::En => format!("{count} hunks"),
            Self::ZhCn => format!("{count} 处差异块"),
            Self::ZhTw => format!("{count} 處差異塊"),
            Self::Ja => format!("{count} ハンク"),
            Self::Ko => format!("{count}개 변경 블록"),
        }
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
        match self {
            Self::En => format!("Diff error: {err}"),
            Self::ZhCn => format!("对比错误：{err}"),
            Self::ZhTw => format!("比對錯誤：{err}"),
            Self::Ja => format!("差分エラー: {err}"),
            Self::Ko => format!("비교 오류: {err}"),
        }
    }

    pub fn buffers_identical(self) -> &'static str {
        self.ui("buffers_identical")
    }

    pub fn diff_ready_hint(self) -> &'static str {
        self.ui("diff_ready_hint")
    }

    pub fn input_placeholder(self, open_hint: &str) -> String {
        match self {
            Self::En => format!("Paste, type, or press {open_hint} to open a file..."),
            Self::ZhCn => format!("粘贴、输入内容，或按 {open_hint} 打开文件（支持拖拽）..."),
            Self::ZhTw => format!("貼上、輸入內容，或按 {open_hint} 開啟檔案（支援拖曳）..."),
            Self::Ja => format!("入力・貼り付け、または {open_hint} でファイルを開く..."),
            Self::Ko => format!("붙여넣기, 입력 또는 {open_hint}로 파일 열기..."),
        }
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
        match self {
            Self::En => format!("Search {count} tools, aliases, or keywords..."),
            Self::ZhCn => format!("搜索 {count} 个工具（支持中英文名称、ID、别名）..."),
            Self::ZhTw => format!("搜尋 {count} 個工具（支援中英文名稱、ID、別名）..."),
            Self::Ja => format!("{count} ツールを検索（日本語・英語・ID・エイリアス対応）..."),
            Self::Ko => format!("{count}개 도구 검색 (한국어·영어·ID·별칭 지원)..."),
        }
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
        match self {
            Self::En => format!("{count} results"),
            Self::ZhCn => format!("{count} 个结果"),
            Self::ZhTw => format!("{count} 個結果"),
            Self::Ja => format!("{count} 件"),
            Self::Ko => format!("{count}개 결과"),
        }
    }

    // -------------------------------------------------------------------------
    // Pipeline Canvas
    // -------------------------------------------------------------------------

    pub fn recipe_steps(self, count: usize) -> String {
        match self {
            Self::En => format!("Recipe Steps ({count})"),
            Self::ZhCn => format!("流水线步骤 ({count})"),
            Self::ZhTw => format!("流水線步驟 ({count})"),
            Self::Ja => format!("ステップ ({count})"),
            Self::Ko => format!("파이프라인 단계 ({count})"),
        }
    }

    pub fn pipeline_add_placeholder(self, count: usize) -> String {
        match self {
            Self::En => format!("+ Add any of {count} tools..."),
            Self::ZhCn => format!("+ 添加任意工具（共 {count} 个）..."),
            Self::ZhTw => format!("+ 新增任意工具（共 {count} 個）..."),
            Self::Ja => format!("+ ツールを追加（全 {count} 種）..."),
            Self::Ko => format!("+ 도구 추가 (총 {count}개)..."),
        }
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
        match self {
            Self::En => format!("Step #{step_num} Intermediate Output ({tool_id})"),
            Self::ZhCn => format!("步骤 #{step_num} 中间输出 ({tool_id})"),
            Self::ZhTw => format!("步驟 #{step_num} 中間輸出 ({tool_id})"),
            Self::Ja => format!("ステップ #{step_num} 中間出力 ({tool_id})"),
            Self::Ko => format!("단계 #{step_num} 중간 출력 ({tool_id})"),
        }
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
        match self {
            Self::En => format!("{count} pinned"),
            Self::ZhCn => format!("{count} 收藏"),
            Self::ZhTw => format!("{count} 收藏"),
            Self::Ja => format!("{count} 固定"),
            Self::Ko => format!("{count} 고정"),
        }
    }

    pub fn tools_mcp_count(self, count: usize) -> String {
        match self {
            Self::En => format!("{count} tools · MCP"),
            Self::ZhCn => format!("{count} 工具 · MCP"),
            Self::ZhTw => format!("{count} 工具 · MCP"),
            Self::Ja => format!("{count} ツール · MCP"),
            Self::Ko => format!("{count} 도구 · MCP"),
        }
    }

    pub fn idle_label(self) -> &'static str {
        self.ui("idle_label")
    }

    pub fn running_short(self) -> &'static str {
        self.ui("running_short")
    }

    pub fn in_out_bytes(self, in_b: &str, out_b: &str) -> String {
        match self {
            Self::En => format!("in {in_b} · out {out_b}"),
            Self::ZhCn => format!("输入 {in_b} · 输出 {out_b}"),
            Self::ZhTw => format!("輸入 {in_b} · 輸出 {out_b}"),
            Self::Ja => format!("入力 {in_b} · 出力 {out_b}"),
            Self::Ko => format!("입력 {in_b} · 출력 {out_b}"),
        }
    }

    // -------------------------------------------------------------------------
    // Localized names & summaries for all built-in tools
    // -------------------------------------------------------------------------

    pub fn tool_name(self, tool_id: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        let key = format!("tool_name.{tool_id}");
        lookup_locale_static(self, &key).unwrap_or(fallback)
    }

    pub fn tool_summary(self, tool_id: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        let key = format!("tool_summary.{tool_id}");
        lookup_locale_static(self, &key).unwrap_or(fallback)
    }

    pub fn option_label(self, key: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        {
            let ctx_key = format!("option_label_ctx.{key}::{fallback}");
            if let Some(v) = lookup_static_exact(self.code(), &ctx_key) {
                return v;
            }
        }
        let k = format!("option_label.{key}");
        lookup_locale_static(self, &k).unwrap_or(fallback)
    }

    /// Returns a localized tooltip / placeholder description for a tool parameter option.
    pub fn option_description(self, key: &str, fallback: &'static str) -> &'static str {
        if self == Self::En {
            return fallback;
        }
        let ctx_key = format!("option_description_ctx.{key}::{fallback}");
        if let Some(v) = lookup_static_exact(self.code(), &ctx_key) {
            return v;
        }
        let k = format!("option_description.{key}");
        lookup_locale_static(self, &k).unwrap_or(fallback)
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
        let k = format!("option_choice.{choice}");
        lookup_locale_static(self, &k).unwrap_or(choice)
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
        match self {
            Self::En => format!("Toggle Soft Wrap ({key})"),
            Self::ZhCn => format!("切换自动换行 ({key})"),
            Self::ZhTw => format!("切換自動換行 ({key})"),
            Self::Ja => format!("自動折り返し切替 ({key})"),
            Self::Ko => format!("자동 줄 바꿈 전환 ({key})"),
        }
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
        match self {
            Self::En => format!("RECENT ({count})"),
            Self::ZhCn => format!("最近使用 ({count})"),
            Self::ZhTw => format!("最近使用 ({count})"),
            Self::Ja => format!("最近使用 ({count})"),
            Self::Ko => format!("최근 사용 ({count})"),
        }
    }

    pub fn saved_recipes_label(self, count: usize) -> String {
        match self {
            Self::En => format!("Saved Recipes ({count})"),
            Self::ZhCn => format!("已保存配方 ({count})"),
            Self::ZhTw => format!("已儲存配方 ({count})"),
            Self::Ja => format!("保存済みレシピ ({count})"),
            Self::Ko => format!("저장된 레시피 ({count})"),
        }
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
        match self {
            Self::En => format!(
                "[Binary file attached: {name} ({size})]\nPath: {path_display}\n\nFerKit passes raw bytes directly to the active tool (QR Decode, Image Inspect, Hash, Base64/Hex Encode, Gzip/Zstd, Hexdump).\nEdit or clear this buffer to detach and return to text input."
            ),
            Self::ZhCn => format!(
                "[已附加二进制文件：{name} ({size})]\n路径：{path_display}\n\nFerKit 会将原始字节流直接传给当前工具（二维码解析、图片检查、哈希、Base64/Hex 编码、Gzip/Zstd 压缩、Hexdump）。\n编辑或清空此区域即可解除附加并恢复文本输入。"
            ),
            Self::ZhTw => format!(
                "[已附加二進位檔案：{name} ({size})]\n路徑：{path_display}\n\nFerKit 會將原始位元組直接傳給目前工具（QR 解析、圖片檢查、雜湊、Base64/Hex 編碼、Gzip/Zstd 壓縮、Hexdump）。\n編輯或清空此區域即可解除附加並恢復文字輸入。"
            ),
            Self::Ja => format!(
                "[バイナリファイルを添付済み: {name} ({size})]\nパス: {path_display}\n\nFerKit は生バイト列をそのまま現在のツール（QR デコード、画像検査、ハッシュ、Base64/Hex、Gzip/Zstd、Hexdump）に渡します。\n編集またはクリアすると添付を解除してテキスト入力に戻ります。"
            ),
            Self::Ko => format!(
                "[바이너리 파일 첨부됨: {name} ({size})]\n경로: {path_display}\n\nFerKit이 원본 바이트를 현재 도구(QR 디코드, 이미지 검사, 해시, Base64/Hex, Gzip/Zstd, Hexdump)에 직접 전달합니다.\n이 영역을 편집하거나 지우면 첨부가 해제되고 텍스트 입력으로 돌아갑니다."
            ),
        }
    }

    pub fn font_zoom_dec_tip(self, key: &str) -> String {
        match self {
            Self::En => format!("Decrease Font Size ({key})"),
            Self::ZhCn => format!("缩小字号 ({key})"),
            Self::ZhTw => format!("縮小字級 ({key})"),
            Self::Ja => format!("文字を小さく ({key})"),
            Self::Ko => format!("글꼴 축소 ({key})"),
        }
    }

    pub fn font_zoom_reset_tip(self, key: &str) -> String {
        match self {
            Self::En => format!("Reset Font Size ({key})"),
            Self::ZhCn => format!("重置默认字号 ({key})"),
            Self::ZhTw => format!("重設預設字級 ({key})"),
            Self::Ja => format!("文字サイズをリセット ({key})"),
            Self::Ko => format!("글꼴 크기 초기화 ({key})"),
        }
    }

    pub fn font_zoom_inc_tip(self, key: &str) -> String {
        match self {
            Self::En => format!("Increase Font Size ({key})"),
            Self::ZhCn => format!("放大字号 ({key})"),
            Self::ZhTw => format!("放大字級 ({key})"),
            Self::Ja => format!("文字を大きく ({key})"),
            Self::Ko => format!("글꼴 확대 ({key})"),
        }
    }
}

/// Checks if a search query matches ANY localized name or summary of `tool_id`
/// (enables typing Chinese/Japanese/Korean keywords in `Cmd+K` regardless of active locale).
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

/// Returns all localized names and summaries for `tool_id` across non-English locales.
pub fn localized_search_texts(tool_id: &str) -> Vec<&'static str> {
    let name_key = format!("tool_name.{tool_id}");
    let summary_key = format!("tool_summary.{tool_id}");
    let mut out = Vec::with_capacity(8);
    for locale in [Locale::ZhCn, Locale::ZhTw, Locale::Ja, Locale::Ko] {
        if let Some(v) = lookup_static_exact(locale.code(), &name_key) {
            out.push(v);
        }
        if let Some(v) = lookup_static_exact(locale.code(), &summary_key) {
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
            ] {
                assert!(
                    backend.translate(code, key).is_some(),
                    "missing `{key}` in locales/{code}.yml"
                );
            }
        }
    }
}
