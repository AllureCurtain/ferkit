# FerKit (`ferkit`)

[English](./README.md) | **简体中文**

**面向 AI Coding Agent 的离线隐私气闸（Privacy Airlock）、确定性验证门禁、30 MiB 零依赖重型工具手与 120 Hz 视觉检视器** — 底层由 162 个纯 Rust 离线工具驱动。

**MIT / Apache-2.0 开源 · macOS / Windows / Linux · `#![forbid(unsafe_code)]` · 100% 离线零遥测 · CLI + MCP + GPUI 三形态**

<p align="center">
  <img src="./assets/screenshots/01-openapi-diff-dark.png" alt="FerKit GPUI 桌面端 — OpenAPI 3.0 破坏性变更对比（暗色主题）" width="900" />
</p>

## 为什么在 AI Agent 时代需要 FerKit？

1. **Offline Privacy Airlock + 原生 Hooks（离线隐私气闸与拦截钩子）**：通过 AES-256-GCM 本地密钥库与 `zeroize` 内存擦除，将 `.env*`、`*.har`、`*.pem`、`*.key` 与 PII 日志中的敏感凭证确定性封存为 `__FK_<KIND>_<NN>__` 占位符（`ferkit_airlock_seal` / `ferkit_airlock_apply` + `ferkit airlock`）；配合原生 `PreToolUse`、`UserPromptSubmit` 与 `git pre-commit` 钩子（`ferkit hook`），自动拦截直读或误贴，确保**原始密钥在整个「读取 → 编辑 → 写回」闭环中永不进入 LLM 上下文**。
2. **Executable Deterministic Gates & SARIF Scan（可执行确定性门禁与仓库扫描）**：支持 [`.ferkit/recipes/*.json`](./.ferkit/recipes/) v2 配方（**9 个开箱即用配方**，含 `openapi-breaking-gate` 与 `secret-leak-gate`）内置 `assert` 断言规则，MCP 返回结构化 `gate: { passed, results }`，CLI/CI 失败返回 **退出码 `3`**；同时提供仓库级 `ferkit scan` 输出 GitHub Code Scanning **SARIF 2.1.0** 报告。
3. **30 MiB 零依赖重型工具手（162 个离线工具）**：单个 **30 MiB** 纯 Rust 二进制为 Claude Code、Cursor、Codex、Claude Desktop 提供字节级确定性能力（`ferkit setup --client ... --with-hooks` 一键接入、`ferkit mcp --mode router` 仅暴露 **8 个紧凑元工具**对比 167 个全量工具省 95%+ 上下文、`PathSandbox` 最小权限沙盒），无需安装 Python、Node、`jq` 或 ImageMagick。
4. **120 Hz 视觉检视器无缝交接（`ferkit open`）**：直接从 CLI 或 Agent 会话一键将自动识别格式的文件、双栏 OpenAPI/代码 Diff、10 万行 CSV 或项目配方交接至 **50 MiB** 120 Hz GPUI 桌面端进行可视化审阅。

### 能力边界：FerKit 做什么 vs. 交给 LLM 做什么

| 维度 | 交给 **FerKit** | 交给 **LLM 推理** |
| :--- | :--- | :--- |
| **本地敏感文件**（`.env*`、`*.har`、`*.pem`、`*.key`、PII 日志/CSV、PDF） | AES-256-GCM 气闸封存为 `__FK_<KIND>_<NN>__`、Hook 拦截直读、本地原子解封写盘 | 在*已封存文本*上安全编辑与推理，全程零接触原始密钥 |
| **可执行验证门禁与密钥扫描** | 执行 `.ferkit/recipes/*.json` v2 `assert` 门禁与 `ferkit scan`（SARIF 2.1.0，退出码 `3`） | 排查门禁失败原因并实施代码或契约修复 |
| **字节级确定性转换**（Base64/URL/Hex、哈希、HMAC、JSON5 修复、`jq`） | 严格遵循 RFC 的确定性输出，零幻觉 | 判断*应该用哪个*工具或查询表达式 |
| **结构化与二进制文件**（OpenAPI YAML、CSV/Excel/Parquet、PDF、图像） | 30 MiB 零依赖原生 Rust 解析、Diff 与数据画像 | 解释变更的业务影响或异常根因 |
| **复杂可视化检视** | 通过 `ferkit open` 无缝交接给 120 Hz GPUI 桌面端 | 总结结论并提出下一步方案 |
| **联网与开放式语义任务** | 刻意不做（严格离线，永不发起外网请求） | 架构设计、代码重构、文案写作、联网调研 |

> 完整的 Privacy Airlock 工作流、Hooks 配置、MCP/CLI 集成策略与 9 个内置配方手册请见 [Agent 集成、气闸与配方指南（`docs/AGENT_GUIDE.md`）](./docs/AGENT_GUIDE.md) 及 [官方 Agent Skill（`skills/ferkit/SKILL.md`）](./skills/ferkit/SKILL.md)。

### 单一核心引擎（`ferkit-core`），三种原生形态

