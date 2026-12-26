# FerKit 更新记录

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [0.1.0] · 待发布

### Added
- **AI Agent 时代四大支柱与全形态离线引擎**：面向 AI Coding Agent 的**离线隐私气闸 + 原生 Hooks**、**可执行确定性门禁与 SARIF 扫描**、**30 MiB 零依赖重型工具手**（内置 **162 个离线工具**、覆盖 **11 大分类**、含 **19 个双栏工具**）与 **120 Hz GPUI 视觉检视器交接**（5 语种，`gpui-kit 1.1.0`）；`ferkit mcp` 暴露全量 **167 个 MCP 工具** / `--mode router` **8 个紧凑元工具**（较全量减少 >95% 上下文 token）。
- **离线隐私气闸（Privacy Airlock）、原生 Hooks 与一键接入**：新增 `ferkit airlock seal|unseal|inspect|purge` 与 MCP `ferkit_airlock_seal` / `ferkit_airlock_apply`（AES-256-GCM 本地加密库将敏感凭证封存为 `__FK_<KIND>_<NN>__` 占位符，本地原子解封写盘，原始密钥在完整「读 → 改 → 写」闭环中永不进入 LLM 上下文）；新增 `ferkit hook install --client claude-code|cursor|git-pre-commit` 及 `check-tool-use`（`PreToolUse` 拦截直读 `.env*`/`*.har`/`*.pem`/`*.key` 并引导至 `ferkit_airlock_seal`）、`check-prompt`（`UserPromptSubmit` 防误贴）与 `pre-commit`（扫描暂存文件，发现问题退出码 `3`）；新增 `ferkit setup --client claude-code|cursor|codex|claude-desktop [--dir .] [--with-hooks] [--allow-dir ...] [--allow-write-dir ...] [--dry-run]` 一键接入。
- **可执行确定性门禁、仓库 SARIF 扫描与 120 Hz 视觉交接**：升级 `.ferkit/recipes/*.json` 为 **v2 Schema**（`description`、`when_to_use`、`inputs`、`assert`），内置配方扩充至 **9 个**（新增 `secret-leak-gate`）；`ferkit recipes run` 自动评估 `assert` 规则（支持 `--assert <EXPR>` 与 `--no-assert`，门禁失败返回 **退出码 `3`**），MCP `ferkit_pipeline` 支持 JSON 对象 `overrides`、`assertions`、`skip_assertions` 并返回结构化 `gate: { passed, results }`；新增仓库级 `ferkit scan [PATHS...] [--glob PATTERN] [--format text|json|sarif] [--include-pii] [-O report.sarif]`（输出 GitHub Code Scanning SARIF 2.1.0，发现问题退出码 `3`）；新增 `ferkit open [TOOL] [-f FILE...] [--right-file FILE] [--recipe NAME] [--recipes-dir DIR] [-o KEY=VAL] [--no-run] [--dry-run]`（省略 `TOOL` 时由 `SmartDetector` 自动识别格式并直达 `ferkit-gui`）。
- **Core API v2 与轻量子特性**：新增 `ToolInput::MultiFile` / `ToolInput::Directory` 一等公民输入、64 KiB 有界二进制魔数 `SmartDetector`、Pipeline 自动二进制附件透传与 `RecipeOverride` 参数覆盖；按领域与重依赖拆分轻量子特性（`table-data-core`/`parquet-viewer`、`file-docs-core`/`pdf-render`、`generate-media-core`/`avif`、`tiktoken`）。
- **CLI v2**：支持可重复 `-f`/`--file` 多文件与目录输入、`ferkit recipes list|run`（支持 `-o` 覆盖、`--opt-env` 环境变量密钥注入与 `--right`/`--right-file`）、`ferkit pipe` 双栏起头与二进制透传、`ferkit detect` 二进制文件识别与 `--apply`、流式输入、管道提前关闭处理、`-O`/`--out`、`--raw-binary`、`print-config`（含 Codex）与 Shell 自动补全。
- **MCP v2**：新增 `PathSandbox`（`--allow-dir` / `--allow-write-dir` 沙箱）、`.ferkit/recipes/` 接入 `prompts/list` & `prompts/get` 与 `ferkit_list_recipes`、`_meta.progressToken` 进度通知、非图片二进制 `EmbeddedResource` 附件、零依赖本地 Streamable HTTP（`--http`）、并发 `--jobs` 与非阻塞 `notifications/cancelled` 取消。
- **GPUI 桌面端与专用交互视图**：隔离多标签工作流与 **LRU 标签结果缓存回收**（保留最近 3 个活跃标签）、参数表单、配方导入导出、取消运行与可选草稿恢复；**脱敏本地执行历史回放**（最多 30 条，支持一键升格为 Pipeline 步骤）；Pipeline 自动加载 `.ferkit/recipes/*.json`；多文件附件条（如 `pdf-merge` 拖拽追加/排序/删除）；拖入二进制文件到非二进制工具时的后台智能识别与一键切换推荐横幅；`keycode-info` 实时按键捕获、虚拟化 JSON 树与 10 万行 CSV 表格；以及文件/图像/开发专用交互视图（压缩包目录树与选择提取、目录对比树、重复文件组、PDF 多页翻页、大 Markdown 分块目录、图像调色板/对比滑块/拖拽裁剪/水印控制/渐变阴影控制条、正则捕获组表与回跳、Cron 构建器、十六进制文件对比、结构化 Diff 变更列表与 Breaking 筛选）。
- **官方 Agent Skill、集成边界指南与开箱即用配方**：新增标准 Agent Skill（`skills/ferkit/SKILL.md`，可直接安装至 Claude Code / Cursor / Codex / Antigravity）、Agent 集成/气闸/配方指南（`docs/AGENT_GUIDE.md`）以及 **9 个**覆盖密钥泄漏门禁（`secret-leak-gate`）、OpenAPI 破坏性变更门禁、HAR 脱敏排查、`.env` 安全审计、JSON5 修复转类型、日志清洗聚合、CSV 去重画像、载荷解码格式化与文档脱敏的项目级 v2 配方（`.ferkit/recipes/*.json`）。
- **工程规范、API 契约与社区治理固化**：落地裁剪自 Google Rust Style Guide 的 [docs/RUST_STYLE_GUIDE.md](./docs/RUST_STYLE_GUIDE.md)、[AGENTS.md](./AGENTS.md)、`clippy.toml` 禁用方法门禁与零依赖单模块导入守卫 `scripts/check-style.py`（接入三端 CI），将 5 个非叶 `mod.rs` 工具实现迁至独立叶模块、补齐 `ferkit-core` 公开 API 契约与显式 Pipeline 捕获；补全 `.github/release.yml` 分类发版说明、Issue 模板（含 `config.yml` 与 `feature_request.yml`）、双语 README 生产化门面改版，并扩展 `scripts/verify-install.py` 端到端覆盖 Airlock、Recipe 门禁退出码 `3`、Hook、SARIF 扫描、`setup` 与 `open` 冒烟校验。
- **工程保障与分发**：新增上游差异回归矩阵（`differential_regressions.rs`）、7 场景 120 Hz 前台 `frame-bench`、macOS/Windows/Linux 三端安装包演练与启动验证、更新检查默认关闭、Homebrew/Scoop/Winget 清单模板与 `scripts/update-manifests.py`，以及可选 Apple Developer ID 签名公证与 Windows Authenticode 代码签名钩子。

