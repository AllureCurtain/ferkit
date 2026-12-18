//! Multi-language internationalization (`i18n`) for `ferkit-gpui`.
//!
//! Supports English (`en`), Simplified Chinese (`zh-CN`), Traditional Chinese (`zh-TW`),
//! Japanese (`ja`), and Korean (`ko`) with instant live switching and localized search across
//! all 112 built-in tools and toolbar parameters.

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

    /// Detects the host OS locale from standard environment variables (`LC_ALL`, `LC_MESSAGES`,
    /// `LANG`, `APPLELOCALE`), defaulting to `En` when unset.
    pub fn detect_system() -> Self {
        for var in [
            "FERKIT_LANG",
            "LC_ALL",
            "LC_MESSAGES",
            "LANG",
            "APPLELOCALE",
        ] {
            if let Ok(val) = std::env::var(var) {
                if let Some(locale) = Self::from_code(&val) {
                    return locale;
                }
            }
        }
        Self::En
    }

    // -------------------------------------------------------------------------
    // Window / TitleBar / General chrome
    // -------------------------------------------------------------------------

    pub const fn app_subtitle(self) -> &'static str {
        match self {
            Self::En => "Developer Toolbox",
            Self::ZhCn => "开发者百宝箱",
            Self::ZhTw => "開發者百寶箱",
            Self::Ja => "開発者ツールボックス",
            Self::Ko => "개발자 도구 모음",
        }
    }

    pub const fn language_tooltip(self) -> &'static str {
        match self {
            Self::En => "Switch interface language",
            Self::ZhCn => "切换界面语言",
            Self::ZhTw => "切換介面語言",
            Self::Ja => "表示言語を切り替え",
            Self::Ko => "인터페이스 언어 전환",
        }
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
            (Self::En, ToolCategory::Generator) => "Generators & Media",

            (Self::ZhCn, ToolCategory::JsonData) => "JSON 与数据",
            (Self::ZhCn, ToolCategory::CryptoAuth) => "加密与认证",
            (Self::ZhCn, ToolCategory::Codec) => "编码与解码",
            (Self::ZhCn, ToolCategory::NetworkWeb) => "网络与 Web",
            (Self::ZhCn, ToolCategory::TextDiff) => "文本与对比",
            (Self::ZhCn, ToolCategory::FormatDev) => "格式化与开发",
            (Self::ZhCn, ToolCategory::TimeSchedule) => "时间与调度",
            (Self::ZhCn, ToolCategory::Generator) => "生成与媒体",

            (Self::ZhTw, ToolCategory::JsonData) => "JSON 與資料",
            (Self::ZhTw, ToolCategory::CryptoAuth) => "加密與驗證",
            (Self::ZhTw, ToolCategory::Codec) => "編碼與解碼",
            (Self::ZhTw, ToolCategory::NetworkWeb) => "網路與 Web",
            (Self::ZhTw, ToolCategory::TextDiff) => "文字與比對",
            (Self::ZhTw, ToolCategory::FormatDev) => "格式化與開發",
            (Self::ZhTw, ToolCategory::TimeSchedule) => "時間與排程",
            (Self::ZhTw, ToolCategory::Generator) => "產生與媒體",

            (Self::Ja, ToolCategory::JsonData) => "JSON・データ",
            (Self::Ja, ToolCategory::CryptoAuth) => "暗号・認証",
            (Self::Ja, ToolCategory::Codec) => "エンコード・変換",
            (Self::Ja, ToolCategory::NetworkWeb) => "ネットワーク・Web",
            (Self::Ja, ToolCategory::TextDiff) => "テキスト・差分",
            (Self::Ja, ToolCategory::FormatDev) => "整形・開発",
            (Self::Ja, ToolCategory::TimeSchedule) => "日時・スケジュール",
            (Self::Ja, ToolCategory::Generator) => "生成・メディア",

            (Self::Ko, ToolCategory::JsonData) => "JSON 및 데이터",
            (Self::Ko, ToolCategory::CryptoAuth) => "암호화 및 인증",
            (Self::Ko, ToolCategory::Codec) => "인코딩 및 코덱",
            (Self::Ko, ToolCategory::NetworkWeb) => "네트워크 및 웹",
            (Self::Ko, ToolCategory::TextDiff) => "텍스트 및 비교",
            (Self::Ko, ToolCategory::FormatDev) => "포맷 및 개발",
            (Self::Ko, ToolCategory::TimeSchedule) => "시간 및 스케줄",
            (Self::Ko, ToolCategory::Generator) => "생성 및 미디어",
        }
    }

    // -------------------------------------------------------------------------
    // Sidebar
    // -------------------------------------------------------------------------

    pub const fn workflows_recipes(self) -> &'static str {
        match self {
            Self::En => "Workflows & Recipes",
            Self::ZhCn => "工作流与配方",
            Self::ZhTw => "工作流與配方",
            Self::Ja => "ワークフロー",
            Self::Ko => "워크플로우",
        }
    }

    pub const fn recipe_pipeline_composer(self) -> &'static str {
        match self {
            Self::En => "Recipe Pipeline Composer",
            Self::ZhCn => "可视化流水线编排器",
            Self::ZhTw => "視覺化流水線編排器",
            Self::Ja => "パイプライン作成",
            Self::Ko => "파이프라인 작성기",
        }
    }

    pub const fn recipe_pipeline_short(self) -> &'static str {
        match self {
            Self::En => "Recipe Pipeline",
            Self::ZhCn => "流水线编排",
            Self::ZhTw => "流水線編排",
            Self::Ja => "パイプライン",
            Self::Ko => "파이프라인",
        }
    }

    pub const fn pipeline_btn(self) -> &'static str {
        match self {
            Self::En => "Pipeline",
            Self::ZhCn => "流水线",
            Self::ZhTw => "流水線",
            Self::Ja => "パイプライン",
            Self::Ko => "파이프라인",
        }
    }

    pub const fn pipeline_tip(self) -> &'static str {
        match self {
            Self::En => "Open Visual Recipe Pipeline Composer",
            Self::ZhCn => "打开可视化多步工具流水线编排器",
            Self::ZhTw => "開啟視覺化多步工具流水線編排器",
            Self::Ja => "ビジュアルパイプライン作成を開く",
            Self::Ko => "시각적 파이프라인 작성기 열기",
        }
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

    pub const fn pin_favorite_tip(self) -> &'static str {
        match self {
            Self::En => "Pin to Favorites",
            Self::ZhCn => "置顶到收藏",
            Self::ZhTw => "釘選到收藏",
            Self::Ja => "お気に入りに固定",
            Self::Ko => "즐겨찾기에 고정",
        }
    }

    pub const fn unpin_favorite_tip(self) -> &'static str {
        match self {
            Self::En => "Unpin from Favorites",
            Self::ZhCn => "取消收藏",
            Self::ZhTw => "取消收藏",
            Self::Ja => "お気に入りから外す",
            Self::Ko => "즐겨찾기 해제",
        }
    }

    pub const fn smart_detect(self) -> &'static str {
        match self {
            Self::En => "Smart Detect",
            Self::ZhCn => "智能识别",
            Self::ZhTw => "智慧識別",
            Self::Ja => "スマート検出",
            Self::Ko => "스마트 감지",
        }
    }

    pub const fn refresh_clipboard_tip(self) -> &'static str {
        match self {
            Self::En => "Refresh clipboard detection",
            Self::ZhCn => "刷新剪贴板智能识别",
            Self::ZhTw => "重新整理剪貼簿智慧識別",
            Self::Ja => "クリップボード検出を更新",
            Self::Ko => "클립보드 감지 새로고침",
        }
    }

    pub const fn paste_and_run(self) -> &'static str {
        match self {
            Self::En => "Paste & Run",
            Self::ZhCn => "粘贴并运行",
            Self::ZhTw => "貼上並執行",
            Self::Ja => "貼り付けて実行",
            Self::Ko => "붙여넣고 실행",
        }
    }

    pub const fn apply_clipboard(self) -> &'static str {
        match self {
            Self::En => "Apply Clipboard",
            Self::ZhCn => "应用剪贴板",
            Self::ZhTw => "套用剪貼簿",
            Self::Ja => "クリップボード適用",
            Self::Ko => "클립보드 적용",
        }
    }

    pub const fn clipboard_idle(self) -> &'static str {
        match self {
            Self::En => "Clipboard idle",
            Self::ZhCn => "剪贴板待命",
            Self::ZhTw => "剪貼簿待命",
            Self::Ja => "クリップボード待機中",
            Self::Ko => "클립보드 대기 중",
        }
    }

    pub const fn show_final(self) -> &'static str {
        match self {
            Self::En => "Show Final",
            Self::ZhCn => "查看最终输出",
            Self::ZhTw => "檢視最終輸出",
            Self::Ja => "最終出力を表示",
            Self::Ko => "최종 출력 보기",
        }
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

    pub const fn no_parameters(self) -> &'static str {
        match self {
            Self::En => "No parameters",
            Self::ZhCn => "无参数",
            Self::ZhTw => "無參數",
            Self::Ja => "パラメータなし",
            Self::Ko => "매개변수 없음",
        }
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

    pub const fn add_pipeline_step_a11y(self) -> &'static str {
        match self {
            Self::En => "Add pipeline step",
            Self::ZhCn => "添加流水线步骤",
            Self::ZhTw => "新增流水線步驟",
            Self::Ja => "パイプラインステップを追加",
            Self::Ko => "파이프라인 단계 추가",
        }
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

    pub const fn dark_label(self) -> &'static str {
        match self {
            Self::En => "Dark",
            Self::ZhCn => "深色",
            Self::ZhTw => "深色",
            Self::Ja => "ダーク",
            Self::Ko => "다크",
        }
    }

    pub const fn light_label(self) -> &'static str {
        match self {
            Self::En => "Light",
            Self::ZhCn => "浅色",
            Self::ZhTw => "淺色",
            Self::Ja => "ライト",
            Self::Ko => "라이트",
        }
    }

    // -------------------------------------------------------------------------
    // Toolbar
    // -------------------------------------------------------------------------

    pub const fn auto_label(self) -> &'static str {
        match self {
            Self::En => "Auto",
            Self::ZhCn => "自动",
            Self::ZhTw => "自動",
            Self::Ja => "自動",
            Self::Ko => "자동",
        }
    }

    pub const fn open_label(self) -> &'static str {
        match self {
            Self::En => "Open",
            Self::ZhCn => "打开",
            Self::ZhTw => "開啟",
            Self::Ja => "開く",
            Self::Ko => "열기",
        }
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

    pub const fn clear_label(self) -> &'static str {
        match self {
            Self::En => "Clear",
            Self::ZhCn => "清空",
            Self::ZhTw => "清空",
            Self::Ja => "クリア",
            Self::Ko => "지우기",
        }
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

    pub const fn swap_label(self) -> &'static str {
        match self {
            Self::En => "Swap",
            Self::ZhCn => "互换",
            Self::ZhTw => "互換",
            Self::Ja => "入替",
            Self::Ko => "교환",
        }
    }

    pub const fn swap_tip(self) -> &'static str {
        match self {
            Self::En => "Move Output → Input",
            Self::ZhCn => "将输出移至输入",
            Self::ZhTw => "將輸出移至輸入",
            Self::Ja => "出力を入力へ移動",
            Self::Ko => "출력을 입력으로 이동",
        }
    }

    pub const fn swap_flip_label(self) -> &'static str {
        match self {
            Self::En => "Swap & Flip",
            Self::ZhCn => "互换反转",
            Self::ZhTw => "互換反轉",
            Self::Ja => "入替・反転",
            Self::Ko => "교환 및 반전",
        }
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

    pub const fn swap_flip_dir_tip(self) -> &'static str {
        match self {
            Self::En => "Move Output → Input and invert encode/decode direction",
            Self::ZhCn => "将输出移至输入并自动反转编解码/转换方向",
            Self::ZhTw => "將輸出移至輸入並自動反轉編解碼/轉換方向",
            Self::Ja => "出力を入力へ移し変換方向を反転",
            Self::Ko => "출력을 입력으로 옮기고 변환 방향 반전",
        }
    }

    pub const fn swap_lr_label(self) -> &'static str {
        match self {
            Self::En => "Swap L⇄R",
            Self::ZhCn => "左右互换",
            Self::ZhTw => "左右互換",
            Self::Ja => "左右入替",
            Self::Ko => "좌우 교환",
        }
    }

    pub const fn swap_lr_tip(self) -> &'static str {
        match self {
            Self::En => "Swap Left and Right input panes",
            Self::ZhCn => "交换左右两个输入窗格内容",
            Self::ZhTw => "交換左右兩個輸入窗格內容",
            Self::Ja => "左右の入力ペインを入れ替え",
            Self::Ko => "좌우 입력 창 내용 교환",
        }
    }

    pub const fn save_label(self) -> &'static str {
        match self {
            Self::En => "Save",
            Self::ZhCn => "保存",
            Self::ZhTw => "儲存",
            Self::Ja => "保存",
            Self::Ko => "저장",
        }
    }

    pub const fn saved_label(self) -> &'static str {
        match self {
            Self::En => "Saved",
            Self::ZhCn => "已保存",
            Self::ZhTw => "已儲存",
            Self::Ja => "保存済",
            Self::Ko => "저장됨",
        }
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

    pub const fn copy_label(self) -> &'static str {
        match self {
            Self::En => "Copy",
            Self::ZhCn => "复制",
            Self::ZhTw => "複製",
            Self::Ja => "コピー",
            Self::Ko => "복사",
        }
    }

    pub const fn copied_label(self) -> &'static str {
        match self {
            Self::En => "Copied",
            Self::ZhCn => "已复制",
            Self::ZhTw => "已複製",
            Self::Ja => "コピー済",
            Self::Ko => "복사됨",
        }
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

    pub const fn run_label(self) -> &'static str {
        match self {
            Self::En => "Run",
            Self::ZhCn => "运行",
            Self::ZhTw => "執行",
            Self::Ja => "実行",
            Self::Ko => "실행",
        }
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

    pub const fn running_status(self) -> &'static str {
        match self {
            Self::En => "Running...",
            Self::ZhCn => "执行中...",
            Self::ZhTw => "執行中...",
            Self::Ja => "実行中...",
            Self::Ko => "실행 중...",
        }
    }

    pub const fn ready_status(self) -> &'static str {
        match self {
            Self::En => "Ready",
            Self::ZhCn => "就绪",
            Self::ZhTw => "就緒",
            Self::Ja => "準備完了",
            Self::Ko => "준비됨",
        }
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

    pub const fn no_configurable_params(self) -> &'static str {
        match self {
            Self::En => "No configurable parameters",
            Self::ZhCn => "无需额外配置参数",
            Self::ZhTw => "無需額外設定參數",
            Self::Ja => "設定パラメータなし",
            Self::Ko => "설정할 매개변수 없음",
        }
    }

    pub const fn pipeline_toolbar_hint(self) -> &'static str {
        match self {
            Self::En => {
                "Compose pipeline steps in the left column — Auto-run updates every step trace live"
            }
            Self::ZhCn => "在左侧编排多个工具步骤 — 开启自动运行后每步结果实时追踪",
            Self::ZhTw => "在左側編排多個工具步驟 — 開啟自動執行後每步結果即時追蹤",
            Self::Ja => "左列でステップを組み立て — 自動実行で各ステップをリアルタイム更新",
            Self::Ko => "왼쪽에서 단계를 구성하세요 — 자동 실행으로 각 단계가 실시간 갱신됩니다",
        }
    }

    pub const fn pipeline_summary(self) -> &'static str {
        match self {
            Self::En => {
                "Chain multiple deterministic tools sequentially and export equivalent CLI commands"
            }
            Self::ZhCn => "串联多个离线工具形成处理流水线，并一键导出等价 CLI 命令",
            Self::ZhTw => "串聯多個離線工具形成處理流水線，並一鍵匯出等價 CLI 指令",
            Self::Ja => "複数のツールを直列に連結し、同等の CLI コマンドを出力",
            Self::Ko => "여러 오프라인 도구를 순차 연결하고 동일한 CLI 명령을 내보냅니다",
        }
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

    pub const fn input_label(self) -> &'static str {
        match self {
            Self::En => "Input",
            Self::ZhCn => "输入",
            Self::ZhTw => "輸入",
            Self::Ja => "入力",
            Self::Ko => "입력",
        }
    }

    pub const fn output_label(self) -> &'static str {
        match self {
            Self::En => "Output",
            Self::ZhCn => "输出",
            Self::ZhTw => "輸出",
            Self::Ja => "出力",
            Self::Ko => "출력",
        }
    }

    pub const fn original_left(self) -> &'static str {
        match self {
            Self::En => "Original (Left)",
            Self::ZhCn => "原始文本（左）",
            Self::ZhTw => "原始文字（左）",
            Self::Ja => "元のテキスト（左）",
            Self::Ko => "원본 (왼쪽)",
        }
    }

    pub const fn modified_right(self) -> &'static str {
        match self {
            Self::En => "Modified (Right)",
            Self::ZhCn => "修改文本（右）",
            Self::ZhTw => "修改文字（右）",
            Self::Ja => "変更後（右）",
            Self::Ko => "수정본 (오른쪽)",
        }
    }

    pub fn two_pane_titles(self, tool_id: &str) -> (&'static str, &'static str, &'static str) {
        match (self, tool_id) {
            (Self::En, "json-diff") => {
                ("Left JSON", "Right JSON", "Semantic Diff / RFC 6902 Patch")
            }
            (Self::En, "json-schema-validate") => {
                ("JSON Document", "JSON Schema", "Validation Report")
            }
            (Self::En, "list-compare") => {
                ("List A (Left)", "List B (Right)", "Set Comparison Result")
            }
            (Self::En, "json-patch-apply") => (
                "Target JSON Document",
                "RFC 6902 / Merge Patch",
                "Patched JSON Result",
            ),
            (Self::En, "text-similarity") => {
                ("Text A (Left)", "Text B (Right)", "Similarity Metrics")
            }
            (Self::En, "sql-bind") => (
                "Parameterized SQL",
                "Parameters (MyBatis / JSON)",
                "Bound Executable SQL",
            ),
            (Self::En, "env-diff") => (
                "Base .env (Left)",
                "Target .env (Right)",
                ".env Diff Report",
            ),
            (Self::En, _) => ("Left Input", "Right Input", "Output"),

            (Self::ZhCn, "json-diff") => ("左侧 JSON", "右侧 JSON", "语义对比 / RFC 6902 补丁"),
            (Self::ZhCn, "json-schema-validate") => ("JSON 文档", "JSON Schema", "校验报告"),
            (Self::ZhCn, "list-compare") => ("列表 A（左）", "列表 B（右）", "集合对比结果"),
            (Self::ZhCn, "json-patch-apply") => (
                "目标 JSON 文档",
                "RFC 6902 / Merge 补丁",
                "应用补丁后的 JSON",
            ),
            (Self::ZhCn, "text-similarity") => ("文本 A（左）", "文本 B（右）", "文本相似度指标"),
            (Self::ZhCn, "sql-bind") => (
                "带占位符 SQL",
                "参数（MyBatis / JSON）",
                "绑定后的可执行 SQL",
            ),
            (Self::ZhCn, "env-diff") => ("基准 .env（左）", "目标 .env（右）", ".env 差异对比报告"),
            (Self::ZhCn, _) => ("左侧输入", "右侧输入", "输出"),

            (Self::ZhTw, "json-diff") => ("左側 JSON", "右側 JSON", "語意比對 / RFC 6902 補丁"),
            (Self::ZhTw, "json-schema-validate") => ("JSON 文件", "JSON Schema", "驗證報告"),
            (Self::ZhTw, "list-compare") => ("清單 A（左）", "清單 B（右）", "集合比對結果"),
            (Self::ZhTw, "json-patch-apply") => (
                "目標 JSON 文件",
                "RFC 6902 / Merge 補丁",
                "套用補丁後的 JSON",
            ),
            (Self::ZhTw, "text-similarity") => ("文字 A（左）", "文字 B（右）", "文字相似度指標"),
            (Self::ZhTw, "sql-bind") => (
                "含佔位符 SQL",
                "參數（MyBatis / JSON）",
                "綁定後的可執行 SQL",
            ),
            (Self::ZhTw, "env-diff") => ("基準 .env（左）", "目標 .env（右）", ".env 差異比對報告"),
            (Self::ZhTw, _) => ("左側輸入", "右側輸入", "輸出"),

            (Self::Ja, "json-diff") => ("左 JSON", "右 JSON", "構造差分 / RFC 6902 パッチ"),
            (Self::Ja, "json-schema-validate") => {
                ("JSON ドキュメント", "JSON Schema", "検証レポート")
            }
            (Self::Ja, "list-compare") => ("リスト A（左）", "リスト B（右）", "集合比較結果"),
            (Self::Ja, "json-patch-apply") => {
                ("対象 JSON", "RFC 6902 / Merge パッチ", "パッチ適用後 JSON")
            }
            (Self::Ja, "text-similarity") => {
                ("テキスト A（左）", "テキスト B（右）", "類似度メトリクス")
            }
            (Self::Ja, "sql-bind") => (
                "プレースホルダ SQL",
                "パラメータ (MyBatis / JSON)",
                "バインド済み SQL",
            ),
            (Self::Ja, "env-diff") => ("基準 .env（左）", "比較先 .env（右）", ".env 差分レポート"),
            (Self::Ja, _) => ("左入力", "右入力", "出力"),

            (Self::Ko, "json-diff") => ("왼쪽 JSON", "오른쪽 JSON", "구조 비교 / RFC 6902 패치"),
            (Self::Ko, "json-schema-validate") => ("JSON 문서", "JSON 스키마", "검증 리포트"),
            (Self::Ko, "list-compare") => ("목록 A (왼쪽)", "목록 B (오른쪽)", "집합 비교 결과"),
            (Self::Ko, "json-patch-apply") => {
                ("대상 JSON 문서", "RFC 6902 / Merge 패치", "패치 적용 JSON")
            }
            (Self::Ko, "text-similarity") => {
                ("텍스트 A (왼쪽)", "텍스트 B (오른쪽)", "유사도 지표")
            }
            (Self::Ko, "sql-bind") => (
                "파라미터 SQL",
                "매개변수 (MyBatis / JSON)",
                "바인딩된 실행 SQL",
            ),
            (Self::Ko, "env-diff") => {
                ("기준 .env (왼쪽)", "대상 .env (오른쪽)", ".env 비교 리포트")
            }
            (Self::Ko, _) => ("왼쪽 입력", "오른쪽 입력", "출력"),
        }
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

    pub const fn detach_binary_tip(self) -> &'static str {
        match self {
            Self::En => "Detach binary file and return to text input",
            Self::ZhCn => "移除二进制文件并返回文本输入",
            Self::ZhTw => "移除二進位檔案並返回文字輸入",
            Self::Ja => "バイナリファイルを解除してテキスト入力に戻る",
            Self::Ko => "바이너리 파일 연결 해제 후 텍스트 입력으로 복귀",
        }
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

    pub const fn virtualized_diff_view(self) -> &'static str {
        match self {
            Self::En => "Virtualized Diff View",
            Self::ZhCn => "高性能对比视图",
            Self::ZhTw => "高效能比對檢視",
            Self::Ja => "仮想化差分ビュー",
            Self::Ko => "가상화 Diff 뷰",
        }
    }

    pub const fn split_mode(self) -> &'static str {
        match self {
            Self::En => "Split",
            Self::ZhCn => "分栏",
            Self::ZhTw => "分割",
            Self::Ja => "分割",
            Self::Ko => "분할",
        }
    }

    pub const fn unified_mode(self) -> &'static str {
        match self {
            Self::En => "Unified",
            Self::ZhCn => "合并",
            Self::ZhTw => "合併",
            Self::Ja => "統合",
            Self::Ko => "통합",
        }
    }

    pub const fn computing_diff(self) -> &'static str {
        match self {
            Self::En => "Computing diff...",
            Self::ZhCn => "正在计算差异...",
            Self::ZhTw => "正在計算差異...",
            Self::Ja => "差分を計算中...",
            Self::Ko => "차이점 계산 중...",
        }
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

    pub const fn buffers_identical(self) -> &'static str {
        match self {
            Self::En => "Buffers are identical (0 additions, 0 removals)",
            Self::ZhCn => "两侧内容完全一致（0 新增，0 删除）",
            Self::ZhTw => "兩側內容完全一致（0 新增，0 刪除）",
            Self::Ja => "両側の内容は一致しています（追加 0、削除 0）",
            Self::Ko => "양쪽 내용이 완전히 동일합니다 (추가 0, 삭제 0)",
        }
    }

    pub const fn diff_ready_hint(self) -> &'static str {
        match self {
            Self::En => "Click Run or enable Auto-run to compare Left & Right buffers",
            Self::ZhCn => "点击“运行”或开启“自动”以对比左右两侧内容",
            Self::ZhTw => "點擊「執行」或開啟「自動」以比對左右兩側內容",
            Self::Ja => "「実行」または「自動」で左右を比較します",
            Self::Ko => "'실행'을 클릭하거나 '자동'을 켜서 좌우를 비교하세요",
        }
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

    pub const fn right_placeholder(self) -> &'static str {
        match self {
            Self::En => "Paste or type modified (right) text to compare...",
            Self::ZhCn => "粘贴或输入右侧对比内容...",
            Self::ZhTw => "貼上或輸入右側比對內容...",
            Self::Ja => "比較する右側テキストを入力・貼り付け...",
            Self::Ko => "비교할 오른쪽 텍스트를 입력하거나 붙여넣으세요...",
        }
    }

    pub const fn output_placeholder(self) -> &'static str {
        match self {
            Self::En => "Tool output will appear here...",
            Self::ZhCn => "工具输出结果将显示在这里...",
            Self::ZhTw => "工具輸出結果將顯示在這裡...",
            Self::Ja => "実行結果がここに表示されます...",
            Self::Ko => "도구 출력 결과가 여기에 표시됩니다...",
        }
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

    pub const fn no_matching_tools(self) -> &'static str {
        match self {
            Self::En => "No matching tools found.",
            Self::ZhCn => "未找到匹配的工具。",
            Self::ZhTw => "找不到符合的工具。",
            Self::Ja => "一致するツールが見つかりません。",
            Self::Ko => "일치하는 도구가 없습니다.",
        }
    }

    pub const fn palette_navigate(self) -> &'static str {
        match self {
            Self::En => "Navigate",
            Self::ZhCn => "选择",
            Self::ZhTw => "選擇",
            Self::Ja => "移動",
            Self::Ko => "이동",
        }
    }

    pub const fn palette_open(self) -> &'static str {
        match self {
            Self::En => "Open",
            Self::ZhCn => "打开",
            Self::ZhTw => "開啟",
            Self::Ja => "開く",
            Self::Ko => "열기",
        }
    }

    pub const fn palette_close(self) -> &'static str {
        match self {
            Self::En => "Close",
            Self::ZhCn => "关闭",
            Self::ZhTw => "關閉",
            Self::Ja => "閉じる",
            Self::Ko => "닫기",
        }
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

    pub const fn pipeline_search_placeholder(self) -> &'static str {
        match self {
            Self::En => "Search all tools by name or id...",
            Self::ZhCn => "按名称或 ID 搜索工具...",
            Self::ZhTw => "依名稱或 ID 搜尋工具...",
            Self::Ja => "ツール名または ID で検索...",
            Self::Ko => "도구 이름 또는 ID로 검색...",
        }
    }

    pub const fn pipeline_empty(self) -> &'static str {
        match self {
            Self::En => "Recipe is empty — pick any tool above or click a quick step pill.",
            Self::ZhCn => "流水线为空 — 请在上方选择工具或点击快捷步骤按钮添加。",
            Self::ZhTw => "流水線為空 — 請在上方選擇工具或點擊快捷步驟按鈕新增。",
            Self::Ja => "ステップが空です — 上のメニューまたはクイックボタンから追加してください。",
            Self::Ko => "단계가 비어 있습니다 — 위에서 도구를 선택하거나 빠른 버튼을 클릭하세요.",
        }
    }

    pub const fn viewing_label(self) -> &'static str {
        match self {
            Self::En => "Viewing",
            Self::ZhCn => "查看中",
            Self::ZhTw => "檢視中",
            Self::Ja => "表示中",
            Self::Ko => "보기 중",
        }
    }

    pub const fn inspect_label(self) -> &'static str {
        match self {
            Self::En => "Inspect",
            Self::ZhCn => "查看",
            Self::ZhTw => "檢視",
            Self::Ja => "確認",
            Self::Ko => "검사",
        }
    }

    pub const fn equivalent_cli(self) -> &'static str {
        match self {
            Self::En => "Equivalent CLI Command",
            Self::ZhCn => "等价 CLI 命令",
            Self::ZhTw => "等價 CLI 指令",
            Self::Ja => "同等の CLI コマンド",
            Self::Ko => "동일한 CLI 명령",
        }
    }

    pub const fn copy_cli(self) -> &'static str {
        match self {
            Self::En => "Copy CLI",
            Self::ZhCn => "复制命令",
            Self::ZhTw => "複製指令",
            Self::Ja => "CLI コピー",
            Self::Ko => "CLI 복사",
        }
    }

    pub const fn pipeline_input_title(self) -> &'static str {
        match self {
            Self::En => "Pipeline Input (Step #1)",
            Self::ZhCn => "流水线输入（步骤 #1）",
            Self::ZhTw => "流水線輸入（步驟 #1）",
            Self::Ja => "パイプライン入力（ステップ #1）",
            Self::Ko => "파이프라인 입력 (단계 #1)",
        }
    }

    pub const fn pipeline_final_output(self) -> &'static str {
        match self {
            Self::En => "Final Pipeline Output",
            Self::ZhCn => "流水线最终输出",
            Self::ZhTw => "流水線最終輸出",
            Self::Ja => "最終パイプライン出力",
            Self::Ko => "최종 파이프라인 출력",
        }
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

    pub const fn idle_label(self) -> &'static str {
        match self {
            Self::En => "idle",
            Self::ZhCn => "空闲",
            Self::ZhTw => "閒置",
            Self::Ja => "待機",
            Self::Ko => "대기",
        }
    }

    pub const fn running_short(self) -> &'static str {
        match self {
            Self::En => "running...",
            Self::ZhCn => "运行中...",
            Self::ZhTw => "執行中...",
            Self::Ja => "実行中...",
            Self::Ko => "실행 중...",
        }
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
    // Localized names & summaries for all 112 built-in tools
    // -------------------------------------------------------------------------

    pub fn tool_name(self, tool_id: &str, fallback: &'static str) -> &'static str {
        match self {
            Self::En => fallback,
            Self::ZhCn => tool_name_zh_cn(tool_id).unwrap_or(fallback),
            Self::ZhTw => tool_name_zh_tw(tool_id)
                .or_else(|| tool_name_zh_cn(tool_id))
                .unwrap_or(fallback),
            Self::Ja => tool_name_ja(tool_id).unwrap_or(fallback),
            Self::Ko => tool_name_ko(tool_id).unwrap_or(fallback),
        }
    }

    pub fn tool_summary(self, tool_id: &str, fallback: &'static str) -> &'static str {
        match self {
            Self::En => fallback,
            Self::ZhCn => tool_summary_zh_cn(tool_id).unwrap_or(fallback),
            Self::ZhTw => tool_summary_zh_tw(tool_id)
                .or_else(|| tool_summary_zh_cn(tool_id))
                .unwrap_or(fallback),
            Self::Ja => tool_summary_ja(tool_id).unwrap_or(fallback),
            Self::Ko => tool_summary_ko(tool_id).unwrap_or(fallback),
        }
    }

    pub fn option_label(self, key: &str, fallback: &'static str) -> &'static str {
        match self {
            Self::En => fallback,
            Self::ZhCn => option_label_zh_cn(key, fallback).unwrap_or(fallback),
            Self::ZhTw => option_label_zh_tw(key, fallback)
                .or_else(|| option_label_zh_cn(key, fallback))
                .unwrap_or(fallback),
            Self::Ja => option_label_ja(key, fallback).unwrap_or(fallback),
            Self::Ko => option_label_ko(key, fallback).unwrap_or(fallback),
        }
    }

    /// Returns a localized tooltip / placeholder description for a tool parameter option.
    pub fn option_description(self, key: &str, fallback: &'static str) -> &'static str {
        match self {
            Self::En => fallback,
            Self::ZhCn => option_description_zh_cn(key).unwrap_or(fallback),
            Self::ZhTw => option_description_zh_tw(key)
                .or_else(|| option_description_zh_cn(key))
                .unwrap_or(fallback),
            Self::Ja => option_description_ja(key).unwrap_or(fallback),
            Self::Ko => option_description_ko(key).unwrap_or(fallback),
        }
    }

    pub const fn option_search_placeholder(self) -> &'static str {
        match self {
            Self::En => "Filter options...",
            Self::ZhCn => "筛选选项...",
            Self::ZhTw => "篩選選項...",
            Self::Ja => "項目を絞り込み...",
            Self::Ko => "옵션 필터링...",
        }
    }

    /// Returns a human-friendly localized display label for an option's enum choice value
    /// while preserving technical identifiers (e.g. `HS256`, `SHA256`, `JSON`) unchanged.
    pub fn option_choice_label(self, choice: &'static str) -> &'static str {
        match self {
            Self::En => choice,
            Self::ZhCn => option_choice_zh_cn(choice).unwrap_or(choice),
            Self::ZhTw => option_choice_zh_tw(choice)
                .or_else(|| option_choice_zh_cn(choice))
                .unwrap_or(choice),
            Self::Ja => option_choice_ja(choice).unwrap_or(choice),
            Self::Ko => option_choice_ko(choice).unwrap_or(choice),
        }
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

    pub const fn menu_file(self) -> &'static str {
        match self {
            Self::En => "File",
            Self::ZhCn => "文件",
            Self::ZhTw => "檔案",
            Self::Ja => "ファイル",
            Self::Ko => "파일",
        }
    }

    pub const fn menu_edit(self) -> &'static str {
        match self {
            Self::En => "Edit",
            Self::ZhCn => "编辑",
            Self::ZhTw => "編輯",
            Self::Ja => "編集",
            Self::Ko => "편집",
        }
    }

    pub const fn menu_view(self) -> &'static str {
        match self {
            Self::En => "View",
            Self::ZhCn => "视图",
            Self::ZhTw => "檢視",
            Self::Ja => "表示",
            Self::Ko => "보기",
        }
    }

    pub const fn menu_window(self) -> &'static str {
        match self {
            Self::En => "Window",
            Self::ZhCn => "窗口",
            Self::ZhTw => "視窗",
            Self::Ja => "ウィンドウ",
            Self::Ko => "윈도우",
        }
    }

    pub const fn menu_hide(self) -> &'static str {
        match self {
            Self::En => "Hide FerKit",
            Self::ZhCn => "隐藏 FerKit",
            Self::ZhTw => "隱藏 FerKit",
            Self::Ja => "FerKit を隠す",
            Self::Ko => "FerKit 가리기",
        }
    }

    pub const fn menu_hide_others(self) -> &'static str {
        match self {
            Self::En => "Hide Others",
            Self::ZhCn => "隐藏其他",
            Self::ZhTw => "隱藏其他",
            Self::Ja => "ほかを隠す",
            Self::Ko => "기타 가리기",
        }
    }

    pub const fn menu_quit(self) -> &'static str {
        match self {
            Self::En => "Quit FerKit",
            Self::ZhCn => "退出 FerKit",
            Self::ZhTw => "結束 FerKit",
            Self::Ja => "FerKit を終了",
            Self::Ko => "FerKit 종료",
        }
    }

    pub const fn menu_new_tab(self) -> &'static str {
        match self {
            Self::En => "New Tab",
            Self::ZhCn => "新建标签页",
            Self::ZhTw => "新增分頁",
            Self::Ja => "新規タブ",
            Self::Ko => "새 탭",
        }
    }

    pub const fn menu_close_tab(self) -> &'static str {
        match self {
            Self::En => "Close Tab",
            Self::ZhCn => "关闭标签页",
            Self::ZhTw => "關閉分頁",
            Self::Ja => "タブを閉じる",
            Self::Ko => "탭 닫기",
        }
    }

    pub const fn menu_open_file(self) -> &'static str {
        match self {
            Self::En => "Open Input File…",
            Self::ZhCn => "打开输入文件…",
            Self::ZhTw => "開啟輸入檔案…",
            Self::Ja => "入力ファイルを開く…",
            Self::Ko => "입력 파일 열기…",
        }
    }

    pub const fn menu_save_output(self) -> &'static str {
        match self {
            Self::En => "Save Output…",
            Self::ZhCn => "保存输出…",
            Self::ZhTw => "儲存輸出…",
            Self::Ja => "出力を保存…",
            Self::Ko => "출력 저장…",
        }
    }

    pub const fn menu_undo(self) -> &'static str {
        match self {
            Self::En => "Undo",
            Self::ZhCn => "撤销",
            Self::ZhTw => "復原",
            Self::Ja => "取り消す",
            Self::Ko => "실행 취소",
        }
    }

    pub const fn menu_redo(self) -> &'static str {
        match self {
            Self::En => "Redo",
            Self::ZhCn => "重做",
            Self::ZhTw => "重做",
            Self::Ja => "やり直す",
            Self::Ko => "다시 실행",
        }
    }

    pub const fn menu_cut(self) -> &'static str {
        match self {
            Self::En => "Cut",
            Self::ZhCn => "剪切",
            Self::ZhTw => "剪下",
            Self::Ja => "カット",
            Self::Ko => "오려두기",
        }
    }

    pub const fn menu_copy(self) -> &'static str {
        match self {
            Self::En => "Copy",
            Self::ZhCn => "拷贝",
            Self::ZhTw => "拷貝",
            Self::Ja => "コピー",
            Self::Ko => "복사",
        }
    }

    pub const fn menu_paste(self) -> &'static str {
        match self {
            Self::En => "Paste",
            Self::ZhCn => "粘贴",
            Self::ZhTw => "貼上",
            Self::Ja => "ペースト",
            Self::Ko => "붙여넣기",
        }
    }

    pub const fn menu_select_all(self) -> &'static str {
        match self {
            Self::En => "Select All",
            Self::ZhCn => "全选",
            Self::ZhTw => "全選",
            Self::Ja => "すべてを選択",
            Self::Ko => "전체 선택",
        }
    }

    pub const fn menu_command_palette(self) -> &'static str {
        match self {
            Self::En => "Command Palette…",
            Self::ZhCn => "命令面板…",
            Self::ZhTw => "命令面板…",
            Self::Ja => "コマンドパレット…",
            Self::Ko => "명령 팔레트…",
        }
    }

    pub const fn menu_run_now(self) -> &'static str {
        match self {
            Self::En => "Run Tool",
            Self::ZhCn => "立即运行",
            Self::ZhTw => "立即執行",
            Self::Ja => "今すぐ実行",
            Self::Ko => "지금 실행",
        }
    }

    pub const fn menu_toggle_wrap(self) -> &'static str {
        match self {
            Self::En => "Toggle Soft Wrap",
            Self::ZhCn => "切换自动换行",
            Self::ZhTw => "切換自動換行",
            Self::Ja => "折り返しを切り替え",
            Self::Ko => "자동 줄 바꿈 전환",
        }
    }

    pub const fn menu_zoom_in(self) -> &'static str {
        match self {
            Self::En => "Zoom In Editor",
            Self::ZhCn => "放大编辑器字号",
            Self::ZhTw => "放大編輯器字體",
            Self::Ja => "文字サイズ拡大",
            Self::Ko => "편집기 글꼴 확대",
        }
    }

    pub const fn menu_zoom_out(self) -> &'static str {
        match self {
            Self::En => "Zoom Out Editor",
            Self::ZhCn => "缩小编辑器字号",
            Self::ZhTw => "縮小編輯器字體",
            Self::Ja => "文字サイズ縮小",
            Self::Ko => "편집기 글꼴 축소",
        }
    }

    pub const fn menu_zoom_reset(self) -> &'static str {
        match self {
            Self::En => "Reset Font Size",
            Self::ZhCn => "重置字号",
            Self::ZhTw => "重設字體大小",
            Self::Ja => "文字サイズをリセット",
            Self::Ko => "글꼴 크기 초기화",
        }
    }

    pub const fn menu_toggle_theme(self) -> &'static str {
        match self {
            Self::En => "Toggle Light / Dark Theme",
            Self::ZhCn => "切换深色 / 浅色主题",
            Self::ZhTw => "切換深色 / 淺色主題",
            Self::Ja => "ライト / ダーク切替",
            Self::Ko => "라이트 / 다크 테마 전환",
        }
    }

    pub const fn menu_minimize(self) -> &'static str {
        match self {
            Self::En => "Minimize",
            Self::ZhCn => "最小化",
            Self::ZhTw => "最小化",
            Self::Ja => "しまう",
            Self::Ko => "최소화",
        }
    }

    pub const fn menu_next_tab(self) -> &'static str {
        match self {
            Self::En => "Show Next Tab",
            Self::ZhCn => "切换到下一个标签页",
            Self::ZhTw => "切換到下一個分頁",
            Self::Ja => "次のタブを表示",
            Self::Ko => "다음 탭 보기",
        }
    }

    pub const fn menu_prev_tab(self) -> &'static str {
        match self {
            Self::En => "Show Previous Tab",
            Self::ZhCn => "切换到上一个标签页",
            Self::ZhTw => "切換到上一個分頁",
            Self::Ja => "前のタブを表示",
            Self::Ko => "이전 탭 보기",
        }
    }

    pub const fn menu_zoom_window(self) -> &'static str {
        match self {
            Self::En => "Zoom",
            Self::ZhCn => "缩放",
            Self::ZhTw => "縮放",
            Self::Ja => "拡大/縮小",
            Self::Ko => "확대/축소",
        }
    }

    pub const fn wrap_label(self) -> &'static str {
        match self {
            Self::En => "Wrap",
            Self::ZhCn => "换行",
            Self::ZhTw => "換行",
            Self::Ja => "折返し",
            Self::Ko => "줄바꿈",
        }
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

    pub const fn preview_label(self) -> &'static str {
        match self {
            Self::En => "Preview",
            Self::ZhCn => "预览",
            Self::ZhTw => "預覽",
            Self::Ja => "プレビュー",
            Self::Ko => "미리보기",
        }
    }

    pub const fn code_label(self) -> &'static str {
        match self {
            Self::En => "Source",
            Self::ZhCn => "源码",
            Self::ZhTw => "原始碼",
            Self::Ja => "ソース",
            Self::Ko => "소스",
        }
    }

    pub const fn visual_preview_title(self) -> &'static str {
        match self {
            Self::En => "Live Visual Preview",
            Self::ZhCn => "实时可视化预览",
            Self::ZhTw => "即時視覺化預覽",
            Self::Ja => "ライブビジュアルプレビュー",
            Self::Ko => "실시간 시각 미리보기",
        }
    }

    pub const fn color_contrast_white(self) -> &'static str {
        match self {
            Self::En => "vs White",
            Self::ZhCn => "白底对比度",
            Self::ZhTw => "白底對比度",
            Self::Ja => "白背景比",
            Self::Ko => "흰색 대비",
        }
    }

    pub const fn color_contrast_black(self) -> &'static str {
        match self {
            Self::En => "vs Black",
            Self::ZhCn => "黑底对比度",
            Self::ZhTw => "黑底對比度",
            Self::Ja => "黒背景比",
            Self::Ko => "검정 대비",
        }
    }

    pub const fn save_binary_hint(self) -> &'static str {
        match self {
            Self::En => "Export saves decoded binary image file directly",
            Self::ZhCn => "点击保存将直接解码导出为原生图片文件",
            Self::ZhTw => "點擊儲存將直接解碼匯出為原生圖片檔案",
            Self::Ja => "保存時にバイナリ画像ファイルへ直接書き出します",
            Self::Ko => "저장 시 디코딩된 바이너리 이미지 파일로 직접 내보냅니다",
        }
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

    pub const fn recipe_name_placeholder(self) -> &'static str {
        match self {
            Self::En => "Recipe name (e.g. JWT Decode)…",
            Self::ZhCn => "配方名称（如：JWT 解码）…",
            Self::ZhTw => "配方名稱（如：JWT 解碼）…",
            Self::Ja => "レシピ名（例: JWT デコード）…",
            Self::Ko => "레시피 이름 (예: JWT 디코드)…",
        }
    }

    pub const fn save_recipe_btn(self) -> &'static str {
        match self {
            Self::En => "Save Recipe",
            Self::ZhCn => "存为配方",
            Self::ZhTw => "存為配方",
            Self::Ja => "保存",
            Self::Ko => "레시피 저장",
        }
    }

    pub const fn delete_recipe_tip(self) -> &'static str {
        match self {
            Self::En => "Delete saved recipe",
            Self::ZhCn => "删除已保存配方",
            Self::ZhTw => "刪除已儲存配方",
            Self::Ja => "保存済みレシピを削除",
            Self::Ko => "저장된 레시피 삭제",
        }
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
pub fn tool_matches_localized_query(tool_id: &str, query_lower: &str) -> bool {
    let candidates = [
        tool_name_zh_cn(tool_id),
        tool_summary_zh_cn(tool_id),
        tool_name_zh_tw(tool_id),
        tool_name_ja(tool_id),
        tool_name_ko(tool_id),
    ];
    candidates
        .into_iter()
        .flatten()
        .any(|text| text.to_lowercase().contains(query_lower))
}