- **Unix 管道友好的 CLI（`ferkit`）**：支持 `ferkit setup` 一键接入 Agent、`ferkit airlock seal|unseal|inspect|purge`、`ferkit hook install|check-tool-use|check-prompt|pre-commit`、`ferkit scan`（text/JSON/SARIF 2.1.0，退出码 `3`）、`ferkit open`（CLI/Agent → GPUI 视觉交接，省略工具名时通过 `SmartDetector` 自动识别）、`ferkit recipes list|run`（v2 `assert` 门禁与退出码 `3`、`--assert`、`--no-assert`、`-o` 覆盖、`--opt-env` 注入密钥）、`ferkit pipe`（双栏起头与二进制透传）、`ferkit detect -f <file> --apply`、`stdin`/`stdout` 原始二进制管道、可重复 `-f`/`--file` 多文件与目录输入、`--right`/`--right-file`、`-O`/`--out <FILE>`、`--raw-binary`、`ferkit mcp print-config`、Shell 补全（`zsh|bash|fish`）、`--output json` 与 `FERKIT_LOG=info|debug`。
- **AI Coding Agent 原生 MCP Server（`ferkit mcp`）**：基于 JSON-RPC 2.0 `stdio` 或零依赖本地 Streamable HTTP（`--http 127.0.0.1:8787`，仅回环绑定 + `Origin` 校验 + session 数量上限）暴露全部 **162 个原子工具 + `ferkit_pipeline` + `ferkit_detect` + `ferkit_list_recipes` + `ferkit_airlock_seal` + `ferkit_airlock_apply`（共 167 个工具）**；支持 **`--mode router`**（仅 **8 个紧凑元工具**，含 JSON 对象 `overrides`、`assertions`、`gate: { passed, results }` 与零泄漏气闸）、**`--profile <core|web|crypto|data|docs|minimal|full>`**、**`--categories`**、**`PathSandbox`**（默认零本地读盘；按需启用 `--allow-dir` 只读白名单与 `--allow-write-dir` 原子写盘并返回 SHA-256）、`.ferkit/recipes/` 接入 MCP `prompts/list` & `prompts/get`、`_meta.progressToken` 进度通知、非阻塞 `notifications/cancelled`、`EmbeddedResource` + 去重 `ImageContent`，以及 `ferkit mcp print-config --client claude-code|cursor|claude-desktop|codex|generic`。
- **GPUI + GPUI Kit 1.1 桌面端（`ferkit-gui`）**：支持 **5 语言**（中/繁/英/日/韩）与跨语言模糊搜索、设置面板（`Cmd+,`/`Ctrl+,`）、星标收藏（`★`）与最近使用、独立多标签缓冲区与 **LRU 结果缓存回收**（保留最近 3 个活跃标签）、**脱敏本地执行历史回放**（30 条，一键升格为 Pipeline 步骤）、**19 个双栏对比视图**与原生虚拟滚动 Diff、智能 **Swap & Flip**、文件拖拽与多文件附件条及后台二进制智能识别、**专用交互视图**（压缩包目录树与提取、目录对比树、重复文件组、PDF 翻页、大 Markdown 分块目录、调色板、图像对比滑块/裁剪/水印、正则捕获组表、Cron 构建器、十六进制对比、结构化 Diff Breaking 筛选、实时按键捕获、虚拟化 JSON 树、10 万行 CSV 表格）、自动加载 `.ferkit/recipes/*.json` 的可视化 Pipeline 编排器、亮暗主题与零轮询全局热键剪贴板识别。

## 桌面端实景展示（Desktop Showcase）

| OpenAPI 3.0 破坏性变更对比（暗色） | 可视化 Recipe Pipeline 与 `.ferkit/recipes/`（暗色） |
| :---: | :---: |
| ![OpenAPI 3.0 Diff](./assets/screenshots/01-openapi-diff-dark.png)<br>双栏 OpenAPI 3.0 兼容性对比 + 结构化 `2 breaking` 变更列表（`1.83 ms`）。 | ![Recipe Pipeline](./assets/screenshots/02-pipeline-recipes-dark.png)<br>加载项目配方 `env-security-audit`，展示步骤卡片、8 个 `.ferkit/recipes/` 芯片、等价 `ferkit pipe` 命令与实时脱敏 JSON。 |
| **JSON 树交互视图（暗色）** | **亮色主题 `Cmd+K` 命令面板模糊搜索** |
| ![JSON Tree](./assets/screenshots/03-json-tree-dark.png)<br>左栏语法高亮源码 + 右栏虚拟化树形浏览与 `Select / Pointer / JSONPath / Copy value` 快捷操作。 | ![Light Command Palette](./assets/screenshots/04-light-command-palette.png)<br>亮色主题下 `Cmd+K` 搜 `diff` 实时命中 39 项并高亮匹配字符，背景为 CSS Color & WCAG 预览。 |

## 快速上手

### 1. 一键接入 Agent、隐私气闸、原生 Hooks 与确定性门禁

一条命令完成 Claude Code、Cursor、Codex 或 Claude Desktop 接入 — 自动配置 **8 元工具 MCP Router 模式**、[`skills/ferkit/SKILL.md`](./skills/ferkit/SKILL.md)、`PathSandbox` 与可选隐私拦截钩子：

```bash
# 一键接入（claude-code | cursor | codex | claude-desktop）
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# 或单独安装 PreToolUse / UserPromptSubmit / git pre-commit 钩子
ferkit hook install --client claude-code --dir .
ferkit hook install --client git-pre-commit --dir .

# 或输出原始 MCP 配置 / 启动本地 Streamable HTTP MCP
ferkit mcp print-config --client claude-code --mode router --allow-dir ./fixtures --allow-write-dir ./tmp/ferkit-out --recipes-dir .
ferkit mcp --http 127.0.0.1:8787 --mode router --recipes-dir .
```

```json
{
  "mcpServers": {
    "ferkit": {
      "command": "ferkit",
      "args": ["mcp", "--mode", "router"]
    }
  }
}
```

在 CLI、CI 或 MCP 中直接使用**可逆隐私气闸**、**可执行配方门禁**、**仓库 SARIF 扫描**与 **120 Hz 视觉交接**：

```bash
# 将密钥封存为 __FK_<KIND>_<NN>__ 占位符（AES-256-GCM 本地库），编辑完成后本地解封写盘
ferkit airlock seal -f .env.local --dotenv-keys --include-pii -O .env.sealed
ferkit airlock unseal -f .env.sealed --session <ID> -O .env.local
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>

# 查看并运行仓库内置的全部 9 个 v2 项目级配方（门禁失败返回退出码 3）
ferkit recipes list --dir .
ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit recipes run secret-leak-gate -f config.json
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=ApiResponse

# 仓库级密钥扫描，输出 GitHub Code Scanning SARIF 2.1.0（发现问题返回退出码 3）
ferkit scan . --format sarif -O ferkit-secrets.sarif

# 交接至 120 Hz GPUI 视觉检视器（省略工具名时由 SmartDetector 自动识别）
ferkit open -f capture.har
ferkit open openapi-diff -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
```