### Security
- 禁止图片/二维码等工具把文本输入隐式当作本地文件路径读盘，统一改用显式 `--file` / `ToolInput::File` 并施加字节上限。
- 为 DOCX 与 XLSX/ODS 解析增加 ZIP 条目数与未压缩总字节预检，拦截解压炸弹；为 `.tar.zst` 增加解压炸弹防护，并为 `unpivot`、目录清单与单文件扫描补齐资源上限。
- 强化草稿持久化体积限制与配置文件 `0600` 权限保护，敏感参数永不落盘。
- MCP v2 新增 `PathSandbox`（默认零本地读盘，`--allow-dir` 规范化路径防御 `..` 与符号链接逃逸，`--allow-write-dir` 原子写盘并诚实翻转 `readOnlyHint`）。
- 本地 Streamable HTTP（`ferkit mcp --http`）强制回环绑定，校验 `Origin` 头防 DNS 重绑定，并限制 session 数量上限。
- CLI `ferkit recipes run --opt-env` 支持通过环境变量注入密钥，避免敏感参数落入命令行历史。
- Privacy Airlock 使用 AES-256-GCM 本地加密库存储封存映射，`ferkit_airlock_seal` 永不返回原始密钥，`ferkit_airlock_apply` 本地原子解封并仅返回 `{ written_to, byte_len, sha256, restored_count, unresolved_tokens }`；配合 `PreToolUse`/`UserPromptSubmit`/`git pre-commit` 钩子防止密钥泄露至 LLM 上下文或 Git 仓库。