fn tool_name_zh_cn(id: &str) -> Option<&'static str> {
    Some(match id {
        // json-data (9)
        "json-format" => "JSON 格式化与校验",
        "json-query" => "JSON 路径查询 (jq)",
        "data-convert" => "数据格式互转 (JSON/YAML/TOML/CSV/XML)",
        "binary-codec" => "二进制协议编解码 (MsgPack/CBOR/Protobuf)",
        "json-schema-gen" => "JSON 转代码与 Schema",
        "env-convert" => ".env / 环境变量转换",
        "json-diff" => "JSON 语义对比与 Patch",
        "json-schema-validate" => "JSON Schema Draft-07 校验",
        "table-convert" => "表格格式转换 (CSV/MD/ASCII)",
        // crypto-auth (12)
        "x509-decode" => "X.509 证书解析",
        "jwt-decode" => "JWT 解析与验签",
        "jwt-sign" => "JWT 签发与生成",
        "hash" => "哈希与 HMAC (SHA/BLAKE3/SM3)",
        "password-hash" => "密码哈希与校验 (Argon2/Bcrypt)",
        "aes-gcm" => "对称加密解密 (AES/ChaCha20/SM4)",
        "totp" => "TOTP 动态验证码",
        "webhook-verify" => "Webhook 签名生成与验证",
        "keygen" => "密钥对生成器 (Ed25519/RSA/ECDSA)",
        "pem-jwk" => "PEM ↔ JWK / JWKS 与 CSR 检查",
        "basic-auth" => "HTTP Basic Auth 编解码",
        "kdf-derive" => "密钥派生 (PBKDF2/HKDF/Scrypt/Argon2)",
        // codec (17)
        "gzip-decompress" => "Gzip / Zstd / Brotli 解压",
        "gzip-compress" => "Gzip / Zstd / Brotli 压缩",
        "base64-encode" => "Base64 编码",
        "base64-decode" => "Base64 解码",
        "url-encode" => "URL 编码",
        "url-decode" => "URL 解码",
        "hex-encode" => "Hex 十六进制编码",
        "hex-decode" => "Hex 十六进制解码",
        "html-encode" => "HTML 实体编码",
        "html-decode" => "HTML 实体解码",
        "unicode-escape" => "Unicode 转义",
        "unicode-unescape" => "Unicode 反转义",
        "string-escape" => "多语言字符串转义",
        "base-codec" => "多进制编解码 (Base32/58/85/Bech32)",
        "text-binary" => "文本与二进制 / Hexdump 转换",
        "classic-cipher" => "经典密码与摩斯电码",
        "punycode-qp" => "Punycode / Quoted-Printable / MIME",
        // network-web (8)
        "curl-parse" => "cURL 解析与代码生成",
        "url-parse" => "URL 结构解析",
        "ip-cidr" => "IP / CIDR 子网计算器",
        "http-status" => "HTTP 状态码速查",
        "http-headers" => "HTTP 请求头与 Cookie 分析",
        "user-agent" => "User-Agent 解析器",
        "url-defang" => "威胁情报 IOC 脱敏 / 还原与去追踪",
        "net-lookup" => "IP / MAC / MIME / 端口离线查询",
        // text-diff (10)
        "text-diff" => "文本对比 (Myers / Patience)",
        "regex-test" => "正则表达式测试与替换",
        "case-convert" => "命名风格转换",
        "slugify" => "URL Slug 生成器",
        "line-tools" => "行处理 (去重 / 排序 / 编号)",
        "text-stats" => "文本统计与信息熵",
        "list-compare" => "列表集合对比 (交/并/差集)",
        "list-convert" => "列表格式转换器",
        "text-extract" => "文本实体提取 (URL/邮箱/IP)",
        "text-clean" => "文本清洗与敏感信息脱敏",
        // format-dev (11)
        "sql-format" => "SQL 格式化",
        "xml-format" => "XML / SVG 格式化",
        "markdown-html" => "Markdown 转 HTML / 目录",
        "html-to-markdown" => "HTML 转 Markdown",
        "code-format" => "HTML / CSS / JS / GraphQL 格式化",
        "docker-compose" => "docker run ↔ docker-compose 互转",
        "color-convert" => "颜色格式转换与 WCAG 对比度",
        "number-base" => "进制转换器",
        "chmod-calc" => "Unix Chmod 权限计算器",
        "math-bitwise" => "数学表达式 / 位运算 / 单位换算",
        "cheatsheet" => "开发者速查手册 (Git/Docker/K8s)",
        // time-schedule (2)
        "timestamp" => "时间戳与日期互转",
        "cron-explain" => "Cron 表达式解析与下次运行",
        // generator (9)
        "id-gen" => "唯一 ID 生成器 (UUID/ULID/NanoID)",
        "id-inspect" => "ID 解析与校验 (UUID/ULID/银行卡)",
        "password-gen" => "密码 / Token / 助记词生成器",
        "qr-generate" => "二维码生成器",
        "qr-decode" => "二维码图片解码器",
        "barcode-gen" => "条形码生成器 (Code128/EAN-13)",
        "svg-placeholder" => "SVG 占位图生成器",
        "image-inspect" => "图片元信息分析与格式转换",
        "lorem-gen" => "占位文本与 Mock 数据生成",
        "json-repair" => "JSON 修复与清理",
        "json-flatten" => "JSON 扁平化与体积分析",
        "json-patch-apply" => "JSON Patch 应用器",
        "json-path" => "JSONPath 查询与路径提取",
        "php-serialize" => "PHP 序列化 ↔ JSON",
        "i18n-convert" => "移动端多语言资源转换",
        "oauth-pkce" => "OAuth 2.0 PKCE 工具",
        "secret-scan" => "密钥与凭证脱敏扫描",
        "saml-decode" => "SAML 断言解码器",
        "asn1-decode" => "ASN.1 BER/DER 解码器",
        "ssh-key" => "SSH 公钥指纹与 Randomart",
        "byte-codec" => "Varint / Base45 / 字节数组",
        "email-inspect" => "EML 邮件解析与邮箱规范化",
        "cookie-parse" => "Cookie / Set-Cookie 解析构建",
        "har-sanitize" => "HAR 抓包脱敏与性能分析",
        "db-conn-str" => "数据库连接串解析与构建",
        "dns-records" => "SPF / DMARC / PTR 记录工具",
        "url-build" => "URL 查询参数构建器",
        "ip-subnet-split" => "CIDR 子网划分与重叠检测",
        "glob-test" => "Glob 路径通配符测试",
        "log-parse" => "Nginx / Logfmt / NDJSON 日志分析",
        "text-similarity" => "文本相似度与编辑距离",
        "cjk-text" => "中文 / CJK 开发文本工具箱",
        "llm-token" => "LLM Token 估算与文本分块",
        "sql-bind" => "SQL 参数绑定 (MyBatis / JDBC)",
        "semver-tool" => "SemVer 版本比较与范围匹配",
        "svg-jsx" => "HTML/SVG 转 JSX 与 CSS URI",
        "env-diff" => ".env 环境变量对比",
        "timezone-convert" => "全球时区与夏令时转换",
        "duration-sla" => "时长 / SLA 预算 / 带宽计算",
        "ical-tool" => "iCalendar (.ics) 与 RRULE",
        "ascii-tree" => "目录树与 ASCII 框线表格",
        "gitignore-gen" => ".gitignore / .dockerignore 生成",
        "meta-tags" => "SEO / Open Graph / robots.txt",
        _ => return None,
    })
}