> 全部 **9 个 v2 配方**（`secret-leak-gate`、`openapi-breaking-gate`、`har-triage`、`env-security-audit`、`json-to-rust-types`、`log-incident-triage`、`csv-clean-profile`、`payload-decode-format`、`doc-sanitize`）的详细用法见 [`docs/AGENT_GUIDE.md`](./docs/AGENT_GUIDE.md)。支持 `--assert <EXPR>` / `--no-assert` 定制门禁断言；涉及密钥的参数请始终通过 `--opt-env [step|tool-id.]key=ENV_VAR` 注入，避免落入 shell 历史或 Git。
>
> 若使用 `--mode all`，可通过 `--profile <core|web|crypto|data|docs|minimal|full>` 或 `--categories <slugs>` 裁剪暴露范围。MCP 默认单工作线程，需并行执行可传 `--jobs 4`（1–8；待处理队列上限 32，繁忙时返回 `-32000`）。

### 2. CLI、代码生成、Webhook 验签与管道工作流

```bash
# 查看全部 162 个已注册工具与分类，或查看单个工具的 JSON Schema 描述
cargo run -p ferkit-cli -- tools list
cargo run -p ferkit-cli -- tools describe json-schema-gen

# 双栏 JSON 语义 Diff（生成 RFC 6902 JSON Patch）
cargo run -p ferkit-cli -- run json-diff '{"a":1,"b":2}' --right '{"a":1,"b":3,"c":4}' -o format=json-patch

# 多文件与目录输入：可重复传 -f/--file，或直接传入目录
cargo run -p ferkit-cli -- run pdf-merge -f a.pdf -f b.pdf -O merged.pdf
cargo run -p ferkit-cli -- run duplicate-files -f ./assets

# 64 KiB 有界二进制文件魔数检测并一键 --apply 执行最高置信度工具
cargo run -p ferkit-cli -- detect -f ./archive.tar.zst --apply

# 从任意 JSON 载荷一键推导带 #[serde(rename)] 的 Rust 结构体
cargo run -p ferkit-cli -- run json-schema-gen -o target=rust-serde -o root_name=PaymentEvent \
  '{"orderId":"ord_01","type":"checkout.paid","amountCents":4900}'

# 64KB 常量内存流式计算大文件 SHA-256 / 国密 SM3，使用 -n 抑制尾部换行
cargo run -p ferkit-cli -- -n run hash --file ./Cargo.lock -o algorithm=sha256

# 本地校验 Stripe Webhook 签名头（常量时间比对，通过环境变量注入密钥）
cargo run -p ferkit-cli -- run webhook-verify -o provider=stripe --opt-env secret=STRIPE_WEBHOOK_SECRET \
  '{"id":"evt_1","type":"checkout.session.completed"}'

# 生成二维码 PNG 并直接写出二进制文件，或以原始二进制字节直出 stdout
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri -O qr.png
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri --raw-binary > qr.png

# 管道工作流：步骤间自动透传二进制附件，或以双栏工具起头（--right/--right-file）
cargo run -p ferkit-cli -- pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"
cargo run -p ferkit-cli -- pipe "json-diff format=json-patch | json-format" '{"a":1}' --right '{"a":2}'

# 生成 Zsh / Bash / Fish 自动补全脚本
cargo run -p ferkit-cli -- completions zsh > ~/.zfunc/_ferkit
```

> 注：`-f`/`--file` 可重复传参或指向目录；`-o key=value`（`recipes run` 还支持 `1.key=val` / `tool-id.key=val`）用于设置工具选项；`--opt-env key=ENV_VAR` 通过环境变量注入密钥；`-O <FILE>` / `--out <FILE>` 将结果直写文件；`--raw-binary` 将原始二进制字节直出 stdout；`ferkit detect -f <file> --apply` 支持 64 KiB 魔数检测并一键执行最高置信度工具。

### 3. 启动 GPUI 桌面应用（`ferkit-gui`）或打包 macOS `FerKit.app`

```bash
# 开发态直接启动 GPUI 桌面端
cargo run -p ferkit-gpui

# 一键编译 LTO Release 并生成原生 Retina 应用包与 DMG（默认在双目标可用时构建 Universal Binary）
./scripts/bundle-macos.sh
open dist/FerKit.app

# 可选：Developer ID 签名 + 公证（需提前配置 notarytool keychain profile）
FERKIT_CODESIGN_IDENTITY="Developer ID Application: ..." \
FERKIT_NOTARY_PROFILE="ferkit-notary" ./scripts/bundle-macos.sh
```