### Changed & Fixed
- 修复 `skills/ferkit/SKILL.md` 中 `ferkit_pipeline` 的 `overrides` 参数契约错误（由无效数组 `["key=val"]` 修正为 MCP 实际要求的 JSON 对象 `{"1.strip_bodies": false, "target": "typescript"}`），并同步更新 `README.md`、`README.zh-CN.md` 与 `docs/AGENT_GUIDE.md` 全面对齐 AI Agent 时代四大支柱与全部新增 CLI/MCP 契约。
- **MCP 服务端模块化拆分**：将 3,910 行的 `crates/ferkit-cli/src/mcp.rs` 重构为 `crates/ferkit-cli/src/mcp/` 下 10 个高内聚子模块，提升可维护性与测试隔离度。
- **两轮零功能删减体积瘦身**：`parquet-viewer` 移除 Apache Arrow 依赖栈改用纯 Rust `parquet` 原生 API；移除 `gpui-kit` 的 `tree-sitter-sql` 依赖（-12.74 MB）；新增 `all-tools` 特性并让 `ferkit-cli`/`ferkit-gpui` 默认将 `tiktoken`（5.14 MB 词表）与 `avif`/`rav1e`（~1.5 MB 编码器）转为可选特性（支持 `--features tiktoken|avif|full-codecs` 按需编入）；升级 `[profile.release]` 为 `opt-level = "s"` + `lto = "fat"` + `strip = true`，单架构 arm64 发布产物由 `ferkit` CLI 54 MiB / `ferkit-gui` 92 MiB 降至 **30 MiB / 50 MiB**（-44% / -46%），全部 162 个工具完整保留，64 KiB `SmartDetector` 中位数提速至 `0.885 ms`。
- 修复 `pipeline_canvas.rs` 中项目配方增多时 `Saved Recipes / Project Recipes` 垂直溢出挤压活跃 `Recipe Steps` 并顶出底部 `Equivalent CLI` 的布局问题；修复 `bench_set_palette_query` 仅改输入文本未同步刷新 `palette_results` 的问题，并新增 `#[cfg(feature = "frame-bench")]` 隔离截图模式 `--capture-shots <DIR>`（生产构建零开销）。
- 修复 `secret-scan` 中 `db-uri-password` 正则吞掉 JSON 尾部引号与逗号的边界问题，并补充回归测试。
- 重构 `pdf-split` 为按需抽取目标页及可达间接对象，消除多页拆分时的整本克隆放大，并补齐多页 JPEG 预览图。
- 核心工具深度升级：`code-format` JS/CSS 接入 `oxc` / `malva`、`image-compress` 新增纯 Rust PNG 降色型与量化逼近 `target_bytes`、`image-watermark` 升级为逐字符字体回退、`svg-optimize` 清理冗余默认属性与空 `<g>`、`code-diff` 扩展 Python 与 Go、`archive-inspect` 新增 `.tar.zst`、`cjk-text` 扩充歧义短语词库。
- 完善桌面端 5 语种 i18n 覆盖与渲染/交互性能优化，修复 `curl-parse` 多字节 UTF-8 字符边界切分、文件加载覆盖另一标签、双栏对比读取占位提示、执行失败后仍显示旧结果等问题。