fn tool_summary_zh_cn(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "美化、压缩、按键排序并严格校验 JSON 语法",
        "json-query" => "使用类 jq 路径表达式离线筛选与提取 JSON 字段",
        "data-convert" => "在 JSON、YAML、TOML、CSV、XML、Query、INI、Properties 间无损互转",
        "binary-codec" => "MessagePack、CBOR 与 Protobuf Wire 二进制格式互转",
        "json-schema-gen" => "从 JSON 样例生成 JSON Schema、Rust、TypeScript、Go、Python 类型定义",
        "env-convert" => ".env、JSON、YAML、Shell Export、Docker 参数互转与敏感值脱敏",
        "json-diff" => "忽略键顺序对比两份 JSON 结构，输出可读差异或 RFC 6902 Patch",
        "json-schema-validate" => "离线使用 JSON Schema Draft-07 校验 JSON 数据并定位错误路径",
        "table-convert" => "在 JSON、CSV、TSV、Markdown、ASCII/Unicode 表格与 HTML 间互转",
        "x509-decode" => "离线解析 PEM/DER X.509 证书链、有效期、SAN 与指纹",
        "jwt-decode" => "解析 JWT Header/Payload/过期时间，并支持固定算法离线验签",
        "jwt-sign" => "离线签发 HS/RS/ES/EdDSA 算法 JWT 令牌",
        "hash" => "计算 SHA-2/3、BLAKE3、SM3、MD5、CRC32、HMAC 与文件摘要",
        "password-hash" => "Argon2id 与 Bcrypt 密码哈希生成及离线校验",
        "aes-gcm" => "AES-256-GCM、ChaCha20-Poly1305 与国密 SM4-CBC 离线加解密",
        "totp" => "离线计算 RFC 6238 TOTP 动态验证码与剩余有效期",
        "webhook-verify" => "Stripe、GitHub、Slack、Standard Webhooks 签名生成与常量时间验签",
        "keygen" => "离线生成 Ed25519、ECDSA、RSA 密钥对及 OpenSSH / PEM 格式",
        "pem-jwk" => "PEM 公私钥、JWK/JWKS 互转、RFC 7638 指纹及 CSR 请求检查",
        "basic-auth" => "生成或解码 HTTP Authorization: Basic 认证请求头",
        "kdf-derive" => "PBKDF2、HKDF、Scrypt、Argon2id 离线密钥派生",
        "gzip-decompress" => "解压 Gzip、Zlib、Deflate、Brotli、Zstd 文本与二进制文件",
        "gzip-compress" => "将文本或二进制文件压缩为 Gzip、Zlib、Deflate、Brotli、Zstd",
        "base64-encode" => "将文本或二进制文件编码为标准/URL 安全 Base64 或 Data URI",
        "base64-decode" => "解码标准/URL 安全 Base64 或 Data URI 数据",
        "url-encode" => "对 URL 或查询参数执行百分号编码",
        "url-decode" => "解码百分号编码的 URL 与查询字符串",
        "hex-encode" => "将文本或二进制数据编码为十六进制字符串",
        "hex-decode" => "将十六进制字符串还原为原始文本",
        "html-encode" => "将特殊字符编码为安全 HTML 实体",
        "html-decode" => "将 HTML 实体还原为原始字符",
        "unicode-escape" => "将非 ASCII 字符转义为 \\uXXXX / \\u{...} 序列",
        "unicode-unescape" => "将 Unicode 转义序列还原为可读文本",
        "string-escape" => "在 JSON、Rust、Python、SQL、Shell、HTML 间转义/反转义字符串",
        "base-codec" => "Base32、Base58/Check、Base62、Base85、ASCII85、Bech32 离线编解码",
        "text-binary" => "文本转二进制/十进制、经典 Hexdump 与大小端字节序翻转",
        "classic-cipher" => "ROT13/47、凯撒密码、XOR、摩斯电码与 NATO 字母表转换",
        "punycode-qp" => "国际化域名 Punycode、Quoted-Printable 与 RFC 2047 邮件头编解码",
        "curl-parse" => "解析 cURL 命令并转换为 fetch、Python、Go、Rust、JSON 代码",
        "url-parse" => "拆解 URL 协议、主机、路径、查询参数与锚点",
        "ip-cidr" => "IPv4/IPv6 CIDR 网段掩码、可用主机范围与广播地址计算",
        "http-status" => "离线查询 HTTP 状态码含义与适用场景",
        "http-headers" => "解析 HTTP 报文头、Cookie 并执行安全响应头审计",
        "user-agent" => "离线识别浏览器、内核、操作系统与设备类型",
        "url-defang" => "安全分析 IOC URL/IP 脱敏还原、SafeLinks 解包与去除追踪参数",
        "net-lookup" => "IPv4 整数/十六进制转换、IP 段转 CIDR、IPv6 ULA、MAC 厂商、MIME 与端口查询",
        "text-diff" => "高性能双栏/合并视图对比两段文本差异",
        "regex-test" => "实时高亮正则匹配分组并支持预览替换",
        "case-convert" => "在 camelCase、snake_case、PascalCase、kebab-case 等命名间互转",
        "slugify" => "将标题（支持中英文/重音字符）转换为 URL 友好 Slug",
        "line-tools" => "按行修剪、去空行、去重、排序、倒序与添加行号",
        "text-stats" => "统计字符、字节、UTF-16 单元、词数、行数与香农信息熵",
        "list-compare" => "对比两个列表的交集、并集、左侧独有、右侧独有与对称差集",
        "list-convert" => "将多行或分隔列表一键转为 SQL IN、JSON 数组、CSV、引号包裹或自定义模板",
        "text-extract" => "从非结构化日志或文本中提取 URL、邮箱、IP、UUID、JWT、哈希等实体",
        "text-clean" => "清除 ANSI 颜色码、不可见字符、重音符或脱敏手机号/邮箱/IP/密钥",
        "sql-format" => "按标准、PostgreSQL 或 MySQL 方言美化 SQL 语句",
        "xml-format" => "美化或压缩严格格式的 XML 与 SVG 文档",
        "markdown-html" => "将 Markdown 渲染为 HTML、提取目录 TOC 或纯文本",
        "html-to-markdown" => "将 HTML 文档或片段转换为整洁的 GFM Markdown",
        "code-format" => "离线美化或压缩 HTML、CSS、JavaScript 与 GraphQL 代码",
        "docker-compose" => "在 docker run 命令与 docker-compose.yml 配置间双向互转",
        "color-convert" => "在 HEX、RGB、HSL 与归一化浮点间互转并检查 WCAG 2.1 对比度",
        "number-base" => "在二进制、八进制、十进制与十六进制间即时换算",
        "chmod-calc" => "Unix 八进制与符号权限互转及 rwx 权限矩阵",
        "math-bitwise" => "科学计算、位运算、IEEE-754 浮点、存储容量、温度、CSS 单位与日期差计算",
        "cheatsheet" => "离线速查 Git、Docker、Kubernetes、HTTP、Regex、SQL、Linux 常用命令",
        "timestamp" => "Unix 秒/毫秒/微秒/纳秒时间戳与 ISO-8601 / RFC-2822 日期互转",
        "cron-explain" => "解析 Unix 5/6/7 位与 Quartz Cron 表达式并预测未来触发时间",
        "id-gen" => "批量生成 UUID v4/v7、ULID、NanoID、KSUID、Snowflake 与 ObjectID",
        "id-inspect" => "解析 UUID/ULID/Snowflake/ObjectID 时间戳并校验银行卡 Luhn 与 IBAN",
        "password-gen" => "离线生成高强度密码、安全 Token、中英文 BIP-39 助记词与密码强度审计",
        "qr-generate" => "生成终端 Unicode 块、SVG 与 Base64 PNG 二维码（支持 Wi-Fi 配置）",
        "qr-decode" => "离线解码 PNG/JPEG/WebP 图片、Data URI、SVG 或 Unicode 字符画二维码",
        "barcode-gen" => "离线生成 Code128 与 EAN-13 条形码（SVG / Data URI / HTML）",
        "svg-placeholder" => "生成可定制尺寸与配色的离线 SVG 占位图",
        "image-inspect" => "分析图片尺寸与格式，并离线清除 EXIF 元数据或转换为 PNG/JPEG/WebP",
        "lorem-gen" => "离线生成段落、句子、词组或 Mock 用户 JSON 测试数据",
        "json-repair" => "修复残缺 JSON、JSON5、Python 字典及 LLM 代码块中的注释、单引号与尾逗号",
        "json-flatten" => "将嵌套 JSON 转为点分扁平键值、还原嵌套结构，并按字段分析载荷体积占比",
        "json-patch-apply" => "对 JSON 文档应用 RFC 6902 JSON Patch 或 RFC 7396 Merge Patch 补丁",
        "json-path" => "使用 JSONPath 表达式（$..、[*]、切片、条件过滤）查询节点或列出全部路径",
        "php-serialize" => "双向转换 PHP serialize() 字符串、PHP 数组语法与标准 JSON",
        "i18n-convert" => {
            "在 Android strings.xml、iOS Localizable.strings、GNU Gettext .po 与 JSON 之间互转"
        }
        "oauth-pkce" => {
            "离线生成、派生或校验 OAuth 2.0 PKCE code_verifier、S256 code_challenge 与授权链接"
        }
        "secret-scan" => "离线扫描文本或日志中的 AWS/GitHub/Stripe/JWT/私钥等敏感凭证并一键脱敏",
        "saml-decode" => {
            "自动解码 SAML 2.0 请求与响应（URL+Base64+Deflate），格式化 XML 并提取声明"
        }
        "asn1-decode" => "递归解析 PEM/Base64/Hex/二进制中的 ASN.1 BER/DER TLV 结构与 X.509 OID",
        "ssh-key" => {
            "解析 OpenSSH 公钥与 known_hosts，输出 SHA-256/MD5 指纹、Randomart 图与 RFC 4716"
        }
        "byte-codec" => {
            "编解码 Protobuf Varint/ZigZag、Base45、Rust/C/Python 字节数组字面量与 Data URI"
        }
        "email-inspect" => "解析原始 .eml 邮件头（含 RFC 2047 编码主题）与正文，或规范化邮箱地址",
        "cookie-parse" => "解析 HTTP Cookie 与 Set-Cookie 响应头，检查安全属性并反向生成 Cookie 头",
        "har-sanitize" => {
            "自动脱敏 HAR 抓包文件中的凭证、Token 与 Cookie，或汇总慢请求与状态码统计"
        }
        "db-conn-str" => "解析或构建 PostgreSQL、MySQL、Redis、MongoDB、SQLite 数据库连接串",
        "dns-records" => {
            "解析 SPF/DMARC/DKIM/CAA DNS 记录、生成 IPv4/IPv6 PTR 反向解析名或 DMARC 策略"
        }
        "url-build" => "从多行键值或 JSON 对象安全拼接并编码 URL 查询参数，支持排序与过滤空值",
        "ip-subnet-split" => "将 IPv4/IPv6 CIDR 均分为更小前缀子网、检测多网段重叠或判断 IP 归属",
        "glob-test" => "按 .gitignore / 路径通配符（*、**、?、{a,b}、!取反）批量测试文件路径列表",
        "log-parse" => {
            "离线解析 Nginx/Apache 访问日志、Logfmt 与 NDJSON，汇总状态码、Top 路径与响应体"
        }
        "text-similarity" => {
            "对比两段文本的 Levenshtein 编辑距离、Dice 系数、词级 Jaccard 与余弦相似度"
        }
        "cjk-text" => "中英文混排盘古加空格、全角/半角标点互转、人民币财务大写、简繁转换与字符统计",
        "llm-token" => "离线估算中英代码混合文本的 LLM Token 数与上下文窗口占比，并按上限重叠分块",
        "sql-bind" => "将 MyBatis 日志、JSON 参数绑定回 SQL 占位符（?、$1、:param）并美化输出",
        "semver-tool" => {
            "解析 SemVer 2.0.0 版本号、计算升级版本、按语义排序并校验 npm/Cargo 版本范围"
        }
        "svg-jsx" => "将 HTML/SVG 转为 React JSX 或 TSX 组件、压缩优化 SVG 或生成 CSS Data URI",
        "env-diff" => "双栏对比两份 .env 配置，标出缺失项、多余项、空值与变更项并默认脱敏密钥",
        "timezone-convert" => {
            "基于 IANA 时区数据库与夏令时规则离线转换任意时间戳，并展示全球时钟矩阵"
        }
        "duration-sla" => "换算 ISO-8601/人类可读时长、计算 SRE SLA 停机预算及文件传输带宽耗时",
        "ical-tool" => "解析 .ics 日历文件、展开 RFC 5545 RRULE 重复日程或生成标准 .ics 事件",
        "ascii-tree" => "将路径列表或缩进大纲转为 Unicode/ASCII 目录树，或将表格渲染为框线字符表",
        "gitignore-gen" => {
            "离线组合多技术栈、IDE 与操作系统的去重 .gitignore 与 .dockerignore 模板"
        }
        "meta-tags" => {
            "从简单键值或 JSON 生成 HTML SEO Meta、Open Graph、Twitter 卡片、JSON-LD 与 robots.txt"
        }
        _ => return None,
    })
}

fn tool_name_zh_tw(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "JSON 格式化與驗證",
        "json-query" => "JSON 路徑查詢 (jq)",
        "data-convert" => "資料格式互轉 (JSON/YAML/TOML/CSV/XML)",
        "binary-codec" => "二進位協議編解碼 (MsgPack/CBOR/Protobuf)",
        "json-schema-gen" => "JSON 轉程式碼與 Schema",
        "env-convert" => ".env / 環境變數轉換",
        "json-diff" => "JSON 語意比對與 Patch",
        "json-schema-validate" => "JSON Schema Draft-07 驗證",
        "table-convert" => "表格格式轉換 (CSV/MD/ASCII)",
        "x509-decode" => "X.509 憑證解析",
        "jwt-decode" => "JWT 解析與驗簽",
        "jwt-sign" => "JWT 簽發與產生",
        "hash" => "雜湊與 HMAC (SHA/BLAKE3/SM3)",
        "password-hash" => "密碼雜湊與驗證 (Argon2/Bcrypt)",
        "aes-gcm" => "對稱加密解密 (AES/ChaCha20/SM4)",
        "totp" => "TOTP 動態驗證碼",
        "webhook-verify" => "Webhook 簽章產生與驗證",
        "keygen" => "金鑰對產生器 (Ed25519/RSA/ECDSA)",
        "pem-jwk" => "PEM ↔ JWK / JWKS 與 CSR 檢查",
        "basic-auth" => "HTTP Basic Auth 編解碼",
        "kdf-derive" => "金鑰衍生 (PBKDF2/HKDF/Scrypt/Argon2)",
        "gzip-decompress" => "Gzip / Zstd / Brotli 解壓縮",
        "gzip-compress" => "Gzip / Zstd / Brotli 壓縮",
        "base64-encode" => "Base64 編碼",
        "base64-decode" => "Base64 解碼",
        "url-encode" => "URL 編碼",
        "url-decode" => "URL 解碼",
        "hex-encode" => "Hex 十六進位編碼",
        "hex-decode" => "Hex 十六進位解碼",
        "html-encode" => "HTML 實體編碼",
        "html-decode" => "HTML 實體解碼",
        "unicode-escape" => "Unicode 跳脫",
        "unicode-unescape" => "Unicode 反跳脫",
        "string-escape" => "多語言字串跳脫",
        "base-codec" => "多進位編解碼 (Base32/58/85/Bech32)",
        "text-binary" => "文字與二進位 / Hexdump 轉換",
        "classic-cipher" => "經典密碼與摩斯電碼",
        "punycode-qp" => "Punycode / Quoted-Printable / MIME",
        "curl-parse" => "cURL 解析與程式碼產生",
        "url-parse" => "URL 結構解析",
        "ip-cidr" => "IP / CIDR 子網計算器",
        "http-status" => "HTTP 狀態碼速查",
        "http-headers" => "HTTP 標頭與 Cookie 分析",
        "user-agent" => "User-Agent 解析器",
        "url-defang" => "威脅情資 IOC 脫敏 / 還原與去追蹤",
        "net-lookup" => "IP / MAC / MIME / 連接埠離線查詢",
        "text-diff" => "文字比對 (Myers / Patience)",
        "regex-test" => "正規表示式測試與取代",
        "case-convert" => "命名風格轉換",
        "slugify" => "URL Slug 產生器",
        "line-tools" => "行處理 (去重 / 排序 / 編號)",
        "text-stats" => "文字統計與資訊熵",
        "list-compare" => "清單集合比對 (交/聯/差集)",
        "list-convert" => "清單格式轉換器",
        "text-extract" => "文字實體擷取 (URL/Email/IP)",
        "text-clean" => "文字清理與敏感資訊脫敏",
        "sql-format" => "SQL 格式化",
        "xml-format" => "XML / SVG 格式化",
        "markdown-html" => "Markdown 轉 HTML / 目錄",
        "html-to-markdown" => "HTML 轉 Markdown",
        "code-format" => "HTML / CSS / JS / GraphQL 格式化",
        "docker-compose" => "docker run ↔ docker-compose 互轉",
        "color-convert" => "色彩格式轉換與 WCAG 對比度",
        "number-base" => "進位轉換器",
        "chmod-calc" => "Unix Chmod 權限計算器",
        "math-bitwise" => "數學運算式 / 位元運算 / 單位換算",
        "cheatsheet" => "開發者速查手冊 (Git/Docker/K8s)",
        "timestamp" => "時間戳與日期互轉",
        "cron-explain" => "Cron 運算式解析與下次執行",
        "id-gen" => "唯一 ID 產生器 (UUID/ULID/NanoID)",
        "id-inspect" => "ID 解析與驗證 (UUID/ULID/信用卡)",
        "password-gen" => "密碼 / Token / 助記詞產生器",
        "qr-generate" => "QR Code 產生器",
        "qr-decode" => "QR Code 圖片解碼器",
        "barcode-gen" => "條碼產生器 (Code128/EAN-13)",
        "svg-placeholder" => "SVG 預留位置圖片產生器",
        "image-inspect" => "圖片中繼資料分析與格式轉換",
        "lorem-gen" => "預留文字與 Mock 資料產生",
        "json-repair" => "JSON 修復與清理",
        "json-flatten" => "JSON 扁平化與體積分析",
        "json-patch-apply" => "JSON Patch 套用器",
        "json-path" => "JSONPath 查詢與路徑提取",
        "php-serialize" => "PHP 序列化 ↔ JSON",
        "i18n-convert" => "行動端多語系資源轉換",
        "oauth-pkce" => "OAuth 2.0 PKCE 工具",
        "secret-scan" => "金鑰與憑證遮蔽掃描",
        "saml-decode" => "SAML 斷言解碼器",
        "asn1-decode" => "ASN.1 BER/DER 解碼器",
        "ssh-key" => "SSH 公鑰指紋與 Randomart",
        "byte-codec" => "Varint / Base45 / 位元組陣列",
        "email-inspect" => "EML 郵件解析與信箱正規化",
        "cookie-parse" => "Cookie / Set-Cookie 解析建構",
        "har-sanitize" => "HAR 封包遮蔽與效能分析",
        "db-conn-str" => "資料庫連線字串解析與建構",
        "dns-records" => "SPF / DMARC / PTR 記錄工具",
        "url-build" => "URL 查詢參數建構器",
        "ip-subnet-split" => "CIDR 子網路切分與重疊偵測",
        "glob-test" => "Glob 路徑萬用字元測試",
        "log-parse" => "Nginx / Logfmt / NDJSON 日誌分析",
        "text-similarity" => "文字相似度與編輯距離",
        "cjk-text" => "中文 / CJK 開發文字工具箱",
        "llm-token" => "LLM Token 估算與文字分塊",
        "sql-bind" => "SQL 參數綁定 (MyBatis / JDBC)",
        "semver-tool" => "SemVer 版本比較與範圍比對",
        "svg-jsx" => "HTML/SVG 轉 JSX 與 CSS URI",
        "env-diff" => ".env 環境變數比對",
        "timezone-convert" => "全球時區與日光節約轉換",
        "duration-sla" => "時長 / SLA 預算 / 頻寬計算",
        "ical-tool" => "iCalendar (.ics) 與 RRULE",
        "ascii-tree" => "目錄樹與 ASCII 框線表格",
        "gitignore-gen" => ".gitignore / .dockerignore 產生",
        "meta-tags" => "SEO / Open Graph / robots.txt",
        _ => return None,
    })
}

fn tool_summary_zh_tw(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "美化、壓縮、依鍵排序並嚴格驗證 JSON 語法",
        "json-query" => "使用類 jq 路徑運算式離線篩選與擷取 JSON 欄位",
        "data-convert" => "在 JSON、YAML、TOML、CSV、XML、Query、INI、Properties 間無損互轉",
        "binary-codec" => "MessagePack、CBOR 與 Protobuf Wire 二進位格式互轉",
        "json-schema-gen" => "從 JSON 範例產生 JSON Schema、Rust、TypeScript、Go、Python 型別定義",
        "env-convert" => ".env、JSON、YAML、Shell Export、Docker 參數互轉與敏感值脫敏",
        "json-diff" => "忽略鍵順序比對兩份 JSON 結構，輸出可讀差異或 RFC 6902 Patch",
        "json-schema-validate" => "離線使用 JSON Schema Draft-07 驗證 JSON 資料並定位錯誤路徑",
        "table-convert" => "在 JSON、CSV、TSV、Markdown、ASCII/Unicode 表格與 HTML 間互轉",
        "x509-decode" => "離線解析 PEM/DER X.509 憑證鏈、有效期限、SAN 與指紋",
        "jwt-decode" => "解析 JWT Header/Payload/過期時間，並支援固定演算法離線驗簽",
        "jwt-sign" => "離線簽發 HS/RS/ES/EdDSA 演算法 JWT 權杖",
        "hash" => "計算 SHA-2/3、BLAKE3、SM3、MD5、CRC32、HMAC 與檔案摘要",
        "password-hash" => "Argon2id 與 Bcrypt 密碼雜湊產生及離線驗證",
        "aes-gcm" => "AES-256-GCM、ChaCha20-Poly1305 與 SM4-CBC 離線加解密",
        "totp" => "離線計算 RFC 6238 TOTP 動態驗證碼與剩餘有效秒數",
        "webhook-verify" => "Stripe、GitHub、Slack、Standard Webhooks 簽章產生與常數時間驗簽",
        "keygen" => "離線產生 Ed25519、ECDSA、RSA 金鑰對及 OpenSSH / PEM 格式",
        "pem-jwk" => "PEM 公私鑰、JWK/JWKS 互轉、RFC 7638 指紋及 CSR 請求檢查",
        "basic-auth" => "產生或解碼 HTTP Authorization: Basic 驗證標頭",
        "kdf-derive" => "PBKDF2、HKDF、Scrypt、Argon2id 離線金鑰衍生",
        "gzip-decompress" => "解壓縮 Gzip、Zlib、Deflate、Brotli、Zstd 文字與二進位檔案",
        "gzip-compress" => "將文字或二進位檔案壓縮為 Gzip、Zlib、Deflate、Brotli、Zstd",
        "base64-encode" => "將文字或二進位檔案編碼為標準/URL 安全 Base64 或 Data URI",
        "base64-decode" => "解碼標準/URL 安全 Base64 或 Data URI 資料",
        "url-encode" => "對 URL 或查詢參數執行百分號編碼",
        "url-decode" => "解碼百分號編碼的 URL 與查詢字串",
        "hex-encode" => "將文字或二進位資料編碼為十六進位字串",
        "hex-decode" => "將十六進位字串還原為原始文字",
        "html-encode" => "將特殊字元編碼為安全 HTML 實體",
        "html-decode" => "將 HTML 實體還原為原始字元",
        "unicode-escape" => "將非 ASCII 字元跳脫為 \\uXXXX / \\u{...} 序列",
        "unicode-unescape" => "將 Unicode 跳脫序列還原為可讀文字",
        "string-escape" => "在 JSON、Rust、Python、SQL、Shell、HTML 間跳脫/反跳脫字串",
        "base-codec" => "Base32、Base58/Check、Base62、Base85、ASCII85、Bech32 離線編解碼",
        "text-binary" => "文字轉二進位/十進位、經典 Hexdump 與位元組序翻轉",
        "classic-cipher" => "ROT13/47、凱撒密碼、XOR、摩斯電碼與 NATO 字母表轉換",
        "punycode-qp" => "國際化網域 Punycode、Quoted-Printable 與 RFC 2047 郵件標頭編解碼",
        "curl-parse" => "解析 cURL 指令並轉換為 fetch、Python、Go、Rust、JSON 程式碼",
        "url-parse" => "拆解 URL 協定、主機、路徑、查詢參數與錨點",
        "ip-cidr" => "IPv4/IPv6 CIDR 網段遮罩、可用主機範圍與廣播位址計算",
        "http-status" => "離線查詢 HTTP 狀態碼含義與適用情境",
        "http-headers" => "解析 HTTP 報文標頭、Cookie 並執行安全回應標頭稽核",
        "user-agent" => "離線識別瀏覽器、核心、作業系統與裝置類型",
        "url-defang" => "安全分析 IOC URL/IP 脫敏還原、SafeLinks 解包與去除追蹤參數",
        "net-lookup" => {
            "IPv4 整數/十六進位轉換、IP 區段轉 CIDR、IPv6 ULA、MAC 廠商、MIME 與連接埠查詢"
        }
        "text-diff" => "高效能分割/合併檢視比對兩段文字差異",
        "regex-test" => "即時高亮正規表示式符合群組並支援預覽取代",
        "case-convert" => "在 camelCase、snake_case、PascalCase、kebab-case 等命名間互轉",
        "slugify" => "將標題（支援中英文/重音字元）轉換為 URL 友善 Slug",
        "line-tools" => "依行修剪、去空行、去重、排序、反轉與加入行號",
        "text-stats" => "統計字元、位元組、UTF-16 單元、字數、行數與夏農資訊熵",
        "list-compare" => "比對兩個清單的交集、聯集、左側獨有、右側獨有與對稱差集",
        "list-convert" => "將多行或分隔清單一鍵轉為 SQL IN、JSON 陣列、CSV、引號包裹或自訂範本",
        "text-extract" => "從非結構化日誌或文字中擷取 URL、Email、IP、UUID、JWT、雜湊等實體",
        "text-clean" => "清除 ANSI 顏色碼、不可見字元、重音符或脫敏手機/Email/IP/金鑰",
        "sql-format" => "依標準、PostgreSQL 或 MySQL 方言美化 SQL 陳述式",
        "xml-format" => "美化或壓縮嚴格格式的 XML 與 SVG 文件",
        "markdown-html" => "將 Markdown 渲染為 HTML、擷取目錄 TOC 或純文字",
        "html-to-markdown" => "將 HTML 文件或片段轉換為整潔的 GFM Markdown",
        "code-format" => "離線美化或壓縮 HTML、CSS、JavaScript 與 GraphQL 程式碼",
        "docker-compose" => "在 docker run 指令與 docker-compose.yml 設定間雙向互轉",
        "color-convert" => "在 HEX、RGB、HSL 與浮點色碼間互轉並檢查 WCAG 2.1 對比度",
        "number-base" => "在二進位、八進位、十進位與十六進位間即時換算",
        "chmod-calc" => "Unix 八進位與符號權限互轉及 rwx 權限矩陣",
        "math-bitwise" => "科學計算、位元運算、IEEE-754 浮點、容量、溫度、CSS 單位與日期差計算",
        "cheatsheet" => "離線速查 Git、Docker、Kubernetes、HTTP、Regex、SQL、Linux 常用指令",
        "timestamp" => "Unix 秒/毫秒/微秒/奈秒時間戳與 ISO-8601 / RFC-2822 日期互轉",
        "cron-explain" => "解析 Unix 5/6/7 位與 Quartz Cron 運算式並預測未來觸發時間",
        "id-gen" => "批次產生 UUID v4/v7、ULID、NanoID、KSUID、Snowflake 與 ObjectID",
        "id-inspect" => "解析 UUID/ULID/Snowflake/ObjectID 時間戳並驗證信用卡 Luhn 與 IBAN",
        "password-gen" => "離線產生高強度密碼、安全 Token、中英文 BIP-39 助記詞與強度稽核",
        "qr-generate" => "產生終端 Unicode 區塊、SVG 與 Base64 PNG QR Code（支援 Wi-Fi 設定）",
        "qr-decode" => "離線解碼 PNG/JPEG/WebP 圖片、Data URI、SVG 或 Unicode 字元畫 QR Code",
        "barcode-gen" => "離線產生 Code128 與 EAN-13 條碼（SVG / Data URI / HTML）",
        "svg-placeholder" => "產生可自訂尺寸與配色的離線 SVG 預留圖片",
        "image-inspect" => "分析圖片尺寸與格式，並離線清除 EXIF 中繼資料或轉換為 PNG/JPEG/WebP",
        "lorem-gen" => "離線產生段落、句子、詞彙或 Mock 使用者 JSON 測試資料",
        "json-repair" => {
            "修復殘缺 JSON、JSON5、Python 字典及 LLM 程式碼區塊中的註解、單引號與尾逗號"
        }
        "json-flatten" => "將巢狀 JSON 轉為點分扁平鍵值、還原巢狀結構，並按欄位分析載荷體積佔比",
        "json-patch-apply" => "對 JSON 文件套用 RFC 6902 JSON Patch 或 RFC 7396 Merge Patch 補丁",
        "json-path" => "使用 JSONPath 表達式（$..、[*]、切片、條件過濾）查詢節點或列出全部路徑",
        "php-serialize" => "雙向轉換 PHP serialize() 字串、PHP 陣列語法與標準 JSON",
        "i18n-convert" => {
            "在 Android strings.xml、iOS Localizable.strings、GNU Gettext .po 與 JSON 之間互轉"
        }
        "oauth-pkce" => {
            "離線產生、衍生或驗證 OAuth 2.0 PKCE code_verifier、S256 code_challenge 與授權連結"
        }
        "secret-scan" => "離線掃描文字或日誌中的 AWS/GitHub/Stripe/JWT/私鑰等敏感憑證並一鍵遮蔽",
        "saml-decode" => {
            "自動解碼 SAML 2.0 請求與回應（URL+Base64+Deflate），格式化 XML 並提取聲明"
        }
        "asn1-decode" => "遞迴解析 PEM/Base64/Hex/二進位中的 ASN.1 BER/DER TLV 結構與 X.509 OID",
        "ssh-key" => {
            "解析 OpenSSH 公鑰與 known_hosts，輸出 SHA-256/MD5 指紋、Randomart 圖與 RFC 4716"
        }
        "byte-codec" => {
            "編解碼 Protobuf Varint/ZigZag、Base45、Rust/C/Python 位元組陣列字面值與 Data URI"
        }
        "email-inspect" => "解析原始 .eml 郵件標頭（含 RFC 2047 編碼主旨）與內文，或正規化電子信箱",
        "cookie-parse" => {
            "解析 HTTP Cookie 與 Set-Cookie 回應標頭，檢查安全屬性並反向產生 Cookie 標頭"
        }
        "har-sanitize" => {
            "自動遮蔽 HAR 封包檔案中的憑證、Token 與 Cookie，或彙整慢請求與狀態碼統計"
        }
        "db-conn-str" => "解析或建構 PostgreSQL、MySQL、Redis、MongoDB、SQLite 資料庫連線字串",
        "dns-records" => {
            "解析 SPF/DMARC/DKIM/CAA DNS 記錄、產生 IPv4/IPv6 PTR 反向解析名稱或 DMARC 策略"
        }
        "url-build" => "從多列鍵值或 JSON 物件安全拼接並編碼 URL 查詢參數，支援排序與過濾空值",
        "ip-subnet-split" => "將 IPv4/IPv6 CIDR 均分為更小前綴子網路、偵測多網段重疊或判斷 IP 歸屬",
        "glob-test" => "按 .gitignore / 路徑萬用字元（*、**、?、{a,b}、!取反）批次測試檔案路徑清單",
        "log-parse" => {
            "離線解析 Nginx/Apache 存取日誌、Logfmt 與 NDJSON，彙整狀態碼、熱門路徑與統計"
        }
        "text-similarity" => {
            "比對兩段文字的 Levenshtein 編輯距離、Dice 係數、詞級 Jaccard 與餘弦相似度"
        }
        "cjk-text" => "中英文混排盤古加空白、全形/半形標點互轉、人民幣財務大寫、簡繁轉換與字元統計",
        "llm-token" => {
            "離線估算中英程式碼混合文字的 LLM Token 數與上下文視窗佔比，並按上限重疊分塊"
        }
        "sql-bind" => "將 MyBatis 日誌、JSON 參數綁定回 SQL 佔位符（?、$1、:param）並美化輸出",
        "semver-tool" => {
            "解析 SemVer 2.0.0 版本號、計算升級版本、按語意排序並驗證 npm/Cargo 版本範圍"
        }
        "svg-jsx" => "將 HTML/SVG 轉為 React JSX 或 TSX 元件、壓縮最佳化 SVG 或產生 CSS Data URI",
        "env-diff" => "雙欄比對兩份 .env 設定，標出缺失項、多餘項、空值與變更項並預設遮蔽金鑰",
        "timezone-convert" => {
            "基於 IANA 時區資料庫與日光節約規則離線轉換任意時間戳，並展示全球時鐘矩陣"
        }
        "duration-sla" => "換算 ISO-8601/人類可讀時長、計算 SRE SLA 停機預算及檔案傳輸頻寬耗時",
        "ical-tool" => "解析 .ics 行事曆檔案、展開 RFC 5545 RRULE 重複排程或產生標準 .ics 事件",
        "ascii-tree" => "將路徑清單或縮排大綱轉為 Unicode/ASCII 目錄樹，或將表格繪製為框線字元表",
        "gitignore-gen" => {
            "離線組合多技術堆疊、IDE 與作業系統的去重 .gitignore 與 .dockerignore 範本"
        }
        "meta-tags" => {
            "從簡單鍵值或 JSON 產生 HTML SEO Meta、Open Graph、Twitter 卡片、JSON-LD 與 robots.txt"
        }
        _ => return None,
    })
}