桌面端核心快捷键与交互（macOS 使用 `Cmd` / `Option`，Windows/Linux 使用 `Ctrl` / `Alt`）：
- `Cmd+K` / `Ctrl+K`：呼出 162 工具模糊搜索命令面板（`↑` / `↓` 滚动跟随、`Enter` 打开、`Esc` 关闭，命中字符高亮）
- `Cmd+T` / `Cmd+W`：新建独立缓冲区与独立选项状态的标签页 / 关闭当前标签页
- `Cmd+O` / `Cmd+S` / **拖拽文件入窗口**：打开或拖拽本地文本/二进制文件（`ToolInput::File`；双栏工具支持一次拖入 2 个文件；`pdf-merge` 等多文件工具提供**多文件附件条**支持拖拽追加/排序/删除，不把大 Base64 塞进编辑器）；将二进制文件拖入非二进制工具时会触发后台智能识别并弹出**一键切换推荐横幅**；根据输出语言自动匹配扩展名后台异步保存输出
- **智能 `Swap & Flip`**：在成对工具（如 `base64-encode` ↔ `base64-decode`、`markdown-html` ↔ `html-to-markdown`）或带方向选项工具上点击即可将输出回填输入并自动翻转方向；双栏对比工具一键 `Swap L⇄R`
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`：复制输出 / 清空当前输入输出（双栏模式同时清空左右两侧） / 刷新剪贴板智能识别
- `Cmd+Shift+D` / `Ctrl+Shift+D`：切换暗色（Dark）与亮色（Light）主题（与窗口位置/尺寸、侧边栏宽度/折叠、分栏比例、收藏夹、流水线参数及过滤密钥后的非敏感工具选项一并后台防抖原子写盘到 OS 配置目录：macOS 为 `~/Library/Application Support/ferkit/state.json`，Windows 为 `%APPDATA%\ferkit\state.json`，Linux 为 `~/.config/ferkit/state.json`）
- `Cmd+,` / `Ctrl+,`：打开设置面板（语言切换、主题、剪贴板自动识别开关、全局唤醒热键开关与预设、清空最近使用、重置工具默认选项）
- `Cmd+Enter` / `Ctrl+Enter`：立即执行当前工具或流水线
- `Option+Space`（macOS/Linux）/ `Ctrl+Alt+Space`（Windows，可在设置中调整）：零轮询事件驱动全局热键唤醒窗口并按设置刷新剪贴板 **Smart Detection** 推荐横幅

### 桌面工作区与专用交互视图

- 首次启动的「使用指南」可从标题栏重新打开，显示当前工具的示例和参数说明。设置支持自定义全局唤醒键。
- 标签各自保留编辑器、撤销历史、工作流步骤和执行结果，并启用 **LRU 标签结果缓存回收**（保留最近 3 个活跃标签缓存）。关闭含编辑内容的标签前会提示。**脱敏本地执行历史回放**最多保留 30 条记录，支持一键回放或升格为 Pipeline 步骤。可在设置中启用「恢复草稿和光标位置」，编辑过的文本会明文写入本机 `state.json`，默认关闭，关闭后下次保存配置会移除草稿。
- 双栏可拖入两份文件。超过 16 MiB 的文本以附件加载，界面仅显示前 16 KiB 预览，执行比较时后台按块读取完整 UTF-8 文本。编辑预览会解除附件关联。
- 运行期间可查看耗时、流水线步骤进度并点击「取消」。工具在下一处取消检查停止，过期结果会被丢弃。
- 在工作流步骤点击「参数」使用表单，也可直接输入 `key=value`；Pipeline 画布会自动加载 `.ferkit/recipes/*.json` 项目配方。配方以 JSON 导入新标签，导出时过滤 Schema 标为敏感的参数。
- **专用交互视图**：
  - **文件 / 文档**：压缩包目录树与选择提取、目录对比树、重复文件组、PDF 翻页预览、大 Markdown 分块目录。
  - **图像 / 设计**：调色板色块、图像对比滑块与缩放、拖拽裁剪、水印定位/透明度/边距控制、渐变/阴影预设控制条。
  - **开发 / 对比**：`regex-test` 捕获组表与回跳、`cron-explain` 预设与字段构建、`file-compare` 十六进制差异导航、`code-diff` / `openapi-diff` / `yaml-diff` 结构化变更与 Breaking 筛选、`keycode-info` 实时按键捕获、虚拟化 JSON 树与 10 万行 CSV 表格。

## 内置 11 大分类 · 162 个离线工具一览

<details>
<summary><strong>点击展开全部 11 大分类 162 个内置离线工具（含 19 个双栏对比工具）</strong></summary>

| 分类 | 内置工具 ID |
| :--- | :--- |
| **JSON & Data Formats (19)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (RFC 9535 JSONPath：`$..`/`[*]`/切片/过滤与路径列表) · `json-repair` (修复 JSON5/LLM/Python 字典与注释/单引号/尾逗号) · `json-flatten` (扁平化/嵌套还原/体积占比分析) · `json-patch-apply` (RFC 6902 原子 Patch / RFC 7396 Merge Patch，失败不污染原文档) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (MsgPack / CBOR / Protobuf Wire 无 Schema 解码) · `json-schema-gen` (推导 Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` (`.env` ↔ JSON/YAML/TOML/Export/Docker + 脱敏) · `json-diff` (双栏语义 JSON Diff & RFC 6902 Patch) · `json-schema-validate` (双栏 Draft 4~2020-12 离线 Schema 校验，修复 `uniqueItems` 键序误判) · `table-convert` (表格 ↔ MD/ASCII/Unicode/HTML/SQL INSERT/CSV/TSV/JSON/LaTeX + Excel 剪贴板与行列转置) · `php-serialize` (PHP `serialize()`/数组 ↔ JSON) · `i18n-convert` (Android XML / iOS `.strings` / Gettext `.po` / JSON 互转) · `jsonl-convert` · `json-tree` · `json-mock` · `yaml-diff` |
| **Auth, Hashing & Certs (17)** | `x509-decode` (PEM 证书链 / DER SSL 解析) · `asn1-decode` (基于 `asn1-rs` + `oid-registry` 的递归 ASN.1 BER/DER TLV 与 X.509 OID 解码) · `ssh-key` (OpenSSH 公钥/`known_hosts` 指纹、Randomart 与 RFC 4716) · `jwt-decode` (防算法混淆验签) · `jwt-sign` (12 算法 JWT 签发) · `saml-decode` (SAML 2.0 URL+Base64+Deflate 解码与声明提取) · `oauth-pkce` (OAuth 2.0 PKCE S256 生成/派生/校验与授权 URL) · `secret-scan` (离线扫描并脱敏 AWS/GitHub/Stripe/JWT/私钥等敏感凭证) · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, 国密 SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, 识别, HMAC, 流式哈希) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / 国密 SM4-CBC，CBC 拒绝非空 AAD，`zeroize` 擦除密钥缓冲) · `totp` (RFC 6238 TOTP 与 RFC 4226 HOTP、`otpauth://totp/` & `otpauth://hotp/` 生成/解析) · `webhook-verify` (Stripe/GitHub/Slack/Standard Webhooks 常量时间验签) · `keygen` (Ed25519/ECDSA/RSA 密钥对) · `pem-jwk` (PEM ↔ JWK/JWKS & CSR) · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (21)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd & Zip-Bomb 防护) · `base64-encode` · `base64-decode` (Data URI & MIME 嗅探) · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` (完整 HTML5 命名/数字/十六进制实体解码) · `unicode-escape` · `unicode-unescape` · `string-escape` (JSON/Shell/SQL) · `base-codec` (Base32/58/62/Ascii85/Bech32/Bech32m) · `text-binary` (二进制/十进制/Hexdump/端序翻转) · `classic-cipher` (ROT13/47/Caesar/XOR/Morse/NATO) · `punycode-qp` (IDNA/QP RFC 2045/RFC 2047) · `byte-codec` (Protobuf Varint/ZigZag、Base45、Rust/C/Python 字节数组、Data URI 检视) · `email-inspect` (RFC 5322 / MIME `.eml` 解析与邮箱规范化) · `cookie-parse` (RFC 6265 `Cookie` / `Set-Cookie` 解析审计与构建) · `charset-convert` |
| **Network, URL & HTTP (15)** | `curl-parse` (cURL → JSON/`fetch`/`reqwest`/`requests`/`go-http`/`java-okhttp`/`kotlin`/`swift`/`axios`/`php`/`csharp` 共 11 目标) · `url-parse` · `url-build` (键值/JSON 构建排序编码 URL) · `ip-cidr` (IPv4/IPv6 子网计算) · `ip-subnet-split` (CIDR 等分划分子网、重叠检测与包含判断) · `http-status` · `http-headers` (Cookie 提取 & OWASP 安全头审计) · `user-agent` · `url-defang` (IOC Defang/SafeLinks/UTM 清理) · `net-lookup` (IPv4 转换/IP 段归并/ULA/MAC OUI/MIME/端口) · `har-sanitize` (HAR 抓包敏感信息脱敏与慢请求分析) · `db-conn-str` (Postgres/MySQL/Redis/Mongo/SQLite 连接串解析与构建) · `dns-records` (SPF/DMARC/DKIM/CAA 解析、IP→PTR 与 DMARC 生成) · `openapi-diff` · `phone-format` (国际/本地电话号码解析、地区识别与 E.164/RFC3966 格式化) |
| **Text, Regex & Diff (18)** | `text-diff` (Histogram/Myers) · `text-similarity` (双栏 Levenshtein/Dice/Jaccard/余弦相似度) · `regex-test` (实时高亮与替换，线性时间防 ReDoS 退化) · `glob-test` (`.gitignore` / Glob 路径通配符批量测试) · `log-parse` (Nginx/Logfmt/NDJSON 日志解析与聚合) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` (盘古中英加空格、全/半角、人民币财务大写、词组级简繁互转与脚本统计) · `llm-token` (离线启发式估算或 `tiktoken` 精确 BPE 计数、可配置单价/上下文窗口与重叠分块) · `list-compare` (双栏集合运算) · `list-convert` (批量转 SQL `IN`/JSON/YAML/Rust/Python/Go) · `text-extract` (离线提取 IOC/URL/Email/哈希/JWT/UUID) · `text-clean` (去 ANSI、PII 脱敏、去零宽字符) · `unicode-inspect` · `file-compare` · `code-diff` (7 语言结构化 Diff：Rust/JS/TS/TSX/JSON/Python/Go) |
| **SQL, XML, Markdown & Dev (24)** | `sql-format` · `sql-bind` (双栏 MyBatis/JDBC `?`/`$1`/`:param` SQL 参数绑定与格式化，严格校验数值字面量并输出 warning) · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` (HTML/SVG → React JSX/TSX 组件、SVG 压缩与 CSS Data URI) · `code-format` (JS/TS/JSX/TSX `oxc`、CSS/SCSS `malva` 及 HTML 格式化) · `semver-tool` (SemVer 2.0.0 解析/升级/排序/npm & Cargo 范围匹配) · `env-diff` (双栏 `.env` 配置对比与密钥脱敏) · `docker-compose` (`docker run` ↔ `compose.yaml`) · `color-convert` (`#HEX`/RGB/HSL/OKLCH/CMYK、Tailwind 50–950 色阶与双色 WCAG AA/AAA 对比度) · `number-base` · `chmod-calc` · `math-bitwise` (公式/位运算/IEEE-754/单位换算) · `cheatsheet` (15 主题离线速查：Git/Docker/K8s/jq/Nginx/Vim/tmux/SQL/Markdown/Regex/HTTP/Chmod/Cron/ASCII/ANSI) · `xml-query` · `text-template` · `sql-transpile` · `keycode-info` · `benchmark` (多组耗时均值/中位数/标准差/P95/P99 对比) · `git-log-format` · `git-branch-name` · `package-diff` (双栏 Cargo/npm 依赖差异) · `human-readable` (数字/字节/时长/单位格式化与反向解析) |
| **Time & Cron (5)** | `timestamp` (秒/毫秒/微秒/纳秒/ISO-8601、批量转换与时间差值) · `timezone-convert` (基于 IANA 数据库的全球时区与夏令时转换) · `cron-explain` (5 段 Unix & 6/7 段 Quartz/AWS Cron) · `duration-sla` (ISO-8601/人类时长、SRE SLA 停机预算与传输带宽 ETA) · `ical-tool` (RFC 5545 `.ics` 日历解析、`RRULE` 展开与事件生成) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7 / ULID / NanoID / KSUID / Snowflake / ObjectId) · `id-inspect` · `password-gen` (强密码/Token/BIP-39 中英文助记词/熵审计) · `qr-generate` (Unicode/SVG/PNG/Wi-Fi、Logo/配色/圆角) · `qr-decode` · `barcode-gen` (Code 128 / Code 39 / EAN-13 / EAN-8 / UPC-A / Data Matrix) · `svg-placeholder` · `image-inspect` (基于 `kamadak-exif` 的真实 EXIF/GPS/方向/曝光读取、ICC 色彩分析、元数据剥离/缩放与 AVIF 导出) · `ascii-tree` (路径/缩进目录树与 Unicode/ASCII 框线表格) · `gitignore-gen` (15+ 技术栈离线 `.gitignore`/`.dockerignore` 组合器) · `meta-tags` (SEO Meta/Open Graph/Twitter Card/JSON-LD/`robots.txt`) · `lorem-gen` (占位文本 & Mock 用户 JSON) |
| **Tables & Data Analysis (10)** | `csv-query` · `csv-stats` · `csv-join` · `csv-diff` · `csv-pivot` · `excel-convert` · `parquet-viewer` · `data-dedup` · `fixed-width` · `data-profile` |
| **Images & Design (10)** | `image-diff` · `image-compress` · `image-crop` · `image-palette` · `image-watermark` · `favicon-gen` · `svg-optimize` · `color-blindness` · `gradient-gen` · `css-shadow` |
| **Files & Documents (11)** | `path-convert` (Windows/Unix/File URI/UNC 路径互转) · `pdf-merge` · `pdf-split` · `pdf-inspect` · `pdf-to-image` · `docx-markdown` · `markdown-preview` · `archive-inspect` (ZIP/TAR/TAR.GZ/TAR.ZST) · `file-type` (魔数真实格式识别) · `directory-diff` (双栏目录对比) · `duplicate-files` (重复文件检测与空间估算) |

</details>

## 安装与升级

在 [Releases](https://github.com/AllureCurtain/ferkit/releases) 选择版本，用同一发行页的 `SHA256SUMS.txt` 核对下载文件。首个版本发布前，可在源码根目录运行 `cargo build --locked --release -p ferkit-cli -p ferkit-gpui`，产物位于 `target/release/`。

- macOS 用户打开 Universal DMG，将 FerKit.app 拖入「应用程序」。CLI 位于 `/Applications/FerKit.app/Contents/MacOS/ferkit`，独立 CLI 也提供通用版 tar.gz。
- Windows x64 用户运行 MSI 安装到当前用户目录，重新打开终端后可使用 `ferkit`。也可解压 ZIP 直接启动。MSI 版本可从系统「已安装的应用」卸载。
- Linux x64 用户给 AppImage 增加执行权限后启动，或解压 tar.gz 后运行 `./ferkit-gui` 和 `./ferkit`。桌面端需要图形会话和可用的 GPU 驱动。
- **包管理器分发清单（`packaging/`）**：仓库内置面向 **Homebrew**（`packaging/homebrew/ferkit.rb` CLI Formula 与 `packaging/homebrew/ferkit-cask.rb` macOS Cask）、**Scoop**（`packaging/scoop/ferkit.json`）和 **Winget**（`packaging/winget/AllureCurtain.FerKit*.yaml`，v1.6.0 schema）的清单模板。发版生成 `SHA256SUMS.txt` 后，可运行 `python3 scripts/update-manifests.py --version <VERSION> --checksums path/to/SHA256SUMS.txt`（支持 `--dry-run`）一键刷新全部版本号与 SHA-256。
- 升级时退出旧版，运行新版 MSI 或替换原应用。设置中的「检查更新」访问 GitHub 发布页 API，发现新版本后可打开下载页。启动检查默认关闭。工具执行、剪贴板检测、配方与草稿处理均在本机进行。

## 环境要求（MSRV）

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`：Rust **1.89+**
- `ferkit-gpui`（GPUI 桌面端）：Rust **1.100+**（`gpui-kit 1.1` 的 `gpui-macros` 使用 Rust 1.100 才稳定的 `str::trim_prefix_suffix`，1.99 及以下无法编译）

## Cargo Features（按领域裁剪 `ferkit-core`）

`ferkit-core` 作为库默认仍启用 `full`（`all-tools` + `avif` + `tiktoken`）。`ferkit-cli` 与 `ferkit-gpui` 二进制默认启用 `all-tools`（全部 **162 个工具**完整保留、体积更轻至 **30 MiB / 50 MiB**：`llm-token` 默认使用离线启发式计数，`image-inspect` 默认支持 PNG/JPEG/WebP/GIF/BMP）。如需在从源码构建 CLI/GUI 时编入精确 `tiktoken` BPE 词表或 `avif` 导出，可按需附加 `--features tiktoken`、`--features avif` 或 `--features full-codecs`。

| Feature | 说明 | 对应 `ToolCategory` |
| :--- | :--- | :--- |
| `json-data` | JSON / YAML / TOML / CSV / Schema / 表格等 19 个工具 | `JsonData` |
| `crypto-auth` | 证书 / JWT / SSH / 哈希 / 对称加密 / 口令与 KDF 等 17 个工具 | `CryptoAuth` |
| `codec` | Base64 / URL / Hex / HTML / Unicode / 压缩 / Base 编码 / 邮件与 Cookie 等 21 个工具 | `Codec` |
| `network-web` | URL / HTTP / CIDR / DNS / HAR / 连接串 / 电话号码等 15 个工具 | `NetworkWeb` |
| `text-diff` | Diff / Regex / Glob / 相似度 / 日志 / CJK / LLM Token 等 18 个工具 | `TextDiff` |
| `format-dev` | SQL / XML / Markdown / Code / SemVer / Docker / Git / 依赖对比 / 速查表等 24 个工具 | `FormatDev` |
| `time-schedule` | 时间戳 / 时区 / Cron / SLA / iCalendar 等 5 个工具 | `TimeSchedule` |
| `generate-media` | ID / 密码 / QR / 条码 / SVG / 图像 EXIF / 生成器类 12 个工具（`generate-media-core` + `avif`） | `Generator` |
| `generate-media-core` / `avif` | 不含 AVIF 编码的轻量生成器子集（`generate-media-core`）及可选 `avif` 导出特性 | `Generator` |
| `table-data` | CSV、Excel、Parquet、定宽文本与数据分析等 10 个工具（`table-data-core` + `parquet-viewer`） | `TableData` |
| `table-data-core` / `parquet-viewer` | 不含 Parquet 的轻量表格子集（`table-data-core`），以及基于纯 Rust `parquet`（不含 Apache Arrow 依赖栈）的可选 `parquet-viewer` | `TableData` |
| `image-design` | 图片对比、压缩、裁剪、水印、图标和 CSS 等 10 个工具 | `ImageDesign` |
| `file-docs` | PDF、DOCX/Markdown、压缩包、文件类型、路径互转、目录对比与去重等 11 个工具（`file-docs-core` + `pdf-render`） | `FileDocs` |
| `file-docs-core` / `pdf-render` | 不含 PDF 光栅渲染的轻量文件/文档子集（`file-docs-core`）及可选 `pdf-render`（`hayro`） | `FileDocs` |
| `tiktoken` | 可选启用 `tiktoken-rs`（`o200k_base` / `cl100k_base` 精确 BPE 计数），`full` 默认包含 | — |
| `all-tools` | 全部 11 大分类（162 个工具），不含 5.14 MB `tiktoken-rs` 词表与约 1.5 MB `avif`/`rav1e` 编码器（`ferkit-cli` 与 `ferkit-gpui` 默认启用） | 全部 11 类 |
| `full` | `all-tools` + `generate-media`（`avif`）+ `tiktoken`（`ferkit-core` 库默认启用） | 全部 11 类 |

```toml
[dependencies]
# 仅嵌入 JSON 与 Codec 工具链，显著减少编译依赖
ferkit-core = { path = "crates/ferkit-core", default-features = false, features = ["json-data", "codec"] }
```

```bash
cargo check -p ferkit-core --no-default-features --features json-data,codec
cargo check -p ferkit-core --no-default-features --features text-diff   # 不含 tiktoken 时 llm-token 使用启发式估算
```

## Workspace 架构与工程规范

```text
ferkit/
├── Cargo.toml                  # Workspace 根配置（unsafe_code = "forbid", opt-level = "s" + Fat LTO + strip 发布优化）
├── rustfmt.toml                # 统一 Rust 格式化规范
├── deny.toml                   # cargo-deny 许可证/来源/重复依赖策略
├── .cargo/audit.toml           # cargo-audit 忽略策略（仅离线/未维护提示）
├── .ferkit/recipes/            # 9 个开箱即用的版本化 v2 项目级配方（*.json，支持 assert 门禁）
├── skills/ferkit/SKILL.md      # 官方 Agent Skill（Claude Code / Cursor / Codex / Antigravity）
├── docs/
│   ├── README.md               # 文档目录
│   ├── AGENT_GUIDE.md          # 隐私气闸、Hooks、MCP/CLI/Skill 协作与 9 配方手册
│   └── RELEASE.md              # 发版演练、签名钩子与包管理器清单更新指南
├── CONTRIBUTING.md             # 5 分钟新增一个工具的开发指南
├── SECURITY.md                 # 离线安全边界与漏洞私下报告流程
├── scripts/gen-icons.py        # SVG 源稿 → PNG / .icns / .ico 图标生成脚本
├── scripts/bundle-macos.sh     # 一键构建 Universal `.app`（.icns + DMG + 公证钩子 + ad-hoc/Developer ID 签名）
├── assets/icons/               # 正式图标资源（SVG 源稿与生成的 PNG/.icns/.ico）
├── assets/screenshots/         # 桌面端高清 Retina 实景截图（深浅主题）
├── wix/ferkit.wxs              # Windows MSI 安装包（WiX）定义
├── LICENSE-MIT / LICENSE-APACHE
├── THIRD_PARTY_NOTICES.md      # 第三方开源组件与源码借鉴许可证声明
├── .github/workflows/ci.yml    # macOS / Windows / Linux fmt + clippy + tests + MSRV + cargo-deny/audit
├── .github/workflows/release.yml # 推送 v* tag 自动构建三端安装包并发布 SHA256SUMS
└── crates/
    ├── ferkit-core/            # 纯 Rust 核心引擎（零 UI 依赖：162 个工具按 11 大领域目录组织 / Schema / SmartDetector / Pipeline / Rope）
    │   └── src/tools/
    │       ├── json_data/      # JsonData 工具
    │       ├── codec/          # Codec 工具
    │       ├── crypto_auth/    # CryptoAuth 工具
    │       ├── network_web/    # NetworkWeb 工具
    │       ├── text_diff/      # TextDiff 工具
    │       ├── format_dev/     # FormatDev 工具
    │       ├── time_schedule/  # TimeSchedule 工具
    │       ├── generate_media/ # Generator 工具
    │       ├── table_data/     # TableData 工具（纯 Rust parquet，不含 Arrow 依赖栈）
    │       ├── image_design/   # ImageDesign 工具
    │       ├── file_docs/      # FileDocs 工具
    │       ├── samples.rs / util.rs / mod.rs
    ├── ferkit-cli/             # `ferkit` 命令行（`setup`/`airlock`/`hook`/`scan`/`open`/`recipes`/`pipe`）+ 模块化 `src/mcp/`（8 元工具 router、profile、PathSandbox、Streamable HTTP）+ `ferkit completions`
    ├── ferkit-gpui/            # `ferkit-gui` GPUI 桌面应用（模块化 workspace / 收藏夹 / 多标签 LRU 隔离 / 双栏原生 Diff / 专用交互视图 / Pipeline 画布 / Headless 测试 / 5 语言 YAML）
    └── ferkit-bench/           # Criterion 基准套件（覆盖 11 大类代表工具、SmartDetector 64 KiB 采样与 Pipeline 串联）
```

## 质量保障、基准与发布

```bash
# 格式、零警告静态检查与全量测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 发布构建启动验证，Python 3.11+，使用隔离工作区
python3 scripts/verify-install.py target/release

# 前台帧率基准（7 个 120 Hz 场景；测试期间保持窗口可见且有焦点）
cargo run --locked --release -p ferkit-gpui --features frame-bench -- --frame-bench

# MSRV 验证（CI 同时校验 ferkit-gpui @ 1.100）
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
cargo +1.100 check -p ferkit-gpui --all-targets

# 属性测试 / 差异与契约回归 / Criterion 基准（覆盖 11 大类工具 + SmartDetector + Pipeline）
cargo test -p ferkit-core --test roundtrip_proptests --test edge_cases --test differential_regressions --test core_v2_contracts --test tools_depth
cargo test -p ferkit-cli --test cli_v2 --test mcp_v2
cargo bench -p ferkit-bench
cargo bench -p ferkit-bench -- --test   # CI 烟测，快速验证全部 benchmark 可运行

# 许可证、来源与安全公告门禁（本地需安装 cargo-deny / cargo-audit）
cargo deny check bans licenses sources
cargo audit --deny warnings
```

- **测试与属性验证**：`roundtrip_proptests.rs` 覆盖全部 8 对 `inverse_tool_id` 与编解码 Round-trip；`edge_cases.rs` 覆盖空输入、1 MiB 取消联动、5000 层嵌套 JSON、非法 UTF-8 文件、Unicode 代理对/孤立代理、RTL/零宽字符、DST 边界、ReDoS 线性时间与畸形解码输入；`differential_regressions.rs` 覆盖上游差异回归矩阵（OpenAPI `oasdiff` 规则、7 语言结构化代码 Diff、表格分析与 SVG 保留）；`core_v2_contracts.rs`、`tools_depth.rs`、`cli_v2.rs` 与 `mcp_v2.rs` 覆盖 v2 多文件/目录/沙盒/路由/Streamable HTTP/项目配方契约。
- **CI 门禁**：`.github/workflows/ci.yml` 在 macOS / Windows / Linux 运行 fmt、clippy（`-D warnings`）、core/CLI/MCP 测试、GPUI Headless 测试、Windows 原子配置覆写回归、MSRV（1.89 / 1.100）以及 `cargo-deny` + `cargo-audit`。
- **前台帧率**。在 120 Hz 显示器上运行上面的 `frame-bench` 命令，依次测量 **7 个前台 120 Hz 场景**：工作区重绘、1 万条 JSON 滚动、连续输入、命令面板搜索、2 万行 CSV 表格滚动、2 千节点 JSON 树与 >260 KiB 大 Markdown 预览。每项预热 60 帧，采样 360 次，按 GPUI 提交帧间隔数和实际用时计算 FPS，并报告帧间隔分位数及 CPU 绘制耗时。失焦或窗口被完全遮挡会使测试无效。macOS 可在命令前加 `MTL_HUD_ENABLED=1 MTL_HUD_LOG_ENABLED=1` 查看 Metal 的呈现时间。
- **发版演练**：在 Actions 手动运行 Release，检查六份打包产物和校验和。演练包含 DMG 挂载、MSI 安装升级卸载、AppImage 解包、CLI 与真实窗口启动。桌面启动检查记录 60 次窗口回调间隔，后台窗口可能受到 GPUI 节能限帧。
- **发布流水线**：`.github/workflows/release.yml` 在推送 `v*` tag 时构建 macOS Universal DMG、Windows MSI（WiX）与 ZIP、Linux AppImage 与 tar.gz，并生成 `SHA256SUMS.txt` 发布到 GitHub Release。
- **工程红线**：全工作区 `#![forbid(unsafe_code)]`；工具执行离线、零遥测（JSON Schema 校验关闭远程 `$ref` 拉取）；生产代码启用 `#![cfg_attr(not(test), deny(clippy::unwrap_used))]`；工具选项与输出保持向后兼容，敏感选项永不落入持久化配置。

### 兼容性与行为说明

- `Tool::id()`、选项名与原有结构化 JSON 字段保持向后兼容；`llm-token` 新增 `tokenizer` / `exact` / `heuristic_tokens` 及自定义价格/上下文窗口选项，`totp` 新增 `mode` / `type` / `counter` / `uri` / `issuer` / `account` 与 `otpauth://hotp/` 支持，`sql-bind` 新增 `warnings` 字段，`image-inspect` 新增 `has_exif` / 真实 `exif` 标签详情。
- 标准库替换后的少量规范化行为按 RFC 对齐：Quoted-Printable 解码统一为 CRLF 行尾、Cookie 负 `Max-Age` 归一为 `0`、邮件地址规范化为 `Name <addr>`、`base-codec` 新增 `bech32m` 编码选项。
- `ferkit-core` 源码模块已按领域重组为 `tools::{json_data, codec, crypto_auth, network_web, text_diff, format_dev, time_schedule, generate_media, table_data, image_design, file_docs}`，各分类提供 `pub use` 工具导出；`ToolRegistry::with_builtin_tools()` 与工具 ID 行为不变。

## 安全策略与开源许可

- 安全漏洞私下报告流程与离线安全边界详见 [SECURITY.md](./SECURITY.md)。
- 采用 `MIT OR Apache-2.0` 双许可发布（详见 [LICENSE-MIT](./LICENSE-MIT) 与 [LICENSE-APACHE](./LICENSE-APACHE)）。