fn tool_name_ja(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "JSON 整形・検証",
        "json-query" => "JSON クエリ (jq)",
        "data-convert" => "データ形式変換 (JSON/YAML/TOML/CSV)",
        "binary-codec" => "バイナリ変換 (MsgPack/CBOR/Protobuf)",
        "json-schema-gen" => "JSON → コード / Schema 生成",
        "env-convert" => ".env / 環境変数変換",
        "json-diff" => "JSON 構造差分・Patch",
        "json-schema-validate" => "JSON Schema 検証",
        "table-convert" => "テーブル形式変換 (CSV/MD/ASCII)",
        "x509-decode" => "X.509 証明書解析",
        "jwt-decode" => "JWT デコード・検証",
        "jwt-sign" => "JWT 署名・生成",
        "hash" => "ハッシュ・HMAC (SHA/BLAKE3/SM3)",
        "password-hash" => "パスワードハッシュ (Argon2/Bcrypt)",
        "aes-gcm" => "共通鍵暗号化 (AES/ChaCha20/SM4)",
        "totp" => "TOTP ワンタイムコード",
        "webhook-verify" => "Webhook 署名生成・検証",
        "keygen" => "鍵ペア生成 (Ed25519/RSA/ECDSA)",
        "pem-jwk" => "PEM ↔ JWK / JWKS・CSR 検査",
        "basic-auth" => "HTTP Basic 認証変換",
        "kdf-derive" => "鍵導出 (PBKDF2/HKDF/Scrypt)",
        "gzip-decompress" => "Gzip / Zstd / Brotli 展開",
        "gzip-compress" => "Gzip / Zstd / Brotli 圧縮",
        "base64-encode" => "Base64 エンコード",
        "base64-decode" => "Base64 デコード",
        "url-encode" => "URL エンコード",
        "url-decode" => "URL デコード",
        "hex-encode" => "Hex 16進エンコード",
        "hex-decode" => "Hex 16進デコード",
        "html-encode" => "HTML エンティティ変換",
        "html-decode" => "HTML エンティティ復元",
        "unicode-escape" => "Unicode エスケープ",
        "unicode-unescape" => "Unicode アンエスケープ",
        "string-escape" => "文字列エスケープ",
        "base-codec" => "多基数エンコード (Base32/58/85/Bech32)",
        "text-binary" => "テキスト ↔ 2進数・Hexdump",
        "classic-cipher" => "古典暗号・モールス信号",
        "punycode-qp" => "Punycode / Quoted-Printable / MIME",
        "curl-parse" => "cURL 解析・コード生成",
        "url-parse" => "URL 構造解析",
        "ip-cidr" => "IP / CIDR サブネット計算",
        "http-status" => "HTTP ステータスコード辞典",
        "http-headers" => "HTTP ヘッダ・Cookie 解析",
        "user-agent" => "User-Agent 解析",
        "url-defang" => "IOC 無害化 / 復元・トラッカー除去",
        "net-lookup" => "IP / MAC / MIME / ポート検索",
        "text-diff" => "テキスト差分比較",
        "regex-test" => "正規表現テスト・置換",
        "case-convert" => "命名規則変換",
        "slugify" => "URL スラッグ生成",
        "line-tools" => "行処理 (重複削除・ソート・行番号)",
        "text-stats" => "テキスト統計・エントロピー",
        "list-compare" => "リスト集合比較",
        "list-convert" => "リスト形式変換",
        "text-extract" => "エンティティ抽出 (URL/Email/IP)",
        "text-clean" => "テキスト整形・PII マスク",
        "sql-format" => "SQL 整形",
        "xml-format" => "XML / SVG 整形",
        "markdown-html" => "Markdown → HTML / 目次",
        "html-to-markdown" => "HTML → Markdown 変換",
        "code-format" => "HTML / CSS / JS / GraphQL 整形",
        "docker-compose" => "docker run ↔ Compose 変換",
        "color-convert" => "色コード変換・WCAG コントラスト",
        "number-base" => "進数変換",
        "chmod-calc" => "Unix Chmod 権限計算",
        "math-bitwise" => "数式・ビット演算・単位換算",
        "cheatsheet" => "開発チートシート (Git/Docker/K8s)",
        "timestamp" => "タイムスタンプ・日時変換",
        "cron-explain" => "Cron 式解析・次回実行予定",
        "id-gen" => "ID 生成 (UUID/ULID/NanoID)",
        "id-inspect" => "ID 解析・検証 (UUID/ULID/Luhn)",
        "password-gen" => "パスワード・トークン・ニーモニック生成",
        "qr-generate" => "QR コード生成",
        "qr-decode" => "QR コード画像デコード",
        "barcode-gen" => "バーコード生成 (Code128/EAN-13)",
        "svg-placeholder" => "SVG プレースホルダー画像生成",
        "image-inspect" => "画像メタデータ検査・形式変換",
        "lorem-gen" => "ダミーテキスト・Mock JSON 生成",
        "json-repair" => "JSON 修復・クリーンアップ",
        "json-flatten" => "JSON フラット化・サイズ分析",
        "json-patch-apply" => "JSON Patch 適用ツール",
        "json-path" => "JSONPath クエリ・パス一覧",
        "php-serialize" => "PHP serialize ↔ JSON",
        "i18n-convert" => "i18n 翻訳ファイル変換",
        "oauth-pkce" => "OAuth 2.0 PKCE 生成・検証",
        "secret-scan" => "シークレット検出・マスク",
        "saml-decode" => "SAML アサーションデコーダ",
        "asn1-decode" => "ASN.1 BER/DER デコーダ",
        "ssh-key" => "SSH 公開鍵指紋・Randomart",
        "byte-codec" => "Varint / Base45 / バイト配列",
        "email-inspect" => "EML 解析・メール正規化",
        "cookie-parse" => "Cookie / Set-Cookie 解析",
        "har-sanitize" => "HAR 機密除去・性能分析",
        "db-conn-str" => "DB 接続文字列解析・生成",
        "dns-records" => "SPF / DMARC / PTR レコード",
        "url-build" => "URL クエリビルダー",
        "ip-subnet-split" => "CIDR サブネット分割・重複検出",
        "glob-test" => "Glob パスマッチ検証",
        "log-parse" => "Nginx / Logfmt / NDJSON 解析",
        "text-similarity" => "テキスト類似度・編集距離",
        "cjk-text" => "CJK / 中国語テキスト開発ツール",
        "llm-token" => "LLM トークン見積り・分割",
        "sql-bind" => "SQL パラメータ結合 (MyBatis/JDBC)",
        "semver-tool" => "SemVer 比較・範囲チェック",
        "svg-jsx" => "HTML/SVG → JSX・CSS URI",
        "env-diff" => ".env 環境変数比較",
        "timezone-convert" => "世界時計・IANA タイムゾーン",
        "duration-sla" => "時間・SLA 稼働率・転送 ETA",
        "ical-tool" => "iCalendar (.ics)・RRULE 展開",
        "ascii-tree" => "ディレクトリツリー・ASCII 表",
        "gitignore-gen" => ".gitignore / .dockerignore 生成",
        "meta-tags" => "SEO / OGP / robots.txt 生成",
        _ => return None,
    })
}

fn tool_summary_ja(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "JSON の整形・圧縮・キーソートおよび構文検証",
        "json-query" => "jq 風パス式で JSON フィールドをオフライン抽出",
        "data-convert" => "JSON・YAML・TOML・CSV・XML・Query・INI・Properties を相互変換",
        "binary-codec" => "MessagePack・CBOR・Protobuf Wire バイナリ形式を相互変換",
        "json-schema-gen" => "JSON サンプルから JSON Schema・Rust・TypeScript・Go・Python 型を生成",
        "env-convert" => ".env・JSON・YAML・Shell Export・Docker 引数変換と機密値マスク",
        "json-diff" => "キー順序を無視して 2 つの JSON を構造比較し RFC 6902 Patch を出力",
        "json-schema-validate" => "JSON Schema Draft-07 で JSON をオフライン検証",
        "table-convert" => "JSON・CSV・TSV・Markdown・ASCII/Unicode 表・HTML を相互変換",
        "x509-decode" => "PEM/DER X.509 証明書チェーン・有効期限・SAN・フィンガープリント解析",
        "jwt-decode" => "JWT のヘッダ・ペイロード・有効期限を解析し署名を検証",
        "jwt-sign" => "HS/RS/ES/EdDSA アルゴリズムで JWT トークンをオフライン発行",
        "hash" => "SHA-2/3・BLAKE3・SM3・MD5・CRC32・HMAC ハッシュを計算",
        "password-hash" => "Argon2id / Bcrypt パスワードハッシュ生成・検証",
        "aes-gcm" => "AES-256-GCM・ChaCha20-Poly1305・SM4-CBC 暗号化・復号",
        "totp" => "RFC 6238 TOTP ワンタイムコードと残り有効秒数をオフライン計算",
        "webhook-verify" => "Stripe・GitHub・Slack・Standard Webhooks 署名生成と定時間検証",
        "keygen" => "Ed25519・ECDSA・RSA 鍵ペアを OpenSSH / PEM 形式で生成",
        "pem-jwk" => "PEM・JWK/JWKS 相互変換、RFC 7638 サムプリント、CSR 検証",
        "basic-auth" => "HTTP Authorization: Basic 認証ヘッダの生成・復号",
        "kdf-derive" => "PBKDF2・HKDF・Scrypt・Argon2id オフライン鍵導出",
        "gzip-decompress" => "Gzip・Zlib・Deflate・Brotli・Zstd のテキストおよびバイナリ展開",
        "gzip-compress" => "テキストやバイナリを Gzip・Zlib・Deflate・Brotli・Zstd 圧縮",
        "base64-encode" => "テキスト・バイナリを標準/URL 安全 Base64 または Data URI に変換",
        "base64-decode" => "標準/URL 安全 Base64 および Data URI データを復号",
        "url-encode" => "URL やクエリパラメータをパーセントエンコード",
        "url-decode" => "パーセントエンコードされた URL やクエリ文字列を復号",
        "hex-encode" => "テキスト・バイナリを 16 進文字列へエンコード",
        "hex-decode" => "16 進文字列を元のテキストへ復元",
        "html-encode" => "特殊文字を安全な HTML エンティティへ変換",
        "html-decode" => "HTML エンティティを元の文字へ復元",
        "unicode-escape" => "非 ASCII 文字を \\uXXXX / \\u{...} 形式へエスケープ",
        "unicode-unescape" => "Unicode エスケープ列を読みやすいテキストへ復元",
        "string-escape" => "JSON・Rust・Python・SQL・Shell・HTML 間で文字列をエスケープ/復元",
        "base-codec" => "Base32・Base58/Check・Base62・Base85・ASCII85・Bech32 変換",
        "text-binary" => "テキストの 2 進/10 進変換、Hexdump およびエンディアン反転",
        "classic-cipher" => "ROT13/47・シーザー暗号・XOR・モールス信号・NATO 音標文字",
        "punycode-qp" => "国際化ドメイン Punycode・Quoted-Printable・RFC 2047 ヘッダ変換",
        "curl-parse" => "cURL コマンドを解析し fetch・Python・Go・Rust・JSON へ変換",
        "url-parse" => "URL のスキーム・ホスト・パス・クエリ・フラグメントを分解",
        "ip-cidr" => "IPv4/IPv6 CIDR サブネットマスク・ホスト範囲・ブロードキャスト計算",
        "http-status" => "HTTP ステータスコードの意味と利用場面をオフライン検索",
        "http-headers" => "HTTP ヘッダ・Cookie 解析とセキュリティヘッダ監査",
        "user-agent" => "ブラウザ・レンダリングエンジン・OS・デバイス種別をオフライン判定",
        "url-defang" => "脅威インテリジェンス IOC URL/IP 無害化・復元と追跡パラメータ除去",
        "net-lookup" => "IPv4 整数/Hex・CIDR 集約・IPv6 ULA・MAC ベンダ・MIME・ポート検索",
        "text-diff" => "Myers / Patience アルゴリズムで 2 つのテキスト差分を高速比較",
        "regex-test" => "正規表現の一致箇所をリアルタイム強調表示し置換をプレビュー",
        "case-convert" => "camelCase・snake_case・PascalCase・kebab-case などを一括変換",
        "slugify" => "タイトル（多言語・アクセント対応）を URL 向け Slug へ変換",
        "line-tools" => "行単位のトリム・空行除去・重複削除・ソート・行番号付与",
        "text-stats" => "文字数・バイト数・UTF-16 単位・単語数・行数・シャノンエントロピー集計",
        "list-compare" => "2 つのリストの積集合・和集合・差集合を比較",
        "list-convert" => "リストを SQL IN・JSON 配列・CSV・引用符付きテキストへ一括変換",
        "text-extract" => "ログや文章から URL・メール・IP・UUID・JWT・ハッシュを一括抽出",
        "text-clean" => "ANSI 色コード・不可視文字除去および個人情報・機密値のマスク処理",
        "sql-format" => "標準・PostgreSQL・MySQL 方言で SQL クエリを整形",
        "xml-format" => "厳格な XML および SVG ドキュメントの整形・圧縮",
        "markdown-html" => "Markdown を HTML へ変換し目次 (TOC) またはプレーンテキストを抽出",
        "html-to-markdown" => "HTML 文書・断片をクリーンな GFM Markdown へ変換",
        "code-format" => "HTML・CSS・JavaScript・GraphQL コードをオフライン整形・圧縮",
        "docker-compose" => "docker run コマンドと docker-compose.yml を相互変換",
        "color-convert" => "HEX・RGB・HSL 変換および WCAG 2.1 コントラスト比チェック",
        "number-base" => "2 進・8 進・10 進・16 進数をリアルタイム相互変換",
        "chmod-calc" => "Unix 8 進数と記号権限を相互変換し rwx 権限表を表示",
        "math-bitwise" => "数式・ビット演算・IEEE-754・容量・温度・CSS 単位・日付差計算",
        "cheatsheet" => "Git・Docker・Kubernetes・HTTP・Regex・SQL・Linux のオフライン早見表",
        "timestamp" => "Unix タイムスタンプと ISO-8601 / RFC-2822 日時を相互変換",
        "cron-explain" => "Unix / Quartz Cron 式を解析し次回実行時刻を一覧表示",
        "id-gen" => "UUID v4/v7・ULID・NanoID・KSUID・Snowflake・ObjectID を一括生成",
        "id-inspect" => "UUID/ULID/Snowflake の時刻抽出および Luhn・IBAN 検証",
        "password-gen" => "高強度パスワード・トークン・BIP-39 ニーモニック生成と強度監査",
        "qr-generate" => "Unicode・SVG・PNG Data URI 形式で QR コードを生成（Wi-Fi 対応）",
        "qr-decode" => "PNG/JPEG/WebP 画像・Data URI・SVG・Unicode QR をオフライン復号",
        "barcode-gen" => "Code128 / EAN-13 バーコードを SVG・Data URI・HTML で生成",
        "svg-placeholder" => "サイズ・配色を指定してオフライン SVG プレースホルダー画像を生成",
        "image-inspect" => "画像メタデータ解析、EXIF 削除および PNG/JPEG/WebP 形式変換",
        "lorem-gen" => "ダミー段落・文・単語および Mock ユーザー JSON データを生成",
        "json-repair" => "壊れた JSON、JSON5、Python 辞書、LLM 出力のコメント・末尾カンマ・単一引用符を修復",
        "json-flatten" => "ネスト JSON のドット区切りフラット化・復元とキー別ペイロードサイズ分析",
        "json-patch-apply" => "JSON ドキュメントに RFC 6902 JSON Patch または RFC 7396 Merge Patch を適用",
        "json-path" => "JSONPath 式（$..、[*]、スライス、フィルタ）でクエリ実行または全パス列挙",
        "php-serialize" => "PHP serialize() 文字列・PHP 配列リテラルと JSON を相互変換",
        "i18n-convert" => "Android strings.xml・iOS Localizable.strings・GNU Gettext .po・JSON を相互変換",
        "oauth-pkce" => "OAuth 2.0 PKCE code_verifier・S256 challenge・認可 URL をオフライン生成・検証",
        "secret-scan" => "テキストやログ内の AWS/GitHub/Stripe/JWT/秘密鍵などをオフライン検出・マスク",
        "saml-decode" => "SAML 2.0 リクエスト/レスポンス（URL+Base64+Deflate）を自動復号し XML 整形・クレーム抽出",
        "asn1-decode" => "PEM/Base64/Hex/バイナリの ASN.1 BER/DER TLV 構造と X.509 OID を再帰解析",
        "ssh-key" => "OpenSSH 公開鍵・known_hosts を解析し SHA-256/MD5 指紋・Randomart・RFC 4716 を出力",
        "byte-codec" => "Protobuf Varint/ZigZag・Base45・Rust/C/Python バイト配列・Data URI を変換・検査",
        "email-inspect" => "生の .eml ヘッダ（RFC 2047 件名復号含む）と本文を解析、またはメールアドレスを正規化",
        "cookie-parse" => "HTTP Cookie / Set-Cookie ヘッダの解析・セキュリティ属性診断とヘッダ生成",
        "har-sanitize" => "HAR ファイルから認証情報・トークン・Cookie を自動除去、または通信性能を集計",
        "db-conn-str" => "PostgreSQL・MySQL・Redis・MongoDB・SQLite 接続文字列を解析または構築",
        "dns-records" => "SPF/DMARC/DKIM/CAA レコード解析、IPv4/IPv6 PTR 逆引き生成、DMARC ポリシー作成",
        "url-build" => "キー=値または JSON から URL クエリパラメータを安全に組み立て（ソート・空値除外対応）",
        "ip-subnet-split" => "IPv4/IPv6 CIDR のサブネット分割、CIDR 重複検出、IP 包含判定",
        "glob-test" => "パス一覧に対して .gitignore / Glob パターン（*、**、?、{a,b}、!否定）を一括検証",
        "log-parse" => "Nginx/Apache・Logfmt・NDJSON ログを解析しステータスコード・上位パスを集計",
        "text-similarity" => "2 つのテキストのレーベンシュタイン距離・Dice・Jaccard・コサイン類似度を算出",
        "cjk-text" => "CJK-英数自動スペース、全角/半角変換、人民元大文字表記、簡体↔繁体変換と文字種統計",
        "llm-token" => "多言語・コード混在テキストの LLM トークン数見積りとオーバーラップ付きチャンク分割",
        "sql-bind" => "MyBatis ログや JSON 引数を SQL プレースホルダ（?、$1、:param）へ結合して整形",
        "semver-tool" => "SemVer 2.0.0 解析・バージョン更新候補・昇降順ソート・npm/Cargo 範囲マッチ検証",
        "svg-jsx" => "HTML/SVG を React JSX/TSX コンポーネントへ変換、SVG 圧縮、CSS Data URI 生成",
        "env-diff" => "2 つの .env ファイルを比較し欠落・余剰・空値・変更キーを抽出（機密マスク対応）",
        "timezone-convert" => "IANA タイムゾーン DB と夏時間ルールで時刻をオフライン変換し世界時計一覧を表示",
        "duration-sla" => "ISO-8601/人間向け時間の単位変換、SRE SLA ダウンタイム予算、回線転送 ETA 計算",
        "ical-tool" => ".ics カレンダー解析、RFC 5545 RRULE の次回予定展開、標準 .ics イベント生成",
        "ascii-tree" => "パス一覧やインデント階層から Unicode/ASCII ツリーを作成、または罫線テーブルを描画",
        "gitignore-gen" => "主要言語・IDE・OS テンプレートから重複のない .gitignore / .dockerignore を生成",
        "meta-tags" => "簡単なキー値または JSON から SEO Meta・Open Graph・Twitter Card・JSON-LD・robots.txt を生成",
        _ => return None,
    })
}

fn tool_name_ko(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "JSON 포맷터 및 검증기",
        "json-query" => "JSON 쿼리 (jq)",
        "data-convert" => "데이터 형식 변환 (JSON/YAML/TOML/CSV)",
        "binary-codec" => "바이너리 코덱 (MsgPack/CBOR/Protobuf)",
        "json-schema-gen" => "JSON → 코드 / 스키마 생성",
        "env-convert" => ".env / 환경 변수 변환",
        "json-diff" => "JSON 구조 비교 및 Patch",
        "json-schema-validate" => "JSON Schema 검증",
        "table-convert" => "테이블 형식 변환 (CSV/MD/ASCII)",
        "x509-decode" => "X.509 인증서 분석",
        "jwt-decode" => "JWT 디코딩 및 검증",
        "jwt-sign" => "JWT 서명 및 생성",
        "hash" => "해시 및 HMAC (SHA/BLAKE3/SM3)",
        "password-hash" => "비밀번호 해시 (Argon2/Bcrypt)",
        "aes-gcm" => "대칭키 암복호화 (AES/ChaCha20/SM4)",
        "totp" => "TOTP 일회용 코드",
        "webhook-verify" => "Webhook 서명 생성 및 검증",
        "keygen" => "키 쌍 생성기 (Ed25519/RSA/ECDSA)",
        "pem-jwk" => "PEM ↔ JWK / JWKS 및 CSR 검사",
        "basic-auth" => "HTTP Basic 인증 변환",
        "kdf-derive" => "키 유도 (PBKDF2/HKDF/Scrypt)",
        "gzip-decompress" => "Gzip / Zstd / Brotli 압축 해제",
        "gzip-compress" => "Gzip / Zstd / Brotli 압축",
        "base64-encode" => "Base64 인코딩",
        "base64-decode" => "Base64 디코딩",
        "url-encode" => "URL 인코딩",
        "url-decode" => "URL 디코딩",
        "hex-encode" => "Hex 16진수 인코딩",
        "hex-decode" => "Hex 16진수 디코딩",
        "html-encode" => "HTML 엔티티 인코딩",
        "html-decode" => "HTML 엔티티 디코딩",
        "unicode-escape" => "유니코드 이스케이프",
        "unicode-unescape" => "유니코드 언이스케이프",
        "string-escape" => "문자열 이스케이프",
        "base-codec" => "다중 진법 코덱 (Base32/58/85/Bech32)",
        "text-binary" => "텍스트 ↔ 이진수 / Hexdump",
        "classic-cipher" => "고전 암호 및 모스 부호",
        "punycode-qp" => "Punycode / Quoted-Printable / MIME",
        "curl-parse" => "cURL 파싱 및 코드 생성",
        "url-parse" => "URL 구조 분석",
        "ip-cidr" => "IP / CIDR 서브넷 계산기",
        "http-status" => "HTTP 상태 코드 조회",
        "http-headers" => "HTTP 헤더 및 쿠키 분석",
        "user-agent" => "User-Agent 분석기",
        "url-defang" => "IOC 무해화 / 복원 및 트래커 제거",
        "net-lookup" => "IP / MAC / MIME / 포트 조회",
        "text-diff" => "텍스트 비교 (Diff)",
        "regex-test" => "정규식 테스트 및 치환",
        "case-convert" => "네이밍 케이스 변환",
        "slugify" => "URL 슬러그 생성기",
        "line-tools" => "줄 처리 (중복 제거 / 정렬 / 번호)",
        "text-stats" => "텍스트 통계 및 엔트로피",
        "list-compare" => "목록 집합 비교",
        "list-convert" => "목록 형식 변환기",
        "text-extract" => "텍스트 엔티티 추출 (URL/이메일/IP)",
        "text-clean" => "텍스트 정리 및 개인정보 마스킹",
        "sql-format" => "SQL 포맷터",
        "xml-format" => "XML / SVG 포맷터",
        "markdown-html" => "Markdown → HTML / 목차",
        "html-to-markdown" => "HTML → Markdown 변환",
        "code-format" => "HTML / CSS / JS / GraphQL 포맷터",
        "docker-compose" => "docker run ↔ Compose 변환",
        "color-convert" => "색상 변환 및 WCAG 대비",
        "number-base" => "진법 변환기",
        "chmod-calc" => "Unix Chmod 권한 계산기",
        "math-bitwise" => "수식 / 비트 연산 / 단위 환산",
        "cheatsheet" => "개발자 치트시트 (Git/Docker/K8s)",
        "timestamp" => "타임스탬프 및 날짜 변환",
        "cron-explain" => "Cron 표현식 분석 및 실행 예정",
        "id-gen" => "고유 ID 생성기 (UUID/ULID/NanoID)",
        "id-inspect" => "ID 분석 및 검증 (UUID/ULID/Luhn)",
        "password-gen" => "비밀번호 / 토큰 / 니모닉 생성기",
        "qr-generate" => "QR 코드 생성기",
        "qr-decode" => "QR 코드 이미지 디코더",
        "barcode-gen" => "바코드 생성기 (Code128/EAN-13)",
        "svg-placeholder" => "SVG 플레이스홀더 이미지 생성",
        "image-inspect" => "이미지 메타데이터 분석 및 변환",
        "lorem-gen" => "더미 텍스트 및 Mock JSON 생성",
        "json-repair" => "JSON 자동 복구 및 정리",
        "json-flatten" => "JSON 평탄화 및 크기 분석",
        "json-patch-apply" => "JSON Patch 적용기",
        "json-path" => "JSONPath 쿼리 및 경로 추출",
        "php-serialize" => "PHP 직렬화 ↔ JSON",
        "i18n-convert" => "모바일 다국어 리소스 변환",
        "oauth-pkce" => "OAuth 2.0 PKCE 생성·검증",
        "secret-scan" => "시크릿·키 유출 스캔 및 마스킹",
        "saml-decode" => "SAML 어설션 디코더",
        "asn1-decode" => "ASN.1 BER/DER 디코더",
        "ssh-key" => "SSH 공개키 지문 및 Randomart",
        "byte-codec" => "Varint / Base45 / 바이트 배열",
        "email-inspect" => "EML 메일 파싱 및 주소 정규화",
        "cookie-parse" => "Cookie / Set-Cookie 파싱·생성",
        "har-sanitize" => "HAR 민감정보 제거 및 성능 분석",
        "db-conn-str" => "DB 연결 문자열 파싱·생성",
        "dns-records" => "SPF / DMARC / PTR 레코드 도구",
        "url-build" => "URL 쿼리 빌더",
        "ip-subnet-split" => "CIDR 서브넷 분할 및 중복 검사",
        "glob-test" => "Glob 경로 패턴 테스터",
        "log-parse" => "Nginx / Logfmt / NDJSON 로그 분석",
        "text-similarity" => "텍스트 유사도 및 편집 거리",
        "cjk-text" => "CJK / 중문 개발 텍스트 도구",
        "llm-token" => "LLM 토큰 추정 및 청킹",
        "sql-bind" => "SQL 파라미터 바인딩 (MyBatis/JDBC)",
        "semver-tool" => "SemVer 비교 및 범위 검사",
        "svg-jsx" => "HTML/SVG → JSX 및 CSS URI",
        "env-diff" => ".env 환경변수 비교",
        "timezone-convert" => "세계 시계 및 IANA 시간대 변환",
        "duration-sla" => "기간·SLA 가용성·대역폭 계산기",
        "ical-tool" => "iCalendar (.ics) 및 RRULE 전개",
        "ascii-tree" => "디렉터리 트리 및 ASCII 표",
        "gitignore-gen" => ".gitignore / .dockerignore 생성",
        "meta-tags" => "SEO / Open Graph / robots.txt",
        _ => return None,
    })
}

fn tool_summary_ko(id: &str) -> Option<&'static str> {
    Some(match id {
        "json-format" => "JSON 정렬·압축·키 정렬 및 문법 검증",
        "json-query" => "jq 스타일 경로 표현식으로 JSON 필드를 오프라인 추출",
        "data-convert" => "JSON·YAML·TOML·CSV·XML·Query·INI·Properties 간 상호 변환",
        "binary-codec" => "MessagePack·CBOR·Protobuf Wire 바이너리 형식 상호 변환",
        "json-schema-gen" => "JSON 샘플에서 JSON Schema·Rust·TypeScript·Go·Python 타입 생성",
        "env-convert" => ".env·JSON·YAML·Shell Export·Docker 인자 변환 및 민감 값 마스킹",
        "json-diff" => "키 순서를 무시하고 두 JSON을 구조적으로 비교해 RFC 6902 Patch 출력",
        "json-schema-validate" => "JSON Schema Draft-07로 JSON 데이터를 오프라인 검증",
        "table-convert" => "JSON·CSV·TSV·Markdown·ASCII/Unicode 표·HTML 간 변환",
        "x509-decode" => "PEM/DER X.509 인증서 체인·유효기간·SAN·지문 오프라인 분석",
        "jwt-decode" => "JWT 헤더·페이로드·만료 시간 분석 및 서명 검증",
        "jwt-sign" => "HS/RS/ES/EdDSA 알고리즘으로 JWT 토큰 오프라인 서명",
        "hash" => "SHA-2/3·BLAKE3·SM3·MD5·CRC32·HMAC 다이제스트 계산",
        "password-hash" => "Argon2id / Bcrypt 비밀번호 해시 생성 및 검증",
        "aes-gcm" => "AES-256-GCM·ChaCha20-Poly1305·SM4-CBC 대칭 암복호화",
        "totp" => "RFC 6238 TOTP 일회용 인증 코드 및 남은 시간 오프라인 계산",
        "webhook-verify" => "Stripe·GitHub·Slack·Standard Webhooks 서명 생성 및 검증",
        "keygen" => "Ed25519·ECDSA·RSA 키 쌍을 OpenSSH / PEM 형식으로 오프라인 생성",
        "pem-jwk" => "PEM·JWK/JWKS 상호 변환, RFC 7638 지문 및 CSR 검사",
        "basic-auth" => "HTTP Authorization: Basic 인증 헤더 생성 및 디코딩",
        "kdf-derive" => "PBKDF2·HKDF·Scrypt·Argon2id 오프라인 키 유도",
        "gzip-decompress" => "Gzip·Zlib·Deflate·Brotli·Zstd 텍스트 및 바이너리 압축 해제",
        "gzip-compress" => "텍스트 또는 바이너리를 Gzip·Zlib·Deflate·Brotli·Zstd 압축",
        "base64-encode" => "텍스트·바이너리를 표준/URL 안전 Base64 또는 Data URI로 인코딩",
        "base64-decode" => "표준/URL 안전 Base64 및 Data URI 데이터 디코딩",
        "url-encode" => "URL 및 쿼리 매개변수 퍼센트 인코딩",
        "url-decode" => "퍼센트 인코딩된 URL 및 쿼리 문자열 디코딩",
        "hex-encode" => "텍스트·바이너리를 16진수 문자열로 인코딩",
        "hex-decode" => "16진수 문자열을 원본 텍스트로 복원",
        "html-encode" => "특수 문자를 안전한 HTML 엔티티로 인코딩",
        "html-decode" => "HTML 엔티티를 원래 문자로 디코딩",
        "unicode-escape" => "비 ASCII 문자를 \\uXXXX / \\u{...} 시퀀스로 이스케이프",
        "unicode-unescape" => "Unicode 이스케이프 시퀀스를 읽을 수 있는 텍스트로 복원",
        "string-escape" => "JSON·Rust·Python·SQL·Shell·HTML 문자열 이스케이프/복원",
        "base-codec" => "Base32·Base58/Check·Base62·Base85·ASCII85·Bech32 변환",
        "text-binary" => "텍스트 2진/10진 변환, Hexdump 및 엔디안 바이트 순서 반전",
        "classic-cipher" => "ROT13/47·카이사르 암호·XOR·모스 부호·NATO 음성 문자 변환",
        "punycode-qp" => "국제화 도메인 Punycode·Quoted-Printable·RFC 2047 헤더 변환",
        "curl-parse" => "cURL 명령을 파싱해 fetch·Python·Go·Rust·JSON 코드로 생성",
        "url-parse" => "URL 프로토콜·호스트·경로·쿼리 매개변수·프래그먼트 분해",
        "ip-cidr" => "IPv4/IPv6 CIDR 서브넷 마스크·호스트 범위·브로드캐스트 계산",
        "http-status" => "HTTP 상태 코드 의미 및 사용 사례 오프라인 조회",
        "http-headers" => "HTTP 헤더·쿠키 파싱 및 보안 응답 헤더 감사",
        "user-agent" => "브라우저·엔진·운영체제·기기 유형 오프라인 식별",
        "url-defang" => "위협 인텔리전스 IOC URL/IP 무력화·복원 및 추적 파라미터 제거",
        "net-lookup" => "IPv4 정수/Hex·CIDR 병합·IPv6 ULA·MAC 제조사·MIME·포트 조회",
        "text-diff" => "Myers / Patience 알고리즘으로 두 텍스트의 차이점을 빠르게 비교",
        "regex-test" => "정규식 일치 항목을 실시간 하이라이트하고 치환 결과 미리보기",
        "case-convert" => "camelCase·snake_case·PascalCase·kebab-case 등 명명 규칙 변환",
        "slugify" => "제목(다국어·악센트 지원)을 URL 친화적 Slug로 변환",
        "line-tools" => "줄 단위 공백 제거·빈 줄 삭제·중복 제거·정렬·줄 번호 추가",
        "text-stats" => "문자·바이트·UTF-16 단위·단어·줄 수 및 섀넌 엔트로피 통계",
        "list-compare" => "두 목록의 교집합·합집합·차집합 및 대칭 차집합 비교",
        "list-convert" => "목록을 SQL IN, JSON 배열, CSV, 인용 부호 형식으로 일괄 변환",
        "text-extract" => "로그나 텍스트에서 URL·이메일·IP·UUID·JWT·해시 엔티티 추출",
        "text-clean" => "ANSI 색상 코드·비가시 문자 제거 및 개인정보·비밀 키 마스킹",
        "sql-format" => "표준·PostgreSQL·MySQL 방언에 맞춰 SQL 문 정렬",
        "xml-format" => "엄격한 XML 및 SVG 문서 정렬·압축",
        "markdown-html" => "Markdown을 HTML로 렌더링하고 목차 (TOC) 또는 순수 텍스트 추출",
        "html-to-markdown" => "HTML 문서나 조각을 깔끔한 GFM Markdown으로 변환",
        "code-format" => "HTML·CSS·JavaScript·GraphQL 코드 오프라인 정렬·압축",
        "docker-compose" => "docker run 명령과 docker-compose.yml 설정 간 양방향 변환",
        "color-convert" => "HEX·RGB·HSL 변환 및 WCAG 2.1 명암비 검사",
        "number-base" => "2진·8진·10진·16진수 실시간 상호 변환",
        "chmod-calc" => "Unix 8진수·기호 권한 변환 및 rwx 권한 매트릭스 계산",
        "math-bitwise" => "수식·비트 연산·IEEE-754·저장 용량·온도·CSS 단위·날짜 차이 계산",
        "cheatsheet" => "Git·Docker·Kubernetes·HTTP·Regex·SQL·Linux 오프라인 치트시트",
        "timestamp" => "Unix 타임스탬프와 ISO-8601 / RFC-2822 날짜 상호 변환",
        "cron-explain" => "Unix / Quartz Cron 표현식 분석 및 다음 실행 시간 예측",
        "id-gen" => "UUID v4/v7·ULID·NanoID·KSUID·Snowflake·ObjectID 일괄 생성",
        "id-inspect" => "UUID/ULID/Snowflake 타임스탬프 해석 및 Luhn·IBAN 검증",
        "password-gen" => "강력한 비밀번호·토큰·BIP-39 니모닉 생성 및 강도 감사",
        "qr-generate" => "Unicode, SVG, PNG Data URI 형식으로 QR 코드 생성 (Wi-Fi 지원)",
        "qr-decode" => "PNG/JPEG/WebP 이미지, Data URI, SVG, Unicode QR을 오프라인 디코딩",
        "barcode-gen" => "Code128 및 EAN-13 바코드를 SVG·Data URI·HTML로 생성",
        "svg-placeholder" => "크기·색상을 지정해 오프라인 SVG 플레이스홀더 이미지 생성",
        "image-inspect" => "이미지 메타데이터 분석, EXIF 제거 및 PNG/JPEG/WebP 변환",
        "lorem-gen" => "더미 문단·문장·단어 및 Mock 사용자 JSON 테스트 데이터 생성",
        "json-repair" => "손상된 JSON, JSON5, Python 딕셔너리, LLM 출력의 주석·단일 따옴표·후행 쉼표 자동 복구",
        "json-flatten" => "중첩 JSON을 점 표기 키로 평탄화·복원하고 키별 페이로드 크기 비중 분석",
        "json-patch-apply" => "JSON 문서에 RFC 6902 JSON Patch 또는 RFC 7396 Merge Patch 적용",
        "json-path" => "JSONPath 표현식($.., [*], 슬라이스, 필터)으로 노드 조회 또는 전체 경로 나열",
        "php-serialize" => "PHP serialize() 문자열·PHP 배열 리터럴과 JSON 간 양방향 변환",
        "i18n-convert" => "Android strings.xml, iOS Localizable.strings, GNU Gettext .po, JSON 상호 변환",
        "oauth-pkce" => "OAuth 2.0 PKCE code_verifier, S256 challenge 및 인가 URL 오프라인 생성·검증",
        "secret-scan" => "텍스트나 로그에서 AWS/GitHub/Stripe/JWT/개인키 등 민감 정보를 탐지하고 마스킹",
        "saml-decode" => "SAML 2.0 요청·응답(URL+Base64+Deflate) 자동 디코딩, XML 포맷 및 클레임 추출",
        "asn1-decode" => "PEM/Base64/Hex/바이너리의 ASN.1 BER/DER TLV 구조와 X.509 OID 재귀 파싱",
        "ssh-key" => "OpenSSH 공개키·known_hosts 검사, SHA-256/MD5 지문, Randomart 및 RFC 4716 변환",
        "byte-codec" => "Protobuf Varint/ZigZag, Base45, Rust/C/Python 바이트 배열 및 Data URI 인코딩·디코딩",
        "email-inspect" => "원본 .eml 헤더(RFC 2047 제목 디코딩 포함)·본문 파싱 또는 이메일 주소 정규화",
        "cookie-parse" => "HTTP Cookie 및 Set-Cookie 헤더 파싱, 보안 속성 감사 및 쿠키 헤더 생성",
        "har-sanitize" => "HAR 캡처에서 인증 토큰·쿠키·비밀번호 자동 제거 또는 느린 요청·상태 코드 분석",
        "db-conn-str" => "PostgreSQL, MySQL, Redis, MongoDB, SQLite 데이터베이스 연결 문자열 파싱·생성",
        "dns-records" => "SPF/DMARC/DKIM/CAA 레코드 파싱, IPv4/IPv6 PTR 역방향 이름 및 DMARC 정책 생성",
        "url-build" => "키=값 목록 또는 JSON에서 URL 쿼리 파라미터를 안전하게 조합·인코딩(정렬·빈값 제외)",
        "ip-subnet-split" => "IPv4/IPv6 CIDR 서브넷 분할, CIDR 대역 중첩 검사 및 IP 포함 여부 확인",
        "glob-test" => "파일 경로 목록에 .gitignore / Glob 패턴(*, **, ?, {a,b}, !제외) 일괄 매칭 테스트",
        "log-parse" => "Nginx/Apache, Logfmt, NDJSON 로그 파싱 및 상태 코드·상위 경로·응답 통계 요약",
        "text-similarity" => "두 텍스트의 Levenshtein 편집 거리, Dice 계수, 단어 Jaccard 및 코사인 유사도 계산",
        "cjk-text" => "CJK-영문 자동 띄어쓰기, 전각/반각 변환, 위안화 대문자 표기, 간체↔번체 변환 및 문자 통계",
        "llm-token" => "다국어·코드 혼합 텍스트의 LLM 토큰 수 추정 및 겹침 포함 청크 분할",
        "sql-bind" => "MyBatis 로그나 JSON 파라미터를 SQL 플레이스홀더(?, $1, :param)에 바인딩 및 포맷",
        "semver-tool" => "SemVer 2.0.0 파싱, 버전 증가 계산, 정렬 및 npm/Cargo 범위(^, ~, >=) 매칭 검사",
        "svg-jsx" => "HTML/SVG를 React JSX/TSX 컴포넌트로 변환, SVG 압축 최적화 또는 CSS Data URI 생성",
        "env-diff" => "두 .env 파일을 비교하여 누락·추가·빈 값·변경 키를 표시하고 민감 값 자동 마스킹",
        "timezone-convert" => "IANA 시간대 DB와 서머타임 규칙으로 타임스탬프를 오프라인 변환 및 세계 시계 표시",
        "duration-sla" => "ISO-8601/사람 친화적 기간 변환, SRE SLA 다운타임 예산 및 전송 대역폭 ETA 계산",
        "ical-tool" => ".ics 캘린더 파일 파싱, RFC 5545 RRULE 반복 일정 전개 또는 표준 .ics 이벤트 생성",
        "ascii-tree" => "파일 경로 목록·들여쓰기 개요로 Unicode/ASCII 트리 생성 또는 박스 테두리 표 렌더링",
        "gitignore-gen" => "주요 언어·IDE·OS 템플릿을 조합해 중복 없는 .gitignore / .dockerignore 오프라인 생성",
        "meta-tags" => "간단한 키-값 또는 JSON으로 SEO Meta, Open Graph, Twitter 카드, JSON-LD, robots.txt 생성",
        _ => return None,
    })
}

fn option_label_zh_cn(key: &str, fallback: &str) -> Option<&'static str> {
    Some(match (key, fallback) {
        ("aad", _) => "附加认证数据 (AAD)",
        ("algorithm", "Diff Algorithm") => "对比算法",
        ("algorithm", "Expected Algorithm") => "校验算法",
        ("algorithm", "HMAC Digest") => "摘要算法",
        ("algorithm", _) => "算法",
        ("align", _) => "对齐方式",
        ("bcrypt_cost", _) => "Bcrypt 强度",
        ("bech32_hrp", _) => "Bech32 前缀",
        ("bg_color", _) => "背景色",
        ("bullet", _) => "列表符号",
        ("case_insensitive", _) => "忽略大小写 (i)",
        ("check_format", _) => "校验格式字段",
        ("cipher", _) => "加密算法",
        ("comment", _) => "SSH 注释",
        ("compact", _) => "紧凑输出",
        ("context_lines", _) => "上下文行数",
        ("count", "Upcoming Runs") => "预览次数",
        ("count", _) => "数量",
        ("data_uri", _) => "输出 Data URI",
        ("decode_output", _) => "解码输出",
        ("dedupe", _) => "去重",
        ("dialect", _) => "SQL 方言",
        ("digits", _) => "位数",
        ("direction", _) => "转换方向",
        ("ec_level", _) => "纠错级别",
        ("encode_non_ascii", _) => "编码非 ASCII",
        ("encoding", "Binary Representation") => "二进制编码",
        ("encoding", "Envelope Encoding") => "密文编码",
        ("encoding", "Input Encoding") => "输入编码",
        ("encoding", "Output Encoding") => "输出编码",
        ("encoding", _) => "编码",
        ("escape_ascii", _) => "转义全部字符",
        ("exclude_ambiguous", _) => "排除易混淆字符",
        ("expires_in_secs", _) => "有效期(秒)",
        ("fg_color", _) => "前景色",
        ("filter", _) => "jq 表达式",
        ("format", "Binary Format") => "二进制协议",
        ("format", "Stream Format") => "压缩格式",
        ("format", _) => "输出格式",
        ("from", _) => "源格式",
        ("from_base", _) => "输入进制",
        ("height", "Bar Height (px)") => "条码高度(px)",
        ("height", _) => "高度(px)",
        ("hmac_key", _) => "HMAC 密钥(可选)",
        ("ignore_array_order", _) => "忽略数组顺序",
        ("ignore_case", _) => "忽略大小写",
        ("ignore_empty", _) => "忽略空行",
        ("ignore_whitespace", _) => "忽略行尾空白",
        ("indent", _) => "缩进空格",
        ("info", _) => "HKDF 上下文信息",
        ("input_split", _) => "输入分隔",
        ("iterations", _) => "迭代次数/成本",
        ("key", "XOR Key") => "XOR 密钥",
        ("key", _) => "密钥 / 口令",
        ("key_length", _) => "派生字节数",
        ("kid", _) => "密钥 ID (kid)",
        ("kind", _) => "ID 类型",
        ("language", _) => "语言",
        ("length", _) => "长度",
        ("level", _) => "压缩级别",
        ("mask_secrets", _) => "敏感值脱敏",
        ("max_height", _) => "最大高度(0=保持)",
        ("max_matches", _) => "最大匹配数",
        ("max_output_mib", _) => "最大输出(MiB)",
        ("max_width", _) => "最大宽度(0=保持)",
        ("mime_type", _) => "MIME 类型",
        ("minify", _) => "压缩",
        ("mode", "Direction") => "方向",
        ("mode", "Lookup Mode") => "查询模式",
        ("mode", "Operation") => "操作",
        ("mode", _) => "模式",
        ("msg_id", _) => "消息 ID",
        ("multi_line", _) => "多行模式 (m)",
        ("no_pad", _) => "省略填充 =",
        ("number_lines", _) => "添加行号",
        ("operation", _) => "集合运算",
        ("output", _) => "输出格式",
        ("output_format", _) => "输出格式",
        ("padding", _) => "填充字符",
        ("pattern", _) => "正则表达式",
        ("period", _) => "周期(秒)",
        ("prefix", _) => "前缀",
        ("preset", _) => "输出预设",
        ("provider", _) => "服务商协议",
        ("quote", _) => "引号包裹",
        ("remove_empty", _) => "移除空行",
        ("render", _) => "渲染格式",
        ("replace_mode", _) => "替换模式",
        ("replace_with", _) => "替换为",
        ("reverse", _) => "倒序",
        ("root_name", _) => "根类型名",
        ("salt", _) => "盐值 (Salt)",
        ("secret", "Webhook Secret") => "Webhook 密钥",
        ("secret", _) => "密钥 / PEM 私钥或公钥",
        ("security_audit", _) => "安全头审计",
        ("separator", "Byte Separator") => "字节分隔符",
        ("separator", _) => "分隔符",
        ("shift", _) => "凯撒偏移",
        ("show_label", _) => "显示文字标签",
        ("signature_header", _) => "待校验签名头",
        ("snowflake_epoch", _) => "雪花纪元",
        ("sort", _) => "排序",
        ("sort_keys", _) => "键名排序",
        ("style", _) => "转义语法",
        ("suffix", _) => "后缀",
        ("symbology", _) => "条码制式",
        ("symbols", _) => "包含符号",
        ("syntax", _) => "目标语法",
        ("target", "Entity Type") => "实体类型",
        ("target", _) => "目标输出",
        ("timestamp", _) => "时间戳(0=当前)",
        ("to", "Target Case") => "目标风格",
        ("to", _) => "目标格式",
        ("topic", _) => "主题",
        ("trim", _) => "去除空白",
        ("tz_offset_hours", _) => "时区偏移(时)",
        ("tz_offset_minutes", _) => "时区偏移(分)",
        ("unique", _) => "去重",
        ("uppercase", "Uppercase Keywords") => "关键字大写",
        ("uppercase", _) => "大写",
        ("url_safe", _) => "URL 安全字符",
        ("verify_against", _) => "待校验哈希/密码",
        ("width", "Hexdump Width") => "每行字节数",
        ("width", _) => "宽度(px)",
        ("wifi_auth", _) => "Wi-Fi 加密",
        ("wifi_ssid", _) => "Wi-Fi 名称(可选)",
        ("auth_url", _) => "授权端点 URL",
        ("base_url", _) => "基础 URL",
        ("challenge", _) => "期望 Challenge",
        ("client_id", _) => "客户端 ID",
        ("compare_with", _) => "对比颜色 (WCAG)",
        ("component_name", _) => "组件名称",
        ("delimiter", _) => "路径分隔符",
        ("drop_empty", _) => "忽略空值参数",
        ("expression", _) => "JSONPath 表达式",
        ("file_type", _) => "文件类型",
        ("flatten_arrays", _) => "展开数组索引",
        ("format_sql", _) => "格式化输出 SQL",
        ("include_paths", _) => "返回匹配路径",
        ("mask_password", _) => "隐藏密码",
        ("max_tokens", _) => "单块 Token 上限",
        ("new_prefix", _) => "目标前缀长度",
        ("occurrences", _) => "展开次数",
        ("only_matched", _) => "仅显示匹配项",
        ("overlap", _) => "分块重叠 Token",
        ("parent_cidr", _) => "父网段 CIDR",
        ("range", _) => "版本范围表达式",
        ("redirect_uri", _) => "回调 Redirect URI",
        ("scope", _) => "权限 Scope",
        ("source_tz", _) => "输入源时区",
        ("stacks", _) => "技术栈模板",
        ("start_date", _) => "起始日期",
        ("strip_bodies", _) => "清空响应正文",
        ("table_name", _) => "SQL 目标表名",
        ("target_zones", _) => "目标时区列表",
        ("transpose", _) => "行列转置",
        _ => return None,
    })
}

fn option_label_zh_tw(key: &str, _fallback: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "附加驗證資料 (AAD)",
        "algorithm" => "演算法",
        "align" => "對齊方式",
        "bcrypt_cost" => "Bcrypt 強度",
        "bech32_hrp" => "Bech32 前綴",
        "bg_color" => "背景色",
        "bullet" => "清單符號",
        "case_insensitive" => "忽略大小寫 (i)",
        "check_format" => "驗證格式欄位",
        "cipher" => "加密演算法",
        "comment" => "SSH 註解",
        "compact" => "緊湊輸出",
        "context_lines" => "上下文行數",
        "count" => "數量",
        "data_uri" => "輸出 Data URI",
        "decode_output" => "解碼輸出",
        "dedupe" | "unique" => "去重",
        "dialect" => "SQL 方言",
        "digits" => "位數",
        "direction" => "轉換方向",
        "ec_level" => "糾錯等級",
        "encode_non_ascii" => "編碼非 ASCII",
        "encoding" => "編碼",
        "escape_ascii" => "跳脫全部字元",
        "exclude_ambiguous" => "排除易混淆字元",
        "expires_in_secs" => "有效期限(秒)",
        "fg_color" => "前景色",
        "filter" => "jq 運算式",
        "format" | "output" | "output_format" => "輸出格式",
        "from" => "來源格式",
        "from_base" => "輸入進位",
        "height" => "高度(px)",
        "hmac_key" => "HMAC 金鑰(選填)",
        "ignore_array_order" => "忽略陣列順序",
        "ignore_case" => "忽略大小寫",
        "ignore_empty" => "忽略空行",
        "ignore_whitespace" => "忽略行尾空白",
        "indent" => "縮排空格",
        "info" => "HKDF 上下文資訊",
        "input_split" => "輸入分隔",
        "iterations" => "迭代次數/成本",
        "key" => "金鑰 / 密碼",
        "key_length" => "衍生位元組數",
        "kid" => "金鑰 ID (kid)",
        "kind" => "ID 類型",
        "language" => "語言",
        "length" => "長度",
        "level" => "壓縮層級",
        "mask_secrets" => "敏感值脫敏",
        "max_height" => "最大高度(0=保持)",
        "max_matches" => "最大符合數",
        "max_output_mib" => "最大輸出(MiB)",
        "max_width" => "最大寬度(0=保持)",
        "mime_type" => "MIME 類型",
        "minify" => "壓縮",
        "mode" => "模式",
        "msg_id" => "訊息 ID",
        "multi_line" => "多行模式 (m)",
        "no_pad" => "省略填充 =",
        "number_lines" => "加入行號",
        "operation" => "集合運算",
        "padding" => "填充字元",
        "pattern" => "正規表示式",
        "period" => "週期(秒)",
        "prefix" => "前綴",
        "preset" => "輸出預設",
        "provider" => "服務商協議",
        "quote" => "引號包裹",
        "remove_empty" => "移除空行",
        "render" => "渲染格式",
        "replace_mode" => "取代模式",
        "replace_with" => "取代為",
        "reverse" => "反轉",
        "root_name" => "根型別名稱",
        "salt" => "鹽值 (Salt)",
        "secret" => "金鑰 / PEM",
        "security_audit" => "安全標頭稽核",
        "separator" => "分隔符",
        "shift" => "凱撒位移",
        "show_label" => "顯示文字標籤",
        "signature_header" => "待驗證簽章標頭",
        "snowflake_epoch" => "雪花紀元",
        "sort" => "排序",
        "sort_keys" => "鍵名排序",
        "style" => "跳脫語法",
        "suffix" => "後綴",
        "symbology" => "條碼制式",
        "symbols" => "包含符號",
        "syntax" => "目標語法",
        "target" => "目標輸出",
        "timestamp" => "時間戳(0=目前)",
        "to" => "目標格式",
        "topic" => "主題",
        "trim" => "去除空白",
        "tz_offset_hours" => "時區偏移(時)",
        "tz_offset_minutes" => "時區偏移(分)",
        "uppercase" => "大寫",
        "url_safe" => "URL 安全字元",
        "verify_against" => "待驗證雜湊/密碼",
        "width" => "寬度(px)",
        "wifi_auth" => "Wi-Fi 加密",
        "wifi_ssid" => "Wi-Fi 名稱(選填)",
        "auth_url" => "授權端點 URL",
        "base_url" => "基礎 URL",
        "challenge" => "預期 Challenge",
        "client_id" => "用戶端 ID",
        "compare_with" => "對比顏色 (WCAG)",
        "component_name" => "元件名稱",
        "delimiter" => "路徑分隔符",
        "drop_empty" => "忽略空值參數",
        "expression" => "JSONPath 表達式",
        "file_type" => "檔案類型",
        "flatten_arrays" => "展開陣列索引",
        "format_sql" => "格式化輸出 SQL",
        "include_paths" => "傳回比對路徑",
        "mask_password" => "隱藏密碼",
        "max_tokens" => "單塊 Token 上限",
        "new_prefix" => "目標前綴長度",
        "occurrences" => "展開次數",
        "only_matched" => "僅顯示符合項",
        "overlap" => "分塊重疊 Token",
        "parent_cidr" => "父網段 CIDR",
        "range" => "版本範圍表達式",
        "redirect_uri" => "回呼 Redirect URI",
        "scope" => "權限 Scope",
        "source_tz" => "輸入來源時區",
        "stacks" => "技術堆疊範本",
        "start_date" => "起始日期",
        "strip_bodies" => "清空回應內文",
        "table_name" => "SQL 目標資料表",
        "target_zones" => "目標時區清單",
        "transpose" => "行列轉置",
        _ => return None,
    })
}

fn option_label_ja(key: &str, _fallback: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "追加認証データ (AAD)",
        "algorithm" => "アルゴリズム",
        "align" => "揃え",
        "bcrypt_cost" => "Bcrypt コスト",
        "bech32_hrp" => "Bech32 接頭辞",
        "bg_color" => "背景色",
        "bullet" => "箇条書き記号",
        "case_insensitive" => "大文字小文字無視 (i)",
        "check_format" => "format 検証",
        "cipher" => "暗号方式",
        "comment" => "SSH コメント",
        "compact" => "コンパクト",
        "context_lines" => "コンテキスト行数",
        "count" => "件数",
        "data_uri" => "Data URI 出力",
        "decode_output" => "復号出力",
        "dedupe" | "unique" => "重複削除",
        "dialect" => "SQL 方言",
        "digits" => "桁数",
        "direction" => "変換方向",
        "ec_level" => "誤り訂正",
        "encode_non_ascii" => "非 ASCII エンコード",
        "encoding" => "エンコード",
        "escape_ascii" => "全文字エスケープ",
        "exclude_ambiguous" => "紛らわしい文字を除外",
        "expires_in_secs" => "有効期限(秒)",
        "fg_color" => "前景色",
        "filter" => "jq 式",
        "format" | "output" | "output_format" => "出力形式",
        "from" => "入力形式",
        "from_base" => "入力基数",
        "height" => "高さ(px)",
        "hmac_key" => "HMAC 鍵(任意)",
        "ignore_array_order" => "配列順序を無視",
        "ignore_case" => "大文字小文字無視",
        "ignore_empty" => "空行を無視",
        "ignore_whitespace" => "末尾空白を無視",
        "indent" => "インデント",
        "info" => "HKDF コンテキスト情報",
        "input_split" => "入力分割",
        "iterations" => "反復回数",
        "key" => "鍵 / パスフレーズ",
        "key_length" => "導出バイト数",
        "kid" => "鍵 ID (kid)",
        "kind" => "ID 種別",
        "language" => "言語",
        "length" => "長さ",
        "level" => "圧縮レベル",
        "mask_secrets" => "機密値マスク",
        "max_height" => "最大高さ(0=維持)",
        "max_matches" => "最大一致数",
        "max_output_mib" => "最大出力(MiB)",
        "max_width" => "最大幅(0=維持)",
        "mime_type" => "MIME タイプ",
        "minify" => "圧縮",
        "mode" => "モード",
        "msg_id" => "メッセージ ID",
        "multi_line" => "複数行 (m)",
        "no_pad" => "パディング省略 =",
        "number_lines" => "行番号付与",
        "operation" => "集合演算",
        "padding" => "パディング",
        "pattern" => "正規表現",
        "period" => "周期(秒)",
        "prefix" => "接頭辞",
        "preset" => "プリセット",
        "provider" => "プロバイダー",
        "quote" => "引用符",
        "remove_empty" => "空行削除",
        "render" => "描画形式",
        "replace_mode" => "置換モード",
        "replace_with" => "置換文字列",
        "reverse" => "逆順",
        "root_name" => "ルート型名",
        "salt" => "ソルト (Salt)",
        "secret" => "シークレット / 鍵",
        "security_audit" => "セキュリティ監査",
        "separator" => "区切り文字",
        "shift" => "シフト量",
        "show_label" => "ラベル表示",
        "signature_header" => "検証署名ヘッダ",
        "snowflake_epoch" => "エポック",
        "sort" => "ソート",
        "sort_keys" => "キー並び替え",
        "style" => "構文",
        "suffix" => "接尾辞",
        "symbology" => "バーコード規格",
        "symbols" => "記号を含む",
        "syntax" => "対象構文",
        "target" => "出力対象",
        "timestamp" => "タイムスタンプ(0=現在)",
        "to" => "出力形式",
        "topic" => "トピック",
        "trim" => "空白除去",
        "tz_offset_hours" => "時差(時間)",
        "tz_offset_minutes" => "時差(分)",
        "uppercase" => "大文字",
        "url_safe" => "URL セーフ",
        "verify_against" => "検証対象ハッシュ",
        "width" => "幅(px)",
        "wifi_auth" => "Wi-Fi 暗号化",
        "wifi_ssid" => "Wi-Fi SSID(任意)",
        "auth_url" => "認可エンドポイント URL",
        "base_url" => "ベース URL",
        "challenge" => "検証用 Challenge",
        "client_id" => "クライアント ID",
        "compare_with" => "比較色 (WCAG)",
        "component_name" => "コンポーネント名",
        "delimiter" => "区切り文字",
        "drop_empty" => "空パラメータ除外",
        "expression" => "JSONPath 式",
        "file_type" => "ファイル種別",
        "flatten_arrays" => "配列もフラット化",
        "format_sql" => "出力 SQL を整形",
        "include_paths" => "一致パスを含める",
        "mask_password" => "パスワードをマスク",
        "max_tokens" => "最大トークン/チャンク",
        "new_prefix" => "分割後プレフィックス長",
        "occurrences" => "展開回数",
        "only_matched" => "一致行のみ表示",
        "overlap" => "オーバーラップ",
        "parent_cidr" => "親 CIDR",
        "range" => "バージョン範囲",
        "redirect_uri" => "リダイレクト URI",
        "scope" => "スコープ",
        "source_tz" => "入力タイムゾーン",
        "stacks" => "テンプレート一覧",
        "start_date" => "開始日",
        "strip_bodies" => "ボディを削除",
        "table_name" => "SQL テーブル名",
        "target_zones" => "対象タイムゾーン",
        "transpose" => "行列転置",
        _ => return None,
    })
}

fn option_label_ko(key: &str, _fallback: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "추가 인증 데이터 (AAD)",
        "algorithm" => "알고리즘",
        "align" => "정렬",
        "bcrypt_cost" => "Bcrypt 비용",
        "bech32_hrp" => "Bech32 접두사",
        "bg_color" => "배경색",
        "bullet" => "목록 기호",
        "case_insensitive" => "대소문자 무시 (i)",
        "check_format" => "형식 검증",
        "cipher" => "암호화 방식",
        "comment" => "SSH 주석",
        "compact" => "간결 출력",
        "context_lines" => "컨텍스트 줄 수",
        "count" => "개수",
        "data_uri" => "Data URI 출력",
        "decode_output" => "디코드 출력",
        "dedupe" | "unique" => "중복 제거",
        "dialect" => "SQL 방언",
        "digits" => "자릿수",
        "direction" => "변환 방향",
        "ec_level" => "오류 정정",
        "encode_non_ascii" => "비 ASCII 인코딩",
        "encoding" => "인코딩",
        "escape_ascii" => "전체 문자 이스케이프",
        "exclude_ambiguous" => "혼동 문자 제외",
        "expires_in_secs" => "만료 시간(초)",
        "fg_color" => "전경색",
        "filter" => "jq 표현식",
        "format" | "output" | "output_format" => "출력 형식",
        "from" => "입력 형식",
        "from_base" => "입력 진법",
        "height" => "높이(px)",
        "hmac_key" => "HMAC 키(선택)",
        "ignore_array_order" => "배열 순서 무시",
        "ignore_case" => "대소문자 무시",
        "ignore_empty" => "빈 줄 무시",
        "ignore_whitespace" => "끝 공백 무시",
        "indent" => "들여쓰기",
        "info" => "HKDF 컨텍스트 정보",
        "input_split" => "입력 분할",
        "iterations" => "반복 횟수",
        "key" => "키 / 암호문구",
        "key_length" => "유도 바이트",
        "kid" => "키 ID (kid)",
        "kind" => "ID 유형",
        "language" => "언어",
        "length" => "길이",
        "level" => "압축 수준",
        "mask_secrets" => "민감 값 마스킹",
        "max_height" => "최대 높이(0=유지)",
        "max_matches" => "최대 일치 수",
        "max_output_mib" => "최대 출력(MiB)",
        "max_width" => "최대 너비(0=유지)",
        "mime_type" => "MIME 유형",
        "minify" => "압축",
        "mode" => "모드",
        "msg_id" => "메시지 ID",
        "multi_line" => "다중 줄 (m)",
        "no_pad" => "패딩 생략 =",
        "number_lines" => "줄 번호 추가",
        "operation" => "집합 연산",
        "padding" => "패딩 문자",
        "pattern" => "정규식 패턴",
        "period" => "주기(초)",
        "prefix" => "접두사",
        "preset" => "출력 프리셋",
        "provider" => "공급자",
        "quote" => "따옴표",
        "remove_empty" => "빈 줄 제거",
        "render" => "렌더 형식",
        "replace_mode" => "치환 모드",
        "replace_with" => "치환 문자열",
        "reverse" => "역순",
        "root_name" => "루트 타입명",
        "salt" => "솔트 (Salt)",
        "secret" => "시크릿 / 키",
        "security_audit" => "보안 헤더 감사",
        "separator" => "구분자",
        "shift" => "시프트",
        "show_label" => "라벨 표시",
        "signature_header" => "서명 헤더 검증",
        "snowflake_epoch" => "에포크",
        "sort" => "정렬",
        "sort_keys" => "키 정렬",
        "style" => "구문",
        "suffix" => "접미사",
        "symbology" => "바코드 규격",
        "symbols" => "특수문자 포함",
        "syntax" => "대상 구문",
        "target" => "출력 대상",
        "timestamp" => "타임스탬프(0=현재)",
        "to" => "출력 형식",
        "topic" => "주제",
        "trim" => "공백 제거",
        "tz_offset_hours" => "시차(시간)",
        "tz_offset_minutes" => "시차(분)",
        "uppercase" => "대문자",
        "url_safe" => "URL 안전",
        "verify_against" => "검증 대상 해시",
        "width" => "너비(px)",
        "wifi_auth" => "Wi-Fi 암호화",
        "wifi_ssid" => "Wi-Fi SSID(선택)",
        "auth_url" => "인가 엔드포인트 URL",
        "base_url" => "기본 URL",
        "challenge" => "기대 Challenge",
        "client_id" => "클라이언트 ID",
        "compare_with" => "대비 색상 (WCAG)",
        "component_name" => "컴포넌트 이름",
        "delimiter" => "키 구분자",
        "drop_empty" => "빈 파라미터 제외",
        "expression" => "JSONPath 표현식",
        "file_type" => "파일 유형",
        "flatten_arrays" => "배열 인덱스 평탄화",
        "format_sql" => "출력 SQL 포맷",
        "include_paths" => "일치 경로 포함",
        "mask_password" => "비밀번호 마스킹",
        "max_tokens" => "청크 최대 토큰",
        "new_prefix" => "대상 프리픽스 길이",
        "occurrences" => "반복 횟수",
        "only_matched" => "일치 항목만 표시",
        "overlap" => "청크 겹침 토큰",
        "parent_cidr" => "상위 CIDR",
        "range" => "버전 범위",
        "redirect_uri" => "리다이렉트 URI",
        "scope" => "권한 스코프",
        "source_tz" => "입력 시간대",
        "stacks" => "기술 스택 템플릿",
        "start_date" => "시작 날짜",
        "strip_bodies" => "본문 내용 제거",
        "table_name" => "SQL 테이블 이름",
        "target_zones" => "대상 시간대 목록",
        "transpose" => "행/열 전치",
        _ => return None,
    })
}

fn option_choice_zh_cn(choice: &str) -> Option<&'static str> {
    Some(match choice {
        "auto" => "自动",
        "all" => "全部",
        "none" => "无",
        "custom" => "自定义",
        "encode" => "编码",
        "decode" => "解码",
        "encrypt" => "加密",
        "decrypt" => "解密",
        "escape" => "转义",
        "unescape" => "反转义",
        "sign" => "生成签名",
        "verify" => "校验签名",
        "hash" => "生成哈希",
        "identify" => "识别算法",
        "inspect" => "元信息",
        "pretty" => "美化",
        "minify" => "压缩",
        "report" => "可读报告",
        "summary" => "摘要统计",
        "list" => "列表",
        "counts" => "频次统计",
        "text" => "纯文本",
        "plain-text" => "纯文本",
        "lines" => "按行",
        "comma" => "逗号",
        "whitespace" => "空白符",
        "space" => "空格",
        "newline" => "换行",
        "asc" => "升序",
        "desc" => "降序",
        "numeric" => "按数值",
        "length" => "按长度",
        "left" => "左对齐",
        "center" => "居中",
        "right" => "右对齐",
        "intersection" => "交集",
        "union" => "并集",
        "left-only" => "仅左侧",
        "right-only" => "仅右侧",
        "symmetric-diff" => "对称差集",
        "sql-in" => "SQL IN 字符串",
        "sql-in-numeric" => "SQL IN 数值",
        "json-array" => "JSON 数组",
        "yaml-list" => "YAML 列表",
        "rust-vec" => "Rust Vec",
        "python-list" => "Python 列表",
        "go-slice" => "Go 切片",
        "json-patch" => "RFC 6902 补丁",
        "json-to-binary" => "JSON → 二进制",
        "binary-to-json" => "二进制 → JSON",
        "run-to-compose" => "docker run → Compose",
        "compose-to-run" => "Compose → docker run",
        "pem-to-jwk" => "PEM → JWK",
        "pem-to-jwks" => "PEM → JWKS",
        "jwk-to-pem" => "JWK → PEM",
        "inspect-pem" => "解析 PEM / CSR",
        "bundle" => "完整密钥包",
        "public-only" => "仅公钥",
        "unicode" => "Unicode 字符块",
        "png-data-uri" => "PNG 图片",
        "svg-data-uri" => "SVG Data URI",
        "data-uri" => "Data URI",
        "html-img" => "HTML <img>",
        "nopass" => "无密码",
        "toc" => "目录 TOC",
        "audit" => "强度审计",
        "password" => "随机密码",
        "bip39-12" => "12 词助记词 (EN)",
        "bip39-24" => "24 词助记词 (EN)",
        "bip39-zh-12" => "12 词中文助记词",
        "token-hex" => "Hex 令牌",
        "token-base64" => "Base64 令牌",
        "token-urlsafe" => "URL 安全令牌",
        "paragraphs" => "段落",
        "sentences" => "句子",
        "words" => "词汇",
        "mock-users-json" => "Mock 用户 JSON",
        "to-binary" => "文本 → 二进制",
        "from-binary" => "二进制 → 文本",
        "to-decimal" => "文本 → 十进制",
        "from-decimal" => "十进制 → 文本",
        "hexdump" => "经典 Hexdump",
        "swap-endian-16" => "16 位端序翻转",
        "swap-endian-32" => "32 位端序翻转",
        "swap-endian-64" => "64 位端序翻转",
        "caesar" => "凯撒密码",
        "caesar-bruteforce" => "凯撒全位移爆破",
        "xor-encrypt-hex" => "XOR 加密 (Hex)",
        "xor-decrypt-hex" => "XOR 解密 (Hex)",
        "morse-encode" => "摩斯电码编码",
        "morse-decode" => "摩斯电码解码",
        "nato-encode" => "NATO 字母编码",
        "nato-decode" => "NATO 字母解码",
        "punycode-encode" => "Punycode 编码",
        "punycode-decode" => "Punycode 解码",
        "qp-encode" => "QP 编码",
        "qp-decode" => "QP 解码",
        "mime-header-encode-b" => "MIME B 编码",
        "mime-header-encode-q" => "MIME Q 编码",
        "mime-header-decode" => "MIME 头解码",
        "defang" => "IOC 脱敏",
        "fang" => "IOC 还原",
        "unwrap-safelinks" => "SafeLinks 解包",
        "strip-trackers" => "去除追踪参数",
        "ipv4-convert" => "IPv4 转换",
        "ip-range-cidr" => "IP 段 → CIDR",
        "ipv6-ula" => "IPv6 ULA 生成",
        "mac-lookup" => "MAC 厂商查询",
        "mime-lookup" => "MIME 查询",
        "port-lookup" => "端口查询",
        "strip-ansi" => "清除 ANSI 颜色",
        "mask-pii" => "敏感信息脱敏",
        "remove-diacritics" => "去除变音符",
        "strip-invisible" => "清除零宽字符",
        "normalize-whitespace" => "规整空白符",
        "reverse-chars" => "字符反转",
        "reverse-words" => "单词反转",
        "reverse-lines" => "行序反转",
        "strip-to-png" => "去 EXIF → PNG",
        "strip-to-jpeg" => "去 EXIF → JPEG",
        "strip-to-webp" => "去 EXIF → WebP",
        "strip-to-gif" => "去 EXIF → GIF",
        "strip-to-bmp" => "去 EXIF → BMP",
        "expr" => "数学表达式",
        "bitwise" => "位运算",
        "storage" => "存储换算",
        "temperature" => "温度换算",
        "css-units" => "CSS 单位",
        "roman" => "罗马数字",
        "date-diff" => "日期差值",
        "generic" => "通用 SQL",
        "shell-export" => "Shell Export",
        "docker-args" => "Docker 参数",
        "email" => "邮箱",
        "domain" => "域名",
        "date" => "日期",
        "2" => "二进制 (Base 2)",
        "8" => "八进制 (Base 8)",
        "10" => "十进制 (Base 10)",
        "16" => "十六进制 (Base 16)",
        "unix" => "Unix 纪元 (1970)",
        "twitter" => "Twitter 纪元",
        "discord" => "Discord 纪元",
        "instagram" => "Instagram 纪元",
        "query" => "查询参数",
        "rust-serde" => "Rust Serde 结构体",
        "go-struct" => "Go 结构体",
        "python-pydantic" => "Python Pydantic 模型",
        "sql-ddl" => "SQL 建表语句",
        "json-schema" => "JSON Schema",
        "evaluate" => "执行查询",
        "list-paths" => "列出全部路径",
        "flatten" => "扁平化",
        "unflatten" => "还原嵌套",
        "size-analyze" => "体积占比分析",
        "rfc6902" => "RFC 6902 操作数组",
        "merge-patch" => "RFC 7396 合并补丁",
        "unserialize-to-json" => "PHP 序列化 → JSON",
        "json-to-serialize" => "JSON → PHP 序列化",
        "php-array-to-json" => "PHP 数组 → JSON",
        "json-to-php-array" => "JSON → PHP 数组",
        "android-xml" => "Android strings.xml",
        "ios-strings" => "iOS .strings",
        "po" => "Gettext .po",
        "tree" => "结构树",
        "rfc4716" => "RFC 4716 (SSH2)",
        "summary-and-xml" => "摘要 + XML",
        "xml-only" => "仅 XML",
        "generate" => "生成新凭证",
        "derive-from-input" => "从输入派生",
        "redact" => "脱敏替换",
        "varint-encode" => "编码 Varint / ZigZag",
        "varint-decode" => "解码 Varint / ZigZag",
        "base45-encode" => "Base45 编码",
        "base45-decode" => "Base45 解码",
        "to-rust-bytes" => "转 Rust 字节数组",
        "to-c-array" => "转 C 字节数组",
        "to-py-bytes" => "转 Python bytes",
        "bytes-to-text" => "字节数组 → 文本",
        "data-uri-inspect" => "解析 Data URI",
        "parse-eml" => "解析 .eml 邮件",
        "normalize-email" => "邮箱规范化",
        "parse-cookie" => "解析 Cookie 头",
        "parse-set-cookie" => "解析 Set-Cookie",
        "build-cookie" => "构建 Set-Cookie",
        "split" => "划分子网",
        "check-overlaps" => "检测网段重叠",
        "contains" => "归属检测",
        "sanitize" => "隐私脱敏",
        "analyze" => "性能分析",
        "parse" => "解析",
        "build" => "构建",
        "parse-record" => "解析 DNS 记录",
        "ip-to-ptr" => "IP → PTR 反向记录",
        "generate-dmarc" => "生成 DMARC",
        "json-rows" => "JSON 行数组",
        "pangu-spacing" => "盘古中英加空格",
        "to-halfwidth" => "转半角字符",
        "to-fullwidth" => "转全角字符",
        "rmb-uppercase" => "人民币大写",
        "sc-to-tc" => "简体 → 繁体",
        "tc-to-sc" => "繁体 → 简体",
        "script-stats" => "文字脚本统计",
        "estimate" => "估算 Token",
        "chunk" => "重叠分块",
        "to-jsx" => "转 React JSX",
        "to-react-component" => "转 TSX 组件",
        "svg-minify" => "压缩 SVG",
        "svg-to-css" => "转 CSS Data URI",
        "inspect-and-bump" => "解析与版本升级",
        "sort-asc" => "升序排列",
        "sort-desc" => "降序排列",
        "match-range" => "范围匹配",
        "merged-template" => "合并模板",
        "duration" => "时长换算",
        "sla-budget" => "SLA 停机预算",
        "bandwidth-eta" => "带宽传输耗时",
        "parse-ics" => "解析 .ics",
        "expand-rrule" => "展开 RRULE",
        "generate-ics" => "生成 .ics",
        "paths-to-tree" => "路径 → 目录树",
        "indent-to-tree" => "缩进 → 目录树",
        "ascii-table" => "框线字符表",
        "html-meta" => "HTML Meta / OG",
        "json-ld" => "Schema JSON-LD",
        "robots-txt" => "robots.txt",
        "sql-insert" => "SQL INSERT",
        _ => return None,
    })
}

fn option_choice_zh_tw(choice: &str) -> Option<&'static str> {
    Some(match choice {
        "auto" => "自動",
        "all" => "全部",
        "none" => "無",
        "custom" => "自訂",
        "encode" => "編碼",
        "decode" => "解碼",
        "encrypt" => "加密",
        "decrypt" => "解密",
        "escape" => "跳脫",
        "unescape" => "反跳脫",
        "sign" => "產生簽章",
        "verify" => "驗證簽章",
        "hash" => "產生雜湊",
        "identify" => "識別演算法",
        "inspect" => "中繼資訊",
        "pretty" => "美化",
        "minify" => "壓縮",
        "report" => "可讀報告",
        "summary" => "摘要統計",
        "list" => "清單",
        "counts" => "頻次統計",
        "text" => "純文字",
        "plain-text" => "純文字",
        "lines" => "依行",
        "comma" => "逗號",
        "whitespace" => "空白字元",
        "space" => "空格",
        "newline" => "換行",
        "asc" => "遞增",
        "desc" => "遞減",
        "numeric" => "依數值",
        "length" => "依長度",
        "left" => "靠左",
        "center" => "置中",
        "right" => "靠右",
        "intersection" => "交集",
        "union" => "聯集",
        "left-only" => "僅左側",
        "right-only" => "僅右側",
        "symmetric-diff" => "對稱差集",
        "sql-in" => "SQL IN 字串",
        "sql-in-numeric" => "SQL IN 數值",
        "json-array" => "JSON 陣列",
        "yaml-list" => "YAML 清單",
        "rust-vec" => "Rust Vec",
        "python-list" => "Python 清單",
        "go-slice" => "Go 切片",
        "json-patch" => "RFC 6902 補丁",
        "json-to-binary" => "JSON → 二進位",
        "binary-to-json" => "二進位 → JSON",
        "run-to-compose" => "docker run → Compose",
        "compose-to-run" => "Compose → docker run",
        "pem-to-jwk" => "PEM → JWK",
        "pem-to-jwks" => "PEM → JWKS",
        "jwk-to-pem" => "JWK → PEM",
        "inspect-pem" => "解析 PEM / CSR",
        "bundle" => "完整金鑰包",
        "public-only" => "僅公鑰",
        "unicode" => "Unicode 字元塊",
        "png-data-uri" => "PNG 圖片",
        "svg-data-uri" => "SVG Data URI",
        "data-uri" => "Data URI",
        "html-img" => "HTML <img>",
        "nopass" => "無密碼",
        "toc" => "目錄 TOC",
        "audit" => "強度稽核",
        "password" => "隨機密碼",
        "bip39-12" => "12 詞助記詞 (EN)",
        "bip39-24" => "24 詞助記詞 (EN)",
        "bip39-zh-12" => "12 詞中文助記詞",
        "token-hex" => "Hex 權杖",
        "token-base64" => "Base64 權杖",
        "token-urlsafe" => "URL 安全權杖",
        "paragraphs" => "段落",
        "sentences" => "句子",
        "words" => "詞彙",
        "mock-users-json" => "Mock 使用者 JSON",
        "to-binary" => "文字 → 二進位",
        "from-binary" => "二進位 → 文字",
        "to-decimal" => "文字 → 十進位",
        "from-decimal" => "十進位 → 文字",
        "hexdump" => "經典 Hexdump",
        "swap-endian-16" => "16 位元端序翻轉",
        "swap-endian-32" => "32 位元端序翻轉",
        "swap-endian-64" => "64 位元端序翻轉",
        "caesar" => "凱撒密碼",
        "caesar-bruteforce" => "凱撒全位移爆破",
        "xor-encrypt-hex" => "XOR 加密 (Hex)",
        "xor-decrypt-hex" => "XOR 解密 (Hex)",
        "morse-encode" => "摩斯電碼編碼",
        "morse-decode" => "摩斯電碼解碼",
        "nato-encode" => "NATO 字母編碼",
        "nato-decode" => "NATO 字母解碼",
        "punycode-encode" => "Punycode 編碼",
        "punycode-decode" => "Punycode 解碼",
        "qp-encode" => "QP 編碼",
        "qp-decode" => "QP 解碼",
        "mime-header-encode-b" => "MIME B 編碼",
        "mime-header-encode-q" => "MIME Q 編碼",
        "mime-header-decode" => "MIME 標頭解碼",
        "defang" => "IOC 去毒",
        "fang" => "IOC 還原",
        "unwrap-safelinks" => "SafeLinks 解包",
        "strip-trackers" => "移除追蹤參數",
        "ipv4-convert" => "IPv4 轉換",
        "ip-range-cidr" => "IP 區段 → CIDR",
        "ipv6-ula" => "IPv6 ULA 產生",
        "mac-lookup" => "MAC 廠商查詢",
        "mime-lookup" => "MIME 查詢",
        "port-lookup" => "連接埠查詢",
        "strip-ansi" => "清除 ANSI 色彩",
        "mask-pii" => "敏感資訊去識別化",
        "remove-diacritics" => "移除變音符號",
        "strip-invisible" => "清除零寬字元",
        "normalize-whitespace" => "正規化空白字元",
        "reverse-chars" => "字元反轉",
        "reverse-words" => "單字反轉",
        "reverse-lines" => "行序反轉",
        "strip-to-png" => "去 EXIF → PNG",
        "strip-to-jpeg" => "去 EXIF → JPEG",
        "strip-to-webp" => "去 EXIF → WebP",
        "strip-to-gif" => "去 EXIF → GIF",
        "strip-to-bmp" => "去 EXIF → BMP",
        "expr" => "數學運算式",
        "bitwise" => "位元運算",
        "storage" => "儲存換算",
        "temperature" => "溫度換算",
        "css-units" => "CSS 單位",
        "roman" => "羅馬數字",
        "date-diff" => "日期差值",
        "generic" => "通用 SQL",
        "shell-export" => "Shell Export",
        "docker-args" => "Docker 參數",
        "email" => "電子郵件",
        "domain" => "網域",
        "date" => "日期",
        "2" => "二進位 (Base 2)",
        "8" => "八進位 (Base 8)",
        "10" => "十進位 (Base 10)",
        "16" => "十六進位 (Base 16)",
        "unix" => "Unix 紀元 (1970)",
        "twitter" => "Twitter 紀元",
        "discord" => "Discord 紀元",
        "instagram" => "Instagram 紀元",
        "query" => "查詢參數",
        "rust-serde" => "Rust Serde 結構體",
        "go-struct" => "Go 結構體",
        "python-pydantic" => "Python Pydantic 模型",
        "sql-ddl" => "SQL 建表語句",
        "json-schema" => "JSON Schema",
        "evaluate" => "執行查詢",
        "list-paths" => "列出全部路徑",
        "flatten" => "扁平化",
        "unflatten" => "還原巢狀",
        "size-analyze" => "體積佔比分析",
        "rfc6902" => "RFC 6902 操作陣列",
        "merge-patch" => "RFC 7396 合併補丁",
        "unserialize-to-json" => "PHP 序列化 → JSON",
        "json-to-serialize" => "JSON → PHP 序列化",
        "php-array-to-json" => "PHP 陣列 → JSON",
        "json-to-php-array" => "JSON → PHP 陣列",
        "android-xml" => "Android strings.xml",
        "ios-strings" => "iOS .strings",
        "po" => "Gettext .po",
        "tree" => "結構樹",
        "rfc4716" => "RFC 4716 (SSH2)",
        "summary-and-xml" => "摘要 + XML",
        "xml-only" => "僅 XML",
        "generate" => "產生新憑證",
        "derive-from-input" => "從輸入衍生",
        "redact" => "遮蔽替換",
        "varint-encode" => "編碼 Varint / ZigZag",
        "varint-decode" => "解碼 Varint / ZigZag",
        "base45-encode" => "Base45 編碼",
        "base45-decode" => "Base45 解碼",
        "to-rust-bytes" => "轉 Rust 位元組陣列",
        "to-c-array" => "轉 C 位元組陣列",
        "to-py-bytes" => "轉 Python bytes",
        "bytes-to-text" => "位元組陣列 → 文字",
        "data-uri-inspect" => "解析 Data URI",
        "parse-eml" => "解析 .eml 郵件",
        "normalize-email" => "信箱正規化",
        "parse-cookie" => "解析 Cookie 標頭",
        "parse-set-cookie" => "解析 Set-Cookie",
        "build-cookie" => "建構 Set-Cookie",
        "split" => "切分子網路",
        "check-overlaps" => "偵測網段重疊",
        "contains" => "歸屬偵測",
        "sanitize" => "隱私遮蔽",
        "analyze" => "效能分析",
        "parse" => "解析",
        "build" => "建構",
        "parse-record" => "解析 DNS 記錄",
        "ip-to-ptr" => "IP → PTR 反向記錄",
        "generate-dmarc" => "產生 DMARC",
        "json-rows" => "JSON 列陣列",
        "pangu-spacing" => "盤古中英加空白",
        "to-halfwidth" => "轉半形字元",
        "to-fullwidth" => "轉全形字元",
        "rmb-uppercase" => "人民幣大寫",
        "sc-to-tc" => "簡體 → 繁體",
        "tc-to-sc" => "繁體 → 簡體",
        "script-stats" => "文字腳本統計",
        "estimate" => "估算 Token",
        "chunk" => "重疊分塊",
        "to-jsx" => "轉 React JSX",
        "to-react-component" => "轉 TSX 元件",
        "svg-minify" => "壓縮 SVG",
        "svg-to-css" => "轉 CSS Data URI",
        "inspect-and-bump" => "解析與版本升級",
        "sort-asc" => "升冪排列",
        "sort-desc" => "降冪排列",
        "match-range" => "範圍比對",
        "merged-template" => "合併範本",
        "duration" => "時長換算",
        "sla-budget" => "SLA 停機預算",
        "bandwidth-eta" => "頻寬傳輸耗時",
        "parse-ics" => "解析 .ics",
        "expand-rrule" => "展開 RRULE",
        "generate-ics" => "產生 .ics",
        "paths-to-tree" => "路徑 → 目錄樹",
        "indent-to-tree" => "縮排 → 目錄樹",
        "ascii-table" => "框線字元表",
        "html-meta" => "HTML Meta / OG",
        "json-ld" => "Schema JSON-LD",
        "robots-txt" => "robots.txt",
        "sql-insert" => "SQL INSERT",
        _ => return None,
    })
}

fn option_choice_ja(choice: &str) -> Option<&'static str> {
    Some(match choice {
        "auto" => "自動",
        "all" => "すべて",
        "none" => "なし",
        "custom" => "カスタム",
        "encode" => "エンコード",
        "decode" => "デコード",
        "encrypt" => "暗号化",
        "decrypt" => "復号",
        "escape" => "エスケープ",
        "unescape" => "アンエスケープ",
        "sign" => "署名生成",
        "verify" => "署名検証",
        "hash" => "ハッシュ生成",
        "identify" => "アルゴリズム判定",
        "inspect" => "メタ情報",
        "pretty" => "整形",
        "minify" => "圧縮",
        "report" => "レポート",
        "summary" => "サマリー",
        "list" => "一覧",
        "counts" => "件数集計",
        "text" => "テキスト",
        "plain-text" => "プレーンテキスト",
        "lines" => "行単位",
        "comma" => "カンマ",
        "whitespace" => "空白区切り",
        "space" => "スペース",
        "newline" => "改行",
        "asc" => "昇順",
        "desc" => "降順",
        "numeric" => "数値順",
        "length" => "長さ順",
        "left" => "左揃え",
        "center" => "中央揃え",
        "right" => "右揃え",
        "intersection" => "積集合",
        "union" => "和集合",
        "left-only" => "左のみ",
        "right-only" => "右のみ",
        "symmetric-diff" => "対称差",
        "sql-in" => "SQL IN 文字列",
        "sql-in-numeric" => "SQL IN 数値",
        "json-array" => "JSON 配列",
        "yaml-list" => "YAML リスト",
        "rust-vec" => "Rust Vec",
        "python-list" => "Python リスト",
        "go-slice" => "Go スライス",
        "json-patch" => "RFC 6902 パッチ",
        "json-to-binary" => "JSON → バイナリ",
        "binary-to-json" => "バイナリ → JSON",
        "run-to-compose" => "docker run → Compose",
        "compose-to-run" => "Compose → docker run",
        "pem-to-jwk" => "PEM → JWK",
        "pem-to-jwks" => "PEM → JWKS",
        "jwk-to-pem" => "JWK → PEM",
        "inspect-pem" => "PEM / CSR 解析",
        "bundle" => "鍵バンドル",
        "public-only" => "公開鍵のみ",
        "png-data-uri" => "PNG 画像",
        "svg-data-uri" => "SVG Data URI",
        "data-uri" => "Data URI",
        "html-img" => "HTML <img>",
        "unicode" => "Unicode ブロック",
        "nopass" => "パスワードなし",
        "toc" => "目次 TOC",
        "audit" => "強度診断",
        "password" => "パスワード",
        "bip39-12" => "12 語ニーモニック (EN)",
        "bip39-24" => "24 語ニーモニック (EN)",
        "bip39-zh-12" => "12 語中国語ニーモニック",
        "token-hex" => "Hex トークン",
        "token-base64" => "Base64 トークン",
        "token-urlsafe" => "URL 安全トークン",
        "paragraphs" => "段落",
        "sentences" => "文",
        "words" => "単語",
        "mock-users-json" => "ダミーユーザー JSON",
        "to-binary" => "テキスト → 2 進数",
        "from-binary" => "2 進数 → テキスト",
        "to-decimal" => "テキスト → 10 進数",
        "from-decimal" => "10 進数 → テキスト",
        "hexdump" => "クラシック Hexdump",
        "swap-endian-16" => "16bit エンディアン反転",
        "swap-endian-32" => "32bit エンディアン反転",
        "swap-endian-64" => "64bit エンディアン反転",
        "caesar" => "シーザー暗号",
        "caesar-bruteforce" => "シーザー全シフト解析",
        "xor-encrypt-hex" => "XOR 暗号化 (Hex)",
        "xor-decrypt-hex" => "XOR 復号 (Hex)",
        "morse-encode" => "モールス符号化",
        "morse-decode" => "モールス復号",
        "nato-encode" => "NATO 音声符号化",
        "nato-decode" => "NATO 音声復号",
        "punycode-encode" => "Punycode エンコード",
        "punycode-decode" => "Punycode デコード",
        "qp-encode" => "QP エンコード",
        "qp-decode" => "QP デコード",
        "mime-header-encode-b" => "MIME B エンコード",
        "mime-header-encode-q" => "MIME Q エンコード",
        "mime-header-decode" => "MIME ヘッダー復号",
        "defang" => "IOC 無害化",
        "fang" => "IOC 復元",
        "unwrap-safelinks" => "SafeLinks 展開",
        "strip-trackers" => "追跡パラメータ除去",
        "ipv4-convert" => "IPv4 変換",
        "ip-range-cidr" => "IP 範囲 → CIDR",
        "ipv6-ula" => "IPv6 ULA 生成",
        "mac-lookup" => "MAC ベンダー検索",
        "mime-lookup" => "MIME 検索",
        "port-lookup" => "ポート検索",
        "strip-ansi" => "ANSI 除去",
        "mask-pii" => "個人情報マスク",
        "remove-diacritics" => "発音区別符号除去",
        "strip-invisible" => "ゼロ幅文字除去",
        "normalize-whitespace" => "空白文字正規化",
        "reverse-chars" => "文字反転",
        "reverse-words" => "単語反転",
        "reverse-lines" => "行順反転",
        "strip-to-png" => "EXIF 除去 → PNG",
        "strip-to-jpeg" => "EXIF 除去 → JPEG",
        "strip-to-webp" => "EXIF 除去 → WebP",
        "strip-to-gif" => "EXIF 除去 → GIF",
        "strip-to-bmp" => "EXIF 除去 → BMP",
        "expr" => "数式",
        "bitwise" => "ビット演算",
        "storage" => "容量換算",
        "temperature" => "温度換算",
        "css-units" => "CSS 単位",
        "roman" => "ローマ数字",
        "date-diff" => "日付差",
        "generic" => "汎用 SQL",
        "shell-export" => "Shell Export",
        "docker-args" => "Docker 引数",
        "email" => "メール",
        "domain" => "ドメイン",
        "date" => "日付",
        "2" => "2 進数 (Base 2)",
        "8" => "8 進数 (Base 8)",
        "10" => "10 進数 (Base 10)",
        "16" => "16 進数 (Base 16)",
        "unix" => "Unix エポック (1970)",
        "twitter" => "Twitter エポック",
        "discord" => "Discord エポック",
        "instagram" => "Instagram エポック",
        "query" => "クエリ文字列",
        "rust-serde" => "Rust Serde 構造体",
        "go-struct" => "Go 構造体",
        "python-pydantic" => "Python Pydantic モデル",
        "sql-ddl" => "SQL DDL",
        "json-schema" => "JSON Schema",
        "evaluate" => "クエリ実行",
        "list-paths" => "全パス列挙",
        "flatten" => "フラット化",
        "unflatten" => "ネスト復元",
        "size-analyze" => "サイズ分析",
        "rfc6902" => "RFC 6902 パッチ配列",
        "merge-patch" => "RFC 7396 マージパッチ",
        "unserialize-to-json" => "PHP serialize → JSON",
        "json-to-serialize" => "JSON → PHP serialize",
        "php-array-to-json" => "PHP 配列 → JSON",
        "json-to-php-array" => "JSON → PHP 配列",
        "android-xml" => "Android strings.xml",
        "ios-strings" => "iOS .strings",
        "po" => "Gettext .po",
        "tree" => "ツリー表示",
        "rfc4716" => "RFC 4716 (SSH2)",
        "summary-and-xml" => "要約 + XML",
        "xml-only" => "XML のみ",
        "generate" => "新規生成",
        "derive-from-input" => "入力から導出",
        "redact" => "機密マスク",
        "varint-encode" => "Varint / ZigZag エンコード",
        "varint-decode" => "Varint / ZigZag デコード",
        "base45-encode" => "Base45 エンコード",
        "base45-decode" => "Base45 デコード",
        "to-rust-bytes" => "Rust バイト配列",
        "to-c-array" => "C バイト配列",
        "to-py-bytes" => "Python bytes",
        "bytes-to-text" => "バイト配列 → テキスト",
        "data-uri-inspect" => "Data URI 解析",
        "parse-eml" => ".eml 解析",
        "normalize-email" => "メール正規化",
        "parse-cookie" => "Cookie 解析",
        "parse-set-cookie" => "Set-Cookie 解析",
        "build-cookie" => "Set-Cookie 生成",
        "split" => "サブネット分割",
        "check-overlaps" => "重複検出",
        "contains" => "包含判定",
        "sanitize" => "機密除去",
        "analyze" => "性能分析",
        "parse" => "解析",
        "build" => "構築",
        "parse-record" => "DNS レコード解析",
        "ip-to-ptr" => "IP → PTR 逆引き",
        "generate-dmarc" => "DMARC 生成",
        "json-rows" => "JSON 行配列",
        "pangu-spacing" => "CJK-英数スペース",
        "to-halfwidth" => "半角へ変換",
        "to-fullwidth" => "全角へ変換",
        "rmb-uppercase" => "人民元大文字",
        "sc-to-tc" => "簡体 → 繁体",
        "tc-to-sc" => "繁体 → 簡体",
        "script-stats" => "文字種統計",
        "estimate" => "トークン見積り",
        "chunk" => "チャンク分割",
        "to-jsx" => "React JSX 変換",
        "to-react-component" => "TSX コンポーネント",
        "svg-minify" => "SVG 圧縮",
        "svg-to-css" => "CSS Data URI",
        "inspect-and-bump" => "解析・バンプ候補",
        "sort-asc" => "昇順ソート",
        "sort-desc" => "降順ソート",
        "match-range" => "範囲チェック",
        "merged-template" => "マージ済みテンプレート",
        "duration" => "時間単位変換",
        "sla-budget" => "SLA 稼働率予算",
        "bandwidth-eta" => "転送時間 ETA",
        "parse-ics" => ".ics 解析",
        "expand-rrule" => "RRULE 展開",
        "generate-ics" => ".ics 生成",
        "paths-to-tree" => "パス → ツリー",
        "indent-to-tree" => "インデント → ツリー",
        "ascii-table" => "罫線テーブル",
        "html-meta" => "HTML Meta / OG",
        "json-ld" => "Schema JSON-LD",
        "robots-txt" => "robots.txt",
        "sql-insert" => "SQL INSERT",
        _ => return None,
    })
}

fn option_choice_ko(choice: &str) -> Option<&'static str> {
    Some(match choice {
        "auto" => "자동",
        "all" => "전체",
        "none" => "없음",
        "custom" => "사용자 지정",
        "encode" => "인코딩",
        "decode" => "디코딩",
        "encrypt" => "암호화",
        "decrypt" => "복호화",
        "escape" => "이스케이프",
        "unescape" => "언이스케이프",
        "sign" => "서명 생성",
        "verify" => "서명 검증",
        "hash" => "해시 생성",
        "identify" => "알고리즘 판별",
        "inspect" => "메타 정보",
        "pretty" => "정렬",
        "minify" => "압축",
        "report" => "리포트",
        "summary" => "요약",
        "list" => "목록",
        "counts" => "빈도 집계",
        "text" => "텍스트",
        "plain-text" => "일반 텍스트",
        "lines" => "줄 단위",
        "comma" => "쉼표",
        "whitespace" => "공백",
        "space" => "스페이스",
        "newline" => "줄바꿈",
        "asc" => "오름차순",
        "desc" => "내림차순",
        "numeric" => "숫자순",
        "length" => "길이순",
        "left" => "왼쪽",
        "center" => "가운데",
        "right" => "오른쪽",
        "intersection" => "교집합",
        "union" => "합집합",
        "left-only" => "왼쪽만",
        "right-only" => "오른쪽만",
        "symmetric-diff" => "대칭 차집합",
        "sql-in" => "SQL IN 문자열",
        "sql-in-numeric" => "SQL IN 숫자",
        "json-array" => "JSON 배열",
        "yaml-list" => "YAML 목록",
        "rust-vec" => "Rust Vec",
        "python-list" => "Python 리스트",
        "go-slice" => "Go 슬라이스",
        "json-patch" => "RFC 6902 패치",
        "json-to-binary" => "JSON → 바이너리",
        "binary-to-json" => "바이너리 → JSON",
        "run-to-compose" => "docker run → Compose",
        "compose-to-run" => "Compose → docker run",
        "pem-to-jwk" => "PEM → JWK",
        "pem-to-jwks" => "PEM → JWKS",
        "jwk-to-pem" => "JWK → PEM",
        "inspect-pem" => "PEM / CSR 분석",
        "bundle" => "키 번들",
        "public-only" => "공개키만",
        "png-data-uri" => "PNG 이미지",
        "svg-data-uri" => "SVG Data URI",
        "data-uri" => "Data URI",
        "html-img" => "HTML <img>",
        "unicode" => "Unicode 블록",
        "nopass" => "암호 없음",
        "toc" => "목차 TOC",
        "audit" => "강도 감사",
        "password" => "비밀번호",
        "bip39-12" => "12단어 니모닉 (EN)",
        "bip39-24" => "24단어 니모닉 (EN)",
        "bip39-zh-12" => "12단어 중국어 니모닉",
        "token-hex" => "Hex 토큰",
        "token-base64" => "Base64 토큰",
        "token-urlsafe" => "URL 안전 토큰",
        "paragraphs" => "문단",
        "sentences" => "문장",
        "words" => "단어",
        "mock-users-json" => "더미 사용자 JSON",
        "to-binary" => "텍스트 → 2진수",
        "from-binary" => "2진수 → 텍스트",
        "to-decimal" => "텍스트 → 10진수",
        "from-decimal" => "10진수 → 텍스트",
        "hexdump" => "클래식 Hexdump",
        "swap-endian-16" => "16비트 엔디언 반전",
        "swap-endian-32" => "32비트 엔디언 반전",
        "swap-endian-64" => "64비트 엔디언 반전",
        "caesar" => "시저 암호",
        "caesar-bruteforce" => "시저 전체 시프트 해독",
        "xor-encrypt-hex" => "XOR 암호화 (Hex)",
        "xor-decrypt-hex" => "XOR 복호화 (Hex)",
        "morse-encode" => "모스 부호 인코딩",
        "morse-decode" => "모스 부호 디코딩",
        "nato-encode" => "NATO 음성 인코딩",
        "nato-decode" => "NATO 음성 디코딩",
        "punycode-encode" => "Punycode 인코딩",
        "punycode-decode" => "Punycode 디코딩",
        "qp-encode" => "QP 인코딩",
        "qp-decode" => "QP 디코딩",
        "mime-header-encode-b" => "MIME B 인코딩",
        "mime-header-encode-q" => "MIME Q 인코딩",
        "mime-header-decode" => "MIME 헤더 디코딩",
        "defang" => "IOC 무해화",
        "fang" => "IOC 복원",
        "unwrap-safelinks" => "SafeLinks 해제",
        "strip-trackers" => "추적 매개변수 제거",
        "ipv4-convert" => "IPv4 변환",
        "ip-range-cidr" => "IP 범위 → CIDR",
        "ipv6-ula" => "IPv6 ULA 생성",
        "mac-lookup" => "MAC 제조사 조회",
        "mime-lookup" => "MIME 조회",
        "port-lookup" => "포트 조회",
        "strip-ansi" => "ANSI 제거",
        "mask-pii" => "개인정보 마스킹",
        "remove-diacritics" => "발음 구별 기호 제거",
        "strip-invisible" => "제로폭 문자 제거",
        "normalize-whitespace" => "공백 정규화",
        "reverse-chars" => "문자 반전",
        "reverse-words" => "단어 반전",
        "reverse-lines" => "줄 순서 반전",
        "strip-to-png" => "EXIF 제거 → PNG",
        "strip-to-jpeg" => "EXIF 제거 → JPEG",
        "strip-to-webp" => "EXIF 제거 → WebP",
        "strip-to-gif" => "EXIF 제거 → GIF",
        "strip-to-bmp" => "EXIF 제거 → BMP",
        "expr" => "수식",
        "bitwise" => "비트 연산",
        "storage" => "용량 환산",
        "temperature" => "온도 환산",
        "css-units" => "CSS 단위",
        "roman" => "로마 숫자",
        "date-diff" => "날짜 차이",
        "generic" => "범용 SQL",
        "shell-export" => "Shell Export",
        "docker-args" => "Docker 인자",
        "email" => "이메일",
        "domain" => "도메인",
        "date" => "날짜",
        "2" => "2진수 (Base 2)",
        "8" => "8진수 (Base 8)",
        "10" => "10진수 (Base 10)",
        "16" => "16진수 (Base 16)",
        "unix" => "Unix 에포크 (1970)",
        "twitter" => "Twitter 에포크",
        "discord" => "Discord 에포크",
        "instagram" => "Instagram 에포크",
        "query" => "쿼리 문자열",
        "rust-serde" => "Rust Serde 구조체",
        "go-struct" => "Go 구조체",
        "python-pydantic" => "Python Pydantic 모델",
        "sql-ddl" => "SQL DDL",
        "json-schema" => "JSON Schema",
        "evaluate" => "쿼리 실행",
        "list-paths" => "전체 경로 나열",
        "flatten" => "평탄화",
        "unflatten" => "중첩 복원",
        "size-analyze" => "크기 비중 분석",
        "rfc6902" => "RFC 6902 패치 배열",
        "merge-patch" => "RFC 7396 병합 패치",
        "unserialize-to-json" => "PHP 직렬화 → JSON",
        "json-to-serialize" => "JSON → PHP 직렬화",
        "php-array-to-json" => "PHP 배열 → JSON",
        "json-to-php-array" => "JSON → PHP 배열",
        "android-xml" => "Android strings.xml",
        "ios-strings" => "iOS .strings",
        "po" => "Gettext .po",
        "tree" => "트리 구조",
        "rfc4716" => "RFC 4716 (SSH2)",
        "summary-and-xml" => "요약 + XML",
        "xml-only" => "XML만 출력",
        "generate" => "새로 생성",
        "derive-from-input" => "입력에서 파생",
        "redact" => "민감정보 마스킹",
        "varint-encode" => "Varint / ZigZag 인코딩",
        "varint-decode" => "Varint / ZigZag 디코딩",
        "base45-encode" => "Base45 인코딩",
        "base45-decode" => "Base45 디코딩",
        "to-rust-bytes" => "Rust 바이트 배열",
        "to-c-array" => "C 바이트 배열",
        "to-py-bytes" => "Python bytes",
        "bytes-to-text" => "바이트 배열 → 텍스트",
        "data-uri-inspect" => "Data URI 분석",
        "parse-eml" => ".eml 메일 파싱",
        "normalize-email" => "이메일 정규화",
        "parse-cookie" => "Cookie 헤더 파싱",
        "parse-set-cookie" => "Set-Cookie 파싱",
        "build-cookie" => "Set-Cookie 생성",
        "split" => "서브넷 분할",
        "check-overlaps" => "대역 중첩 검사",
        "contains" => "포함 여부 확인",
        "sanitize" => "민감정보 제거",
        "analyze" => "성능 분석",
        "parse" => "파싱",
        "build" => "생성",
        "parse-record" => "DNS 레코드 파싱",
        "ip-to-ptr" => "IP → PTR 역방향",
        "generate-dmarc" => "DMARC 생성",
        "json-rows" => "JSON 행 배열",
        "pangu-spacing" => "CJK-영문 띄어쓰기",
        "to-halfwidth" => "반각 변환",
        "to-fullwidth" => "전각 변환",
        "rmb-uppercase" => "위안화 대문자",
        "sc-to-tc" => "간체 → 번체",
        "tc-to-sc" => "번체 → 간체",
        "script-stats" => "문자 스크립트 통계",
        "estimate" => "토큰 추정",
        "chunk" => "겹침 청킹",
        "to-jsx" => "React JSX 변환",
        "to-react-component" => "TSX 컴포넌트",
        "svg-minify" => "SVG 압축",
        "svg-to-css" => "CSS Data URI",
        "inspect-and-bump" => "분석 및 버전 증가",
        "sort-asc" => "오름차순 정렬",
        "sort-desc" => "내림차순 정렬",
        "match-range" => "범위 매칭",
        "merged-template" => "병합 템플릿",
        "duration" => "기간 변환",
        "sla-budget" => "SLA 가용성 예산",
        "bandwidth-eta" => "대역폭 전송 ETA",
        "parse-ics" => ".ics 파싱",
        "expand-rrule" => "RRULE 전개",
        "generate-ics" => ".ics 생성",
        "paths-to-tree" => "경로 → 디렉터리 트리",
        "indent-to-tree" => "들여쓰기 → 트리",
        "ascii-table" => "박스 테두리 표",
        "html-meta" => "HTML Meta / OG",
        "json-ld" => "Schema JSON-LD",
        "robots-txt" => "robots.txt",
        "sql-insert" => "SQL INSERT",
        _ => return None,
    })
}

fn option_description_zh_cn(key: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "可选附加认证数据（AES-256-GCM / ChaCha20-Poly1305）",
        "bcrypt_cost" => "Bcrypt 计算强度指数（4..=15）",
        "bech32_hrp" => "Bech32 人类可读前缀（如 bc、tb、npub）",
        "bg_color" => "背景十六进制或 CSS 颜色",
        "case_insensitive" => "忽略字母大小写进行匹配",
        "check_format" => "校验 format 断言（email、uri、uuid、ipv4/v6、date 等）",
        "comment" => "附加到 OpenSSH 公钥行末尾的可选注释",
        "compact" => "每行输出紧凑 JSON，而不展开缩进",
        "context_lines" => "每个差异块上下保留的上下文行数",
        "count" => "生成的条目、段落或触发时间数量",
        "data_uri" => "将 Base64 输出包装为 data:<mime>;base64,...",
        "dedupe" => "移除重复条目，仅保留唯一值",
        "encode_non_ascii" => "同时将非 ASCII 字符编码为 &#xXXXX; 实体",
        "escape_ascii" => "同时转义可打印 ASCII 字符",
        "exclude_ambiguous" => "排除易混淆字符（0O1lI|）",
        "expires_in_secs" => "缺失时自动填充 iat 与 exp = iat + N（0 表示不设置）",
        "fg_color" => "前景文字十六进制或 CSS 颜色",
        "filter" => "应用于输入 JSON 文档的 jq 查询表达式",
        "height" => "图像或条形码高度（像素）",
        "hmac_key" => "非空时计算 HMAC（32 字节/64 位 Hex 时计算 BLAKE3 密钥 MAC）",
        "ignore_array_order" => "对比前将数组按规范 JSON 作为多重集忽略顺序",
        "ignore_case" => "对比条目时忽略字母大小写",
        "ignore_empty" => "跳过空白行",
        "ignore_whitespace" => "对比前忽略每行末尾的水平空白字符",
        "indent" => "每级缩进空格数（压缩模式下为 0）",
        "info" => "应用上下文信息字符串（仅 HKDF）",
        "iterations" => "PBKDF2 迭代次数（或 Scrypt log_n 10..=17）",
        "key" => "原始 Hex 密钥或口令（或 XOR 密钥，支持 hex: 前缀）",
        "key_length" => "派生密钥字节长度（16..=128）",
        "kid" => "可选 JWT / JWK 密钥标识符 kid",
        "length" => "生成的密码字符数或随机字节长度",
        "level" => "压缩级别 1（最快）到 11（最高压缩率）",
        "mask_secrets" => "脱敏包含 SECRET、KEY、TOKEN、PASSWORD、DSN 的键值",
        "max_height" => "转换或清理时的可选最大像素高度（保持宽高比）",
        "max_matches" => "超大日志下限制捕获的匹配记录上限",
        "max_output_mib" => "解压体积安全上限，防止解压炸弹",
        "max_width" => "转换或清理时的可选最大像素宽度（保持宽高比）",
        "mime_type" => "Data URI 的 MIME 类型（auto 自动嗅探魔数/后缀）",
        "minify" => "折叠多余空白并输出紧凑单行结果",
        "msg_id" => "standard-webhooks 协议的 webhook-id 请求头值",
        "multi_line" => "使 ^ 和 $ 匹配每一行的开头和结尾",
        "no_pad" => "去除末尾 = 填充字符",
        "number_lines" => "为每一行输出添加 1. 行号前缀",
        "padding" => "保留 = 填充（Base32）或 <~ ... ~> 分隔符（Ascii85）",
        "pattern" => "Rust 正则表达式语法（线性时间 DFA 安全匹配）",
        "period" => "TOTP 时间步长秒数（标准为 30 秒）",
        "prefix" => "custom 自定义预设的前缀包裹字符",
        "quote" => "custom 自定义预设中包裹每项的引号",
        "remove_empty" => "删除空白行",
        "replace_mode" => "输出替换后的文本（支持替换为空串以删除匹配）",
        "replace_with" => "替换模板（支持 $1、$name）；非空时自动启用替换输出",
        "reverse" => "反转最终结果的行顺序",
        "root_name" => "顶层结构体、类、表或接口名称",
        "salt" => "盐值字符串（支持 hex: 前缀传入原始字节）",
        "secret" => "HMAC 密钥、签名密钥（如 whsec_...）或 PEM 密钥",
        "security_audit" => "附带 OWASP 响应安全头审计（HSTS、CSP、Cookie 等）",
        "separator" => "custom 自定义预设的项分隔符",
        "shift" => "凯撒密码字母偏移量（-25..=25）",
        "show_label" => "在 SVG 条形码下方显示可读文本标签",
        "signature_header" => "收到的签名请求头值（如 t=...,v1=...、sha256=...）",
        "sort" => "按字母顺序排列提取或转换后的结果",
        "sort_keys" => "递归按字典序排列所有 JSON 对象键名",
        "suffix" => "custom 自定义预设的后缀包裹字符",
        "symbols" => "在生成的密码中包含标点符号",
        "timestamp" => "可选固定 Unix 秒级时间戳（0 使用当前时钟）",
        "trim" => "移除每行或每项首尾空白字符",
        "tz_offset_hours" => "固定 UTC 偏移小时数（如 8 表示 UTC+8，-5 表示 EST）",
        "tz_offset_minutes" => "额外偏移分钟数（如 30 表示 UTC+5:30）",
        "unique" => "仅保留唯一行（除非启用排序，否则保持原顺序）",
        "uppercase" => "将 SQL 关键字或十六进制摘要输出为大写",
        "url_safe" => "使用 - 和 _ 替代 + 和 /",
        "verify_against" => "验证模式下的 PHC/Bcrypt 哈希值或候选口令",
        "width" => "占位图宽度（像素）或 Hexdump 每行字节数",
        "wifi_ssid" => "非空时生成 WIFI: 连接二维码（输入文本作为 Wi-Fi 密码）",
        "auth_url" => "可选 OAuth 2.0 授权端点 URL，用于自动拼接完整授权链接",
        "base_url" => "基础 URL（可含已有路径或查询参数）",
        "challenge" => "verify 校验模式下待比对的 S256 code_challenge",
        "client_id" => "可选 OAuth 2.0 client_id 参数",
        "compare_with" => "可选第二个 CSS 颜色（如 #FFFFFF），用于精确评估 WCAG 2.1 AA/AAA 对比度",
        "component_name" => "to-react-component 模式生成的 React 函数组件名称",
        "delimiter" => "扁平化与还原嵌套路径时使用的连接符（如 `.` 或 `/`）",
        "drop_empty" => "忽略值为空的查询参数",
        "expression" => "JSONPath 查询表达式（如 $.store.books[?(@.price < 50)].title）",
        "file_type" => "选择生成 .gitignore 或 .dockerignore 忽略规则文件",
        "flatten_arrays" => "同时将数组元素展开为带数字下标的扁平键",
        "format_sql" => "将绑定参数后的 SQL 按大写关键字美化排版",
        "include_paths" => "同时输出每个匹配节点的规范 JSONPath 路径",
        "mask_password" => "在解析输出中自动遮蔽数据库连接密码",
        "max_tokens" => "chunk 分块模式下每个文本块的最大估算 Token 数",
        "new_prefix" => "split 模式下划分目标子网的 CIDR 前缀长度",
        "occurrences" => "展开 RRULE 重复规则时输出的未来日程条数",
        "only_matched" => "仅输出匹配成功的路径列表",
        "overlap" => "相邻文本块之间保留的重叠 Token 数量",
        "parent_cidr" => "contains 模式下用于检查包含关系的父级 CIDR 网段",
        "range" => "SemVer 范围表达式（如 ^1.2.3、~1.4.0、>=1.0.0 <2.0.0）",
        "redirect_uri" => "可选 OAuth 2.0 redirect_uri 回调地址",
        "scope" => "可选空格分隔的 OAuth 权限范围",
        "source_tz" => "输入时间未带时区偏移时假定的 IANA 时区（如 UTC、Asia/Shanghai）",
        "stacks" => "输入为空时合并的技术栈模板（逗号分隔，如 rust, node, macos, vscode）",
        "start_date" => "RRULE 展开的可选起始日期（YYYY-MM-DD，留空为今天 UTC）",
        "strip_bodies" => "同时清空请求与响应正文以进一步缩小 HAR 并保护隐私",
        "table_name" => "输出为 sql-insert 时使用的目标 SQL 数据表名",
        "target_zones" => "以逗号分隔的 IANA 目标时区列表",
        "transpose" => "渲染输出前先对表格执行行列转置",
        _ => return None,
    })
}

fn option_description_zh_tw(key: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "選用附加驗證資料（AES-256-GCM / ChaCha20-Poly1305）",
        "bcrypt_cost" => "Bcrypt 計算強度指數（4..=15）",
        "bech32_hrp" => "Bech32 人類可讀前綴（如 bc、tb、npub）",
        "bg_color" => "背景十六進位或 CSS 顏色",
        "case_insensitive" => "忽略字母大小寫進行比對",
        "check_format" => "驗證 format 斷言（email、uri、uuid、ipv4/v6、date 等）",
        "comment" => "附加於 OpenSSH 公鑰列尾端的選用註解",
        "compact" => "每列輸出精簡 JSON，不展開縮排",
        "context_lines" => "每個差異區塊上下保留的上下文列數",
        "count" => "產生的項目、段落或觸發時間數量",
        "data_uri" => "將 Base64 輸出包裝為 data:<mime>;base64,...",
        "dedupe" => "移除重複項目，僅保留唯一值",
        "encode_non_ascii" => "同時將非 ASCII 字元編碼為 &#xXXXX; 實體",
        "escape_ascii" => "同時跳脫可列印 ASCII 字元",
        "exclude_ambiguous" => "排除易混淆字元（0O1lI|）",
        "expires_in_secs" => "缺少時自動填入 iat 與 exp = iat + N（0 表示不設定）",
        "fg_color" => "前景文字十六進位或 CSS 顏色",
        "filter" => "套用於輸入 JSON 文件的 jq 查詢運算式",
        "height" => "圖片或條碼高度（像素）",
        "hmac_key" => "非空時計算 HMAC（32 位元組/64 位 Hex 計算 BLAKE3 金鑰 MAC）",
        "ignore_array_order" => "比對前將陣列依規範 JSON 視為多重集合忽略順序",
        "ignore_case" => "比對項目時忽略字母大小寫",
        "ignore_empty" => "略過空白列",
        "ignore_whitespace" => "比對前忽略每列尾端的水平空白字元",
        "indent" => "每層縮排空白數（精簡模式下為 0）",
        "info" => "應用程式上下文資訊字串（僅 HKDF）",
        "iterations" => "PBKDF2 疊代次數（或 Scrypt log_n 10..=17）",
        "key" => "原始 Hex 金鑰或密碼短語（或 XOR 金鑰，支援 hex: 前綴）",
        "key_length" => "衍生金鑰位元組長度（16..=128）",
        "kid" => "選用 JWT / JWK 金鑰識別碼 kid",
        "length" => "產生的密碼字元數或隨機位元組長度",
        "level" => "壓縮層級 1（最快）到 11（最高壓縮率）",
        "mask_secrets" => "遮蔽包含 SECRET、KEY、TOKEN、PASSWORD、DSN 的鍵值",
        "max_height" => "轉換或清理時的選用最大像素高度（維持長寬比）",
        "max_matches" => "超大日誌下限制擷取的符合紀錄上限",
        "max_output_mib" => "解壓縮大小安全上限，防止解壓炸彈",
        "max_width" => "轉換或清理時的選用最大像素寬度（維持長寬比）",
        "mime_type" => "Data URI 的 MIME 類型（auto 自動偵測魔數/副檔名）",
        "minify" => "摺疊多餘空白並輸出單列精簡結果",
        "msg_id" => "standard-webhooks 協定的 webhook-id 標頭值",
        "multi_line" => "使 ^ 與 $ 符合每一列的開頭與結尾",
        "no_pad" => "移除結尾 = 填補字元",
        "number_lines" => "為每一列輸出加上 1. 列號前綴",
        "padding" => "保留 = 填補（Base32）或 <~ ... ~> 分隔符（Ascii85）",
        "pattern" => "Rust 正規運算式語法（線性時間 DFA 安全比對）",
        "period" => "TOTP 時間步長秒數（標準為 30 秒）",
        "prefix" => "custom 自訂預設的前綴包裝字元",
        "quote" => "custom 自訂預設中包裝每項的引號",
        "remove_empty" => "刪除空白列",
        "replace_mode" => "輸出取代後的文字（支援取代為空字串以刪除符合項）",
        "replace_with" => "取代範本（支援 $1、$name）；非空時自動啟用取代輸出",
        "reverse" => "反轉最終結果的列順序",
        "root_name" => "頂層結構體、類別、資料表或介面名稱",
        "salt" => "鹽值字串（支援 hex: 前綴傳入原始位元組）",
        "secret" => "HMAC 金鑰、簽章密鑰（如 whsec_...）或 PEM 金鑰",
        "security_audit" => "附帶 OWASP 回應安全標頭稽核（HSTS、CSP、Cookie 等）",
        "separator" => "custom 自訂預設的項目分隔符",
        "shift" => "凱撒密碼字母位移量（-25..=25）",
        "show_label" => "在 SVG 條碼下方顯示可讀文字標籤",
        "signature_header" => "收到的簽章標頭值（如 t=...,v1=...、sha256=...）",
        "sort" => "依字母順序排列擷取或轉換後的結果",
        "sort_keys" => "遞迴依字典序排列所有 JSON 物件鍵名",
        "suffix" => "custom 自訂預設的後綴包裝字元",
        "symbols" => "在產生的密碼中包含標點符號",
        "timestamp" => "選用固定 Unix 秒級時間戳（0 使用目前時鐘）",
        "trim" => "移除每列或每項前後空白字元",
        "tz_offset_hours" => "固定 UTC 位移小時數（如 8 表示 UTC+8，-5 表示 EST）",
        "tz_offset_minutes" => "額外位移分鐘數（如 30 表示 UTC+5:30）",
        "unique" => "僅保留唯一列（除非啟用排序，否則維持原順序）",
        "uppercase" => "將 SQL 關鍵字或十六進位摘要輸出為大寫",
        "url_safe" => "使用 - 與 _ 取代 + 與 /",
        "verify_against" => "驗證模式下的 PHC/Bcrypt 雜湊值或候選密碼",
        "width" => "佔位圖寬度（像素）或 Hexdump 每列位元組數",
        "wifi_ssid" => "非空時產生 WIFI: 連線 QR Code（輸入文字作為 Wi-Fi 密碼）",
        "auth_url" => "選用 OAuth 2.0 授權端點 URL，用於自動拼接完整授權連結",
        "base_url" => "基礎 URL（可含既有路徑或查詢參數）",
        "challenge" => "verify 驗證模式下待比對的 S256 code_challenge",
        "client_id" => "選用 OAuth 2.0 client_id 參數",
        "compare_with" => "選用第二個 CSS 顏色（如 #FFFFFF），精確評估 WCAG 2.1 AA/AAA 對比度",
        "component_name" => "to-react-component 模式產生的 React 函式元件名稱",
        "delimiter" => "扁平化與還原巢狀路徑時使用的連接符（如 `.` 或 `/`）",
        "drop_empty" => "忽略值為空的查詢參數",
        "expression" => "JSONPath 查詢表達式（如 $.store.books[?(@.price < 50)].title）",
        "file_type" => "選擇產生 .gitignore 或 .dockerignore 忽略規則檔",
        "flatten_arrays" => "同時將陣列元素展開為帶數字索引的扁平鍵",
        "format_sql" => "將綁定參數後的 SQL 按大寫關鍵字美化排版",
        "include_paths" => "同時輸出每個比對節點的規範 JSONPath 路徑",
        "mask_password" => "在解析輸出中自動遮蔽資料庫連線密碼",
        "max_tokens" => "chunk 分塊模式下每個文字區塊的最大估算 Token 數",
        "new_prefix" => "split 模式下切分目標子網路的 CIDR 前綴長度",
        "occurrences" => "展開 RRULE 重複規則時輸出的未來日程筆數",
        "only_matched" => "僅輸出符合規則的路徑清單",
        "overlap" => "相鄰文字區塊之間保留的重疊 Token 數量",
        "parent_cidr" => "contains 模式下用來檢查包含關係的父級 CIDR 網段",
        "range" => "SemVer 範圍表達式（如 ^1.2.3、~1.4.0、>=1.0.0 <2.0.0）",
        "redirect_uri" => "選用 OAuth 2.0 redirect_uri 回呼位址",
        "scope" => "選用空白分隔的 OAuth 權限範圍",
        "source_tz" => "輸入時間未帶時區偏移時假定的 IANA 時區（如 UTC、Asia/Taipei）",
        "stacks" => "輸入為空時合併的技術堆疊範本（逗號分隔）",
        "start_date" => "RRULE 展開的選用起始日期（YYYY-MM-DD，留空為今日 UTC）",
        "strip_bodies" => "同時清空請求與回應內文以縮小 HAR 並保護隱私",
        "table_name" => "輸出為 sql-insert 時使用的目標 SQL 資料表名稱",
        "target_zones" => "以逗號分隔的 IANA 目標時區清單",
        "transpose" => "繪製輸出前先對表格執行行列轉置",
        _ => return None,
    })
}

fn option_description_ja(key: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "任意の追加認証データ（AES-256-GCM / ChaCha20-Poly1305）",
        "bcrypt_cost" => "Bcrypt コスト係数（4..=15）",
        "bech32_hrp" => "Bech32 プレフィックス（例: bc, tb, npub）",
        "bg_color" => "背景の Hex または CSS カラー",
        "case_insensitive" => "大文字・小文字を区別せず一致させる",
        "check_format" => "format アサーション（email, uri, uuid, ipv4/v6 等）を検証",
        "comment" => "OpenSSH 公開鍵末尾に付与する任意のコメント",
        "compact" => "整形せず1行のコンパクトな JSON を出力",
        "context_lines" => "各差分ハンク前後に表示するコンテキスト行数",
        "count" => "生成する件数・段落数・実行時刻数",
        "data_uri" => "Base64 出力を data:<mime>;base64,... でラップ",
        "dedupe" => "重複項目を除いて一意な値のみ残す",
        "encode_non_ascii" => "非 ASCII 文字も &#xXXXX; エンティティにエンコード",
        "escape_ascii" => "印字可能な ASCII 文字もエスケープする",
        "exclude_ambiguous" => "紛らわしい文字（0O1lI|）を除外",
        "expires_in_secs" => "未設定時に iat と exp = iat + N を自動設定（0 で無効）",
        "fg_color" => "前景ラベルの Hex または CSS カラー",
        "filter" => "入力 JSON に対して評価する jq 式",
        "height" => "画像またはバーコードの高さ（px）",
        "hmac_key" => "空でない場合に HMAC（32バイト/64 Hex で BLAKE3 MAC）を計算",
        "ignore_array_order" => "比較前に配列順序を無視してマルチセット比較",
        "ignore_case" => "大文字・小文字を無視して項目を比較",
        "ignore_empty" => "空行をスキップ",
        "ignore_whitespace" => "比較前に行末の空白文字をトリム",
        "indent" => "インデント幅のスペース数（圧縮時は 0）",
        "info" => "アプリケーション情報文字列（HKDF 専用）",
        "iterations" => "PBKDF2 反復回数（または Scrypt log_n 10..=17）",
        "key" => "Hex 鍵・パスフレーズ（または XOR キー、hex: プレフィックス対応）",
        "key_length" => "導出鍵の長さ（16..=128 バイト）",
        "kid" => "任意の JWT / JWK キー ID（kid）",
        "length" => "生成するパスワード文字数またはランダムバイト長",
        "level" => "圧縮レベル 1（最速）〜 11（最高圧縮）",
        "mask_secrets" => "SECRET / KEY / TOKEN / PASSWORD / DSN を含む値をマスク",
        "max_height" => "変換・削除時の最大高さ（px、アスペクト比維持）",
        "max_matches" => "巨大ログで取得する最大一致件数の上限",
        "max_output_mib" => "解凍爆弾を防ぐ展開サイズの上限（MiB）",
        "max_width" => "変換・削除時の最大幅（px、アスペクト比維持）",
        "mime_type" => "Data URI の MIME タイプ（auto で自動判別）",
        "minify" => "余分な空白を除去して1行に圧縮",
        "msg_id" => "standard-webhooks 用の webhook-id ヘッダ値",
        "multi_line" => "^ と $ を各行の先頭・末尾に一致させる",
        "no_pad" => "末尾の = パディングを削除",
        "number_lines" => "各出力行の先頭に 1. 行番号を付与",
        "padding" => "Base32 の = や Ascii85 の <~ ... ~> を含める",
        "pattern" => "Rust 正規表現構文（線形時間 DFA で安全に評価）",
        "period" => "TOTP タイムステップ秒数（標準 30 秒）",
        "prefix" => "custom プリセットの先頭プレフィックス",
        "quote" => "custom プリセットで各項目を囲む引用符",
        "remove_empty" => "空行を削除",
        "replace_mode" => "置換後のテキストを出力（空文字への置換・削除に対応）",
        "replace_with" => "置換テンプレート（$1, $name）；入力すると自動で置換出力",
        "reverse" => "結果の行順を反転",
        "root_name" => "トップレベルの構造体・クラス・テーブル名",
        "salt" => "ソルト文字列（hex: プレフィックスで生バイト指定可）",
        "secret" => "HMAC 秘密鍵・署名シークレット（whsec_...）または PEM 鍵",
        "security_audit" => "OWASP レスポンスセキュリティヘッダ監査を含める",
        "separator" => "custom プリセットの区切り文字",
        "shift" => "シーザー暗号のシフト数（-25..=25）",
        "show_label" => "SVG バーコード下にラベル文字列を表示",
        "signature_header" => "受信した署名ヘッダ値（t=...,v1=... / sha256=... 等）",
        "sort" => "結果をアルファベット順に並べ替え",
        "sort_keys" => "全 JSON オブジェクトのキーを再帰的に辞書順ソート",
        "suffix" => "custom プリセットの末尾サフィックス",
        "symbols" => "生成パスワードに記号を含める",
        "timestamp" => "固定 Unix タイムスタンプ秒（0 で現在時刻を使用）",
        "trim" => "各行・各項目の前後空白を削除",
        "tz_offset_hours" => "固定 UTC オフセット時間（例: 9 で JST、-5 で EST）",
        "tz_offset_minutes" => "追加オフセット分（例: 30 で UTC+5:30）",
        "unique" => "重複行を除いて一意な行のみ保持",
        "uppercase" => "SQL 予約語または 16 進ダイジェストを大文字で出力",
        "url_safe" => "+ / の代わりに - _ を使用",
        "verify_against" => "検証モード用の PHC/Bcrypt ハッシュまたは候補パスワード",
        "width" => "画像幅（px）または Hexdump 1行あたりのバイト数",
        "wifi_ssid" => "入力時に WIFI: 接続 QR を生成（入力欄は Wi-Fi パスワード）",
        "auth_url" => "認可 URL 組み立て用の任意の OAuth 2.0 認可エンドポイント",
        "base_url" => "ベース URL（既存のパスやクエリを含められます）",
        "challenge" => "verify モードで照合する S256 code_challenge",
        "client_id" => "任意の OAuth 2.0 client_id",
        "compare_with" => "WCAG 2.1 AA/AAA コントラスト比を計測する比較対象カラー（例: #FFFFFF）",
        "component_name" => "to-react-component で生成する React コンポーネント名",
        "delimiter" => "フラット化・復元時に使うキー区切り文字（例: `.` / `/`）",
        "drop_empty" => "値が空のクエリパラメータを除外",
        "expression" => "JSONPath クエリ式（例: $.store.books[?(@.price < 50)].title）",
        "file_type" => ".gitignore または .dockerignore を選択",
        "flatten_arrays" => "配列要素も数値インデックス付きキーへ展開",
        "format_sql" => "バインド後の SQL を大文字キーワードで整形",
        "include_paths" => "各一致ノードの正規 JSONPath も出力",
        "mask_password" => "解析結果の DB パスワードをマスク表示",
        "max_tokens" => "chunk モード時の 1 チャンクあたり最大トークン数",
        "new_prefix" => "split モードでの分割先 CIDR プレフィックス長",
        "occurrences" => "RRULE 展開時に表示する次回予定の件数",
        "only_matched" => "パターンに一致したパスのみ出力",
        "overlap" => "連続チャンク間で重複保持するトークン数",
        "parent_cidr" => "contains モードで包含確認を行う親 CIDR",
        "range" => "SemVer 範囲式（例: ^1.2.3, ~1.4.0, >=1.0.0 <2.0.0）",
        "redirect_uri" => "任意の OAuth 2.0 リダイレクト URI",
        "scope" => "任意のスペース区切り OAuth スコープ",
        "source_tz" => "オフセット未指定の入力時刻に適用する IANA タイムゾーン",
        "stacks" => "入力が空のときに結合するテンプレート一覧（カンマ区切り）",
        "start_date" => "RRULE 展開の開始日（YYYY-MM-DD、空欄なら本日 UTC）",
        "strip_bodies" => "機密保護のためリクエスト/レスポンス本文も除去",
        "table_name" => "sql-insert 出力時に使用するテーブル名",
        "target_zones" => "カンマ区切りの IANA 対象タイムゾーン一覧",
        "transpose" => "出力前にテーブルの行と列を入れ替え",
        _ => return None,
    })
}

fn option_description_ko(key: &str) -> Option<&'static str> {
    Some(match key {
        "aad" => "선택적 추가 인증 데이터 (AES-256-GCM / ChaCha20-Poly1305)",
        "bcrypt_cost" => "Bcrypt 연산 비용 지수 (4..=15)",
        "bech32_hrp" => "Bech32 사람이 읽을 수 있는 접두사 (예: bc, tb, npub)",
        "bg_color" => "배경 Hex 또는 CSS 색상",
        "case_insensitive" => "대소문자를 구분하지 않고 일치",
        "check_format" => "format 어설션(email, uri, uuid, ipv4/v6 등) 검증",
        "comment" => "OpenSSH 공개키 끝에 붙일 선택적 주석",
        "compact" => "들여쓰기 없이 한 줄 압축 JSON 출력",
        "context_lines" => "각 차이 블록 앞뒤로 표시할 문맥 줄 수",
        "count" => "생성할 항목, 문단 또는 실행 시각 개수",
        "data_uri" => "Base64 출력을 data:<mime>;base64,... 형식으로 감싸기",
        "dedupe" => "중복 항목을 제거하고 고유 값만 유지",
        "encode_non_ascii" => "비 ASCII 문자도 &#xXXXX; 엔티티로 인코딩",
        "escape_ascii" => "출력 가능한 ASCII 문자도 함께 이스케이프",
        "exclude_ambiguous" => "혼동하기 쉬운 문자(0O1lI|) 제외",
        "expires_in_secs" => "누락 시 iat 및 exp = iat + N 자동 설정 (0은 비활성)",
        "fg_color" => "전경 텍스트 Hex 또는 CSS 색상",
        "filter" => "입력 JSON 문서에 평가할 jq 표현식",
        "height" => "이미지 또는 바코드 높이 (px)",
        "hmac_key" => "입력 시 HMAC(32바이트/64 Hex 시 BLAKE3 키 MAC) 계산",
        "ignore_array_order" => "비교 전 배열 순서를 무시하고 멀티셋으로 비교",
        "ignore_case" => "대소문자를 무시하고 항목 비교",
        "ignore_empty" => "빈 줄 건너뛰기",
        "ignore_whitespace" => "비교 전 각 줄 끝의 수평 공백 제거",
        "indent" => "들여쓰기 공백 수 (압축 모드에서는 0)",
        "info" => "애플리케이션 컨텍스트 문자열 (HKDF 전용)",
        "iterations" => "PBKDF2 반복 횟수 (또는 Scrypt log_n 10..=17)",
        "key" => "Hex 키·암호문 (또는 XOR 키, hex: 접두사 지원)",
        "key_length" => "파생 키 길이 (16..=128 바이트)",
        "kid" => "선택적 JWT / JWK 키 식별자 (kid)",
        "length" => "생성할 비밀번호 길이 또는 랜덤 바이트 길이",
        "level" => "압축 수준 1(가장 빠름) ~ 11(최대 압축)",
        "mask_secrets" => "SECRET, KEY, TOKEN, PASSWORD, DSN 포함 값 마스킹",
        "max_height" => "변환/정리 시 최대 픽셀 높이 (비율 유지)",
        "max_matches" => "대용량 로그에서 캡처할 최대 일치 항목 수 제한",
        "max_output_mib" => "압축 폭탄 방지를 위한 최대 해제 크기 상한 (MiB)",
        "max_width" => "변환/정리 시 최대 픽셀 너비 (비율 유지)",
        "mime_type" => "Data URI MIME 타입 (auto 자동 감지)",
        "minify" => "불필요한 공백을 제거하여 한 줄로 압축",
        "msg_id" => "standard-webhooks용 webhook-id 헤더 값",
        "multi_line" => "^ 및 $가 각 줄의 시작과 끝에 일치",
        "no_pad" => "끝부분 = 패딩 문자 제거",
        "number_lines" => "각 출력 줄 앞에 1. 줄 번호 추가",
        "padding" => "Base32 = 패딩 또는 Ascii85 <~ ... ~> 구분자 포함",
        "pattern" => "Rust 정규식 문법 (선형 시간 DFA 안전 실행)",
        "period" => "TOTP 시간 간격 초 (표준 30초)",
        "prefix" => "custom 프리셋 앞부분 접두사",
        "quote" => "custom 프리셋에서 각 항목을 감쌀 따옴표",
        "remove_empty" => "빈 줄 삭제",
        "replace_mode" => "치환된 텍스트 출력 (빈 문자열 치환/삭제 지원)",
        "replace_with" => "치환 템플릿 ($1, $name); 입력 시 치환 출력 자동 활성",
        "reverse" => "최종 결과의 줄 순서를 반전",
        "root_name" => "최상위 구조체, 클래스, 테이블 또는 인터페이스 이름",
        "salt" => "솔트 문자열 (hex: 접두사로 원시 바이트 지정 가능)",
        "secret" => "HMAC 시크릿, 서명 키(whsec_...) 또는 PEM 키",
        "security_audit" => "OWASP 응답 보안 헤더 감사 결과 포함 (HSTS, CSP, 쿠키 등)",
        "separator" => "custom 프리셋 항목 구분자",
        "shift" => "시저 암호 알파벳 이동량 (-25..=25)",
        "show_label" => "SVG 바코드 아래에 텍스트 레이블 표시",
        "signature_header" => "수신된 서명 헤더 값 (t=...,v1=..., sha256=... 등)",
        "sort" => "결과를 알파벳 순으로 정렬",
        "sort_keys" => "모든 JSON 객체 키를 재귀적으로 사전순 정렬",
        "suffix" => "custom 프리셋 뒷부분 접미사",
        "symbols" => "생성 비밀번호에 특수 기호 포함",
        "timestamp" => "선택적 고정 Unix 초 타임스탬프 (0은 현재 시각)",
        "trim" => "각 줄 또는 항목 앞뒤 공백 제거",
        "tz_offset_hours" => "고정 UTC 오프셋 시간 (예: 9는 KST, -5는 EST)",
        "tz_offset_minutes" => "추가 오프셋 분 (예: 30은 UTC+5:30)",
        "unique" => "중복 줄을 제거하고 고유한 줄만 유지",
        "uppercase" => "SQL 예약어 또는 16진수 다이제스트를 대문자로 출력",
        "url_safe" => "+ 와 / 대신 - 와 _ 사용",
        "verify_against" => "검증 모드용 PHC/Bcrypt 해시 또는 후보 비밀번호",
        "width" => "이미지 너비 (px) 또는 Hexdump 줄당 바이트 수",
        "wifi_ssid" => "입력 시 WIFI: 접속 QR 생성 (입력 텍스트가 Wi-Fi 비밀번호)",
        "auth_url" => "전체 인가 URL 생성을 위한 선택적 OAuth 2.0 인가 엔드포인트",
        "base_url" => "기본 URL(기존 경로 또는 쿼리 포함 가능)",
        "challenge" => "verify 모드에서 대조할 S256 code_challenge",
        "client_id" => "선택적 OAuth 2.0 client_id",
        "compare_with" => "WCAG 2.1 AA/AAA 명암비를 검증할 비교 색상(예: #FFFFFF)",
        "component_name" => "to-react-component 모드에서 생성할 React 컴포넌트 이름",
        "delimiter" => "평탄화 및 복원에 사용할 키 구분자(예: `.` 또는 `/`)",
        "drop_empty" => "값이 비어 있는 쿼리 파라미터 제외",
        "expression" => "JSONPath 쿼리 식(예: $.store.books[?(@.price < 50)].title)",
        "file_type" => ".gitignore 또는 .dockerignore 유형 선택",
        "flatten_arrays" => "배열 항목도 숫자 인덱스 키로 평탄화",
        "format_sql" => "바인딩된 SQL을 대문자 키워드로 자동 정렬",
        "include_paths" => "일치한 각 노드의 정규 JSONPath 경로 함께 출력",
        "mask_password" => "파싱 결과에서 데이터베이스 비밀번호 마스킹",
        "max_tokens" => "chunk 모드에서 청크당 최대 추정 토큰 수",
        "new_prefix" => "split 모드에서 분할할 대상 CIDR 프리픽스 길이",
        "occurrences" => "RRULE 전개 시 출력할 향후 일정 횟수",
        "only_matched" => "패턴과 일치한 경로만 출력",
        "overlap" => "인접 청크 사이에 유지할 겹침 토큰 수",
        "parent_cidr" => "contains 모드에서 포함 여부를 확인할 상위 CIDR",
        "range" => "SemVer 범위 식(예: ^1.2.3, ~1.4.0, >=1.0.0 <2.0.0)",
        "redirect_uri" => "선택적 OAuth 2.0 리다이렉트 URI",
        "scope" => "공백으로 구분된 선택적 OAuth 권한 스코프",
        "source_tz" => "오프셋 없는 입력 시간에 적용할 IANA 시간대(예: UTC, Asia/Seoul)",
        "stacks" => "입력이 비어 있을 때 조합할 기술 스택 템플릿(쉼표 구분)",
        "start_date" => "RRULE 전개의 선택적 시작일(YYYY-MM-DD, 비우면 오늘 UTC)",
        "strip_bodies" => "개인정보 보호를 위해 요청·응답 본문도 함께 비우기",
        "table_name" => "sql-insert 출력 시 사용할 대상 SQL 테이블 이름",
        "target_zones" => "쉼표로 구분된 대상 IANA 시간대 목록",
        "transpose" => "출력 렌더링 전에 표의 행과 열을 전치",
        _ => return None,
    })
}
