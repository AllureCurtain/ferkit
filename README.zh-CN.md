<div align="center">

<img src="./assets/icons/icon-128.png" alt="FerKit 图标" width="88" height="88" />

# FerKit

**面向 AI Coding Agent 的离线隐私气闸、确定性验证门禁、30 MiB 零依赖二进制工具手与 120 Hz GPUI 视觉检视器。**

[![CI](https://img.shields.io/github/actions/workflow/status/AllureCurtain/ferkit/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/AllureCurtain/ferkit/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/AllureCurtain/ferkit?include_prereleases&style=flat-square&label=Release)](https://github.com/AllureCurtain/ferkit/releases)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue?style=flat-square)](./LICENSE-MIT)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%20CLI%20%7C%201.100%20GUI-orange?style=flat-square)](#环境要求msrv)
[![Unsafe Forbidden](https://img.shields.io/badge/unsafe-forbid-success?style=flat-square)](./Cargo.toml)
[![Offline](https://img.shields.io/badge/network-100%25%20offline-brightgreen?style=flat-square)](./SECURITY.md)

[English](./README.md) | **简体中文**

[为什么需要 FerKit](#为什么需要-ferkit) · [安装](#安装) · [60 秒上手](#60-秒上手) · [桌面实景](#桌面端实景展示) · [162 个工具一览](#内置-11-大分类--162-个离线工具一览) · [文档](./docs/README.md)

</div>

<p align="center">
  <img src="./assets/screenshots/01-openapi-diff-dark.png" alt="FerKit GPUI 桌面端：OpenAPI 3.0 破坏性变更对比（暗色主题）" width="900" />
</p>

---

## 为什么需要 FerKit

AI Coding Agent 擅长开放式推理，但在本地工程边界上存在三道硬墙：直接读取 `.env` 或 HAR 抓包会把明文密钥送进云端上下文；缺少确定性门禁时，验证全靠模型猜测；处理 Parquet、Excel、PDF 或大 Diff 往往要临时安装 Python、Node、Pandas、ImageMagick 等重型运行时。

FerKit 用单一纯 Rust 引擎（`ferkit-core`）把这三件事做成 **30 MiB** CLI / MCP 服务端（`ferkit`）与 **50 MiB** 120 Hz GPUI 桌面端（`ferkit-gui`）：

1. **可逆离线隐私气闸 + 原生 Hooks**：使用 AES-256-GCM 本地加密库与 `zeroize` 内存擦除，将 `.env*`、`*.har`、`*.pem`、`*.key` 与 PII 日志中的凭证确定性封存为 `__FK_<KIND>_<NN>__` 占位符。配合 `PreToolUse`、`UserPromptSubmit` 与 `git pre-commit` 钩子（`ferkit hook`）自动拦截直读或误贴，确保原始密钥在完整「读取 → 编辑 → 写回」闭环中永不进入 LLM 上下文。
2. **可执行确定性门禁与 SARIF 扫描**：运行受版本控制的 [`.ferkit/recipes/*.json`](./.ferkit/recipes/) v2 配方（**9 个内置配方**，含 `openapi-breaking-gate` 与 `secret-leak-gate`），自动评估 `assert` 断言规则，MCP 返回 `gate: { passed, results }`，CLI/CI 失败返回 **退出码 `3`**。`ferkit scan` 可对全仓库离线扫描并输出 GitHub Code Scanning **SARIF 2.1.0** 报告。
3. **30 MiB 零依赖重型工具手**：通过 `ferkit setup --with-hooks` 一键接入 Claude Code、Cursor、Codex 或 Claude Desktop，以 `ferkit mcp --mode router`（仅 **8 个紧凑元工具**，比 167 个全量工具省 95%+ 工具定义 token）配合 `PathSandbox` 最小权限沙盒，零运行时依赖提供 **162 个离线 Rust 工具**（含无 Apache Arrow 的纯 Rust Parquet、Excel/CSV、PDF、DOCX、OpenAPI Diff、7 语言 AST Diff 与图像处理）。
4. **120 Hz 视觉检视器交接（`ferkit open`）**：从终端或 Agent 会话一条命令将自动识别格式的文件、双栏 OpenAPI/代码 Diff、10 万行 CSV 表格、JSON 树或项目配方直接交接给原生 GPUI 桌面端做可视化复核。

### 零泄露隐私气闸闭环

```mermaid
flowchart LR
  A[".env / .har / .pem<br/>（本机明文敏感文件）"] -->|"ferkit hook (PreToolUse)<br/>拦截直读"| B["ferkit_airlock_seal<br/>AES-256-GCM 本地加密库"]
  B -->|"仅输出 __FK_STRIPE_01__ 占位符<br/>（零明文泄露）"| C["AI Coding Agent<br/>在封存文本上安全编辑"]
  C -->|"修改后的封存文本"| D["ferkit_airlock_apply<br/>本地原子解封 + 返回 SHA-256"]
  D --> E["还原写入本机磁盘<br/>（PathSandbox --allow-write-dir）"]
```

### 能力边界与横向对比

| 维度 | 交给 **FerKit** | 交给 **LLM 推理** |
| :--- | :--- | :--- |
| **本地敏感文件**（`.env*`、`*.har`、`*.pem`、`*.key`、PII 日志） | AES-256-GCM 封存为 `__FK_<KIND>_<NN>__`、Hook 拦截直读、本地原子解封写盘 | 在已封存文本上安全修改与排障，全程零接触明文密钥 |
| **可执行验证门禁与密钥扫描** | 执行 `.ferkit/recipes/*.json` v2 `assert` 门禁与 `ferkit scan`（SARIF 2.1.0，退出码 `3`） | 排查失败原因并修复代码或接口契约 |
| **字节级确定性转换**（Base64/URL/Hex、哈希、HMAC、JSON5 修复、`jq`） | 严格遵循 RFC 的确定性输出，零幻觉 | 决定使用哪个工具或查询表达式 |
| **结构化与二进制文件**（OpenAPI、CSV/Excel/Parquet、PDF、图像） | 30 MiB 纯 Rust 原生解析、Diff 与数据画像，无需外部运行时 | 解释变更的业务影响或异常根因 |
| **复杂可视化复核** | 通过 `ferkit open` 无缝交接给 120 Hz GPUI 桌面端 | 总结结论并提出下一步方案 |
| **联网与开放式语义任务** | 刻意不做（100% 离线，永不发起外网请求） | 架构设计、代码重构、文案撰写、联网调研 |

| 横向对比 | 对比临时 `python3` / `jq` 脚本 | 对比 DevToys / CyberChef | 对比单点扫描工具（`gitleaks` / `oasdiff`） |
| :--- | :--- | :--- | :--- |
| **AI 代理安全编辑敏感文件** | 一旦直读，明文已发往云端 | 仅单向打码，无法安全回写 | 只报告警，不支持本地可逆编辑写回 |
| **运行时体积与依赖** | 依赖 Python / Node / Pandas / Poppler 等环境 | 纯 GUI 或 Electron / 浏览器运行时 | 需分别维护多个异构 CLI |
| **Agent + CI + 视觉审查闭环** | 临时脚本难以跨会话复用和版本化 | 无 MCP Router、Hooks 与 CI 门禁退出码 | 无 120 Hz 原生 Diff / 大表 / JSON 树审查台 |

> 完整工作流、Hooks 配置、MCP 契约与全部 9 个内置配方见 [docs/AGENT_GUIDE.md](./docs/AGENT_GUIDE.md) 及可安装的 [官方 Agent Skill（`skills/ferkit/SKILL.md`）](./skills/ferkit/SKILL.md)。

---

## 安装

### 预编译安装包（macOS / Windows / Linux）

在 [GitHub Releases](https://github.com/AllureCurtain/ferkit/releases) 下载对应平台安装包或便携归档，并用同一发行页的 `SHA256SUMS.txt` 校验完整性：

| 平台 | 发布产物 | 发布体积 | 说明 |
| :--- | :--- | :--- | :--- |
| **macOS**（`arm64` + `x86_64`） | `FerKit-<ver>.dmg` · `ferkit-<ver>-macos-universal.tar.gz` | CLI **30 MiB** · GUI **50 MiB** *(arm64)* | 将 `FerKit.app` 拖入「应用程序」，内置 CLI 位于 `/Applications/FerKit.app/Contents/MacOS/ferkit` |
| **Windows x64** | `FerKit-<ver>-windows-x64.msi` · `ferkit-<ver>-windows-x64.zip` | 单文件静态 `.exe` | 当前用户 MSI 自动将 `ferkit` 加入 `PATH`（重开终端生效），可在「已安装的应用」干净卸载 |
| **Linux x64**（glibc 2.35+） | `FerKit-<ver>-linux-x64.AppImage` · `ferkit-<ver>-linux-x64.tar.gz` | 单文件静态二进制 | `chmod +x FerKit-*.AppImage` 直接运行；桌面端需图形会话与可用 GPU 驱动 |

```bash
# 使用 SHA256SUMS.txt 核验下载产物
shasum -a 256 -c SHA256SUMS.txt --ignore-missing
```

### 从源码安装与构建

编译 `ferkit`（CLI 与 MCP）需 Rust **1.89+**，编译 `ferkit-gui`（GPUI 桌面端）需 Rust **1.100+**：

```bash
# 直接将 `ferkit` CLI 与 MCP 服务端安装到 PATH
cargo install --locked --git https://github.com/AllureCurtain/ferkit ferkit-cli

# 或克隆仓库本地编译 CLI 与 120 Hz GPUI 桌面端
git clone https://github.com/AllureCurtain/ferkit.git
cd ferkit
cargo build --locked --release -p ferkit-cli -p ferkit-gpui

# 可选：在 macOS 上一键打包 Retina Universal FerKit.app 与 DMG
./scripts/bundle-macos.sh
```

> 仓库内置面向 **Homebrew**（`packaging/homebrew/ferkit.rb`、`ferkit-cask.rb`）、**Scoop**（`packaging/scoop/ferkit.json`）与 **Winget**（`packaging/winget/AllureCurtain.FerKit*.yaml`）的包管理器清单模板，发版后可通过 [`scripts/update-manifests.py`](./scripts/update-manifests.py) 按 `SHA256SUMS.txt` 一键同步。

---

## 60 秒上手

### 1. 一键接入 AI Coding Agent

一条命令自动配置 **8 元工具 MCP Router 模式**、[`skills/ferkit/SKILL.md`](./skills/ferkit/SKILL.md)、`PathSandbox` 与可选隐私拦截钩子：

```bash
# 支持客户端：claude-code | cursor | codex | claude-desktop
ferkit setup \
  --client claude-code \
  --dir . \
  --with-hooks \
  --allow-dir ./fixtures \
  --allow-write-dir ./tmp/ferkit-out

# 先预览变更，不改动任何文件
ferkit setup --client cursor --dir . --with-hooks --dry-run

# 或单独安装 PreToolUse / UserPromptSubmit / git pre-commit 钩子
ferkit hook install --client claude-code --dir .
ferkit hook install --client git-pre-commit --dir .
```

最小手动 MCP 配置（也可用 `ferkit mcp print-config --client claude-code --mode router` 生成，或用 `ferkit mcp --http 127.0.0.1:8787 --mode router --recipes-dir .` 启动本地回环 Streamable HTTP）：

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

### 2. 本地封存、编辑并无损还原敏感文件

```bash
# 将密钥封存为 __FK_<KIND>_<NN>__ 占位符（AES-256-GCM 本地加密库）
ferkit airlock seal -f .env.local --dotenv-keys --include-pii -O .env.sealed

# 交给 Agent 或人工安全修改 .env.sealed 后，在本地还原写盘
ferkit airlock unseal -f .env.sealed --session <ID> -O .env.local

# 查看脱敏会话元数据（永不打印原始密钥）或彻底清理本地 Vault
ferkit airlock inspect --session <ID>
ferkit airlock purge --session <ID>
```

### 3. 运行确定性配方门禁与仓库 SARIF 扫描

```bash
# 列出仓库内置的全部 9 个 v2 项目配方
ferkit recipes list --dir .

# 执行门禁配方（断言失败返回退出码 3；MCP 返回结构化 gate: { passed, results }）
ferkit recipes run openapi-breaking-gate -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit recipes run secret-leak-gate -f config.json

# 使用 -o 动态覆盖步骤参数、--assert / --no-assert 定制断言或 --opt-env 注入环境变量密钥
ferkit recipes run har-triage -f capture.har -o 1.strip_bodies=false
ferkit recipes run env-security-audit -f .env.local -O env-audit.json
ferkit recipes run json-to-rust-types -f payload.json5 -o target=typescript -o root_name=ApiResponse

# 全仓库离线密钥扫描并输出 GitHub Code Scanning SARIF 2.1.0（发现问题退出码 3）
ferkit scan . --format sarif -O ferkit-secrets.sarif
```

### 4. 一键交接至 120 Hz GPUI 视觉检视器

```bash
# 省略工具名时由 64 KiB SmartDetector 自动识别格式并在 ferkit-gui 中打开
ferkit open -f capture.har

# 直接拉起双栏对比或项目配方进行可视化审阅
ferkit open openapi-diff -f openapi-v1.yaml --right-file openapi-v2.yaml
ferkit open --recipe env-security-audit --recipes-dir . -f .env.local
```

### 5. Unix 管道、二进制格式与代码生成

```bash
# 查看全部 162 个工具或单个工具的 JSON Schema 参数定义
ferkit tools list
ferkit tools describe json-schema-gen

# 双栏语义 JSON Diff（输出 RFC 6902 JSON Patch）
ferkit run json-diff '{"a":1,"b":2}' --right '{"a":1,"b":3,"c":4}' -o format=json-patch

# 多文件与目录输入（可重复传 -f/--file 或直接传入目录）
ferkit run pdf-merge -f a.pdf -f b.pdf -O merged.pdf
ferkit run duplicate-files -f ./assets

# 64 KiB 有界二进制魔数检测并一键 --apply 执行最高置信度工具
ferkit detect -f ./archive.tar.zst --apply

# 从 JSON 载荷推导带 #[serde(rename)] 的 Rust 结构体
ferkit run json-schema-gen -o target=rust-serde -o root_name=PaymentEvent \
  '{"orderId":"ord_01","type":"checkout.paid","amountCents":4900}'

# 64 KiB 常量内存流式哈希（-n 抑制尾部换行）
ferkit -n run hash -f ./Cargo.lock -o algorithm=sha256

# 本地校验 Stripe Webhook 签名（通过环境变量注入密钥，不落入 shell 历史）
ferkit run webhook-verify -o provider=stripe --opt-env secret=STRIPE_WEBHOOK_SECRET \
  '{"id":"evt_1","type":"checkout.session.completed"}'

# 管道串联：自动透传二进制附件，或从双栏工具起头
ferkit pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"
ferkit pipe "json-diff format=json-patch | json-format" '{"a":1}' --right '{"a":2}'

# 生成 Shell 自动补全（zsh | bash | fish）
ferkit completions zsh > ~/.zfunc/_ferkit
```

> 在本地源码仓库未安装到 `PATH` 时，可将命令中的 `ferkit` 替换为 `cargo run -p ferkit-cli --`。全部 **9 个 v2 配方**（`secret-leak-gate`、`openapi-breaking-gate`、`har-triage`、`env-security-audit`、`json-to-rust-types`、`log-incident-triage`、`csv-clean-profile`、`payload-decode-format`、`doc-sanitize`）的详细用法见 [docs/AGENT_GUIDE.md](./docs/AGENT_GUIDE.md)。

---

## 桌面端实景展示

| OpenAPI 3.0 破坏性变更对比（暗色） | 可视化 Recipe Pipeline 与 `.ferkit/recipes/`（暗色） |
| :---: | :---: |
| ![OpenAPI 3.0 Diff](./assets/screenshots/01-openapi-diff-dark.png)<br>双栏 OpenAPI 3.0 兼容性对比 + 结构化 `2 breaking` 变更筛选（`1.83 ms`）。 | ![Recipe Pipeline](./assets/screenshots/02-pipeline-recipes-dark.png)<br>运行 `env-security-audit`，展示 `.ferkit/recipes/` 配方芯片、等价 `ferkit pipe` 命令与实时脱敏 JSON。 |
| **JSON 树交互视图（暗色）** | **亮色主题 `Cmd+K` 命令面板模糊搜索** |
| ![JSON Tree](./assets/screenshots/03-json-tree-dark.png)<br>左栏语法高亮源码 + 右栏虚拟化树形浏览与 `Select / Pointer / JSONPath / Copy value` 操作。 | ![Light Command Palette](./assets/screenshots/04-light-command-palette.png)<br>亮色主题下 `Cmd+K` 搜 `diff` 命中 39 项并高亮匹配字符，背景为 CSS Color & WCAG 预览。 |

### 单一核心引擎，三种原生形态

- **CLI（`ferkit`）**：Unix 管道友好，支持 `--output json`、`-O/--out`、`--raw-binary`、`-n/--no-newline`、可重复 `-f/--file`、`--right`/`--right-file`、`--opt-env`，集成 `airlock`、`hook`、`scan`、`setup`、`open`、`recipes`、`pipe`、`detect` 与 Shell 补全。
- **MCP Server（`ferkit mcp`）**：基于 JSON-RPC 2.0 `stdio` 或零依赖本地回环 Streamable HTTP（`--http 127.0.0.1:8787`，强制 `Origin` 校验与 session 上限）；支持 `--mode router`（**8 元工具**）与 `--mode all`（**167 工具**，可按 `--profile` / `--categories` 裁剪）、默认零读盘的 `PathSandbox`（按需开启 `--allow-dir` / `--allow-write-dir`）、`.ferkit/recipes/` 接入 `prompts/list` & `prompts/get`、`_meta.progressToken`、非阻塞 `notifications/cancelled`、`EmbeddedResource` 与 `--jobs 1..8`。
- **GPUI 桌面端（`ferkit-gui`）**：基于 GPUI + GPUI Kit 1.1 的 120 Hz 原生应用，内置 **5 语种**（中/繁/英/日/韩）跨语言模糊搜索、独立多标签与 LRU 缓存回收（保留最近 3 个活跃标签）、脱敏本地执行历史回放（30 条，一键升格为 Pipeline 步骤）、19 个双栏对比视图、智能 Swap & Flip、多文件拖拽附件条、后台二进制识别、深浅主题及全套专用交互视图（压缩包目录树、目录对比、重复文件组、PDF 翻页、大 Markdown 分块目录、调色板、图像对比滑块/拖拽裁剪/水印、正则捕获组表、Cron 构建器、十六进制对比、结构化 Diff Breaking 筛选、实时按键捕获、虚拟化 JSON 树与 10 万行 CSV 表格）。

<details>
<summary><strong>桌面端快捷键与工作区细节</strong></summary>

核心快捷键（macOS 使用 `Cmd`/`Option`，Windows/Linux 使用 `Ctrl`/`Alt`）：
- `Cmd+K` / `Ctrl+K`：打开 162 工具模糊搜索命令面板。
- `Cmd+T` / `Cmd+W`：新建独立标签页 / 关闭当前标签页（含未保存内容提醒）。
- `Cmd+O` / `Cmd+S` / **拖拽文件**：支持单文件、双栏双文件与多文件附件条（`ToolInput::File` / `MultiFile`）。超过 16 MiB 的文本文件在后台流式执行，界面仅渲染前 16 KiB 预览。
- `Cmd+Enter` / `Ctrl+Enter`：立即运行当前工具或流水线；耗时任务展示进度与「取消」按钮。
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`：复制输出 / 清空输入输出 / 刷新剪贴板智能识别。
- `Cmd+Shift+D` / `Cmd+,`：切换深浅主题 / 打开设置面板（语言、剪贴板自动识别、全局热键预设、可选草稿恢复、手动检查更新）。
- `Option+Space`（macOS/Linux）/ `Ctrl+Alt+Space`（Windows，可自定义）：零轮询事件驱动全局唤醒热键并刷新剪贴板识别横幅。

配置以原子方式落盘并施加 `0600` Unix 权限（`~/Library/Application Support/ferkit/state.json`、`%APPDATA%\ferkit\state.json`、`~/.config/ferkit/state.json`），标记为敏感的工具参数永不落盘。

</details>

---

## 内置 11 大分类 · 162 个离线工具一览

<details>
<summary><strong>点击展开全部 11 大分类 162 个内置离线工具（含 19 个双栏对比工具）</strong></summary>

| 分类 | 内置工具 ID |
| :--- | :--- |
| **JSON & Data Formats (19)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (RFC 9535 JSONPath) · `json-repair` (JSON5/LLM/Python 字典) · `json-flatten` · `json-patch-apply` (RFC 6902 / RFC 7396) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (MsgPack / CBOR / Protobuf Wire) · `json-schema-gen` (Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` · `json-diff` · `json-schema-validate` (离线 Draft 4–2020-12) · `table-convert` · `php-serialize` · `i18n-convert` (Android XML / iOS `.strings` / `.po` / JSON) · `jsonl-convert` · `json-tree` · `json-mock` · `yaml-diff` |
| **Auth, Hashing & Certs (17)** | `x509-decode` · `asn1-decode` (`asn1-rs` + `oid-registry`) · `ssh-key` · `jwt-decode` · `jwt-sign` (12 算法) · `saml-decode` · `oauth-pkce` · `secret-scan` · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, 国密 SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, HMAC, 流式) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / 国密 SM4-CBC，`zeroize`) · `totp` (RFC 6238 TOTP & RFC 4226 HOTP) · `webhook-verify` (Stripe/GitHub/Slack/Standard Webhooks) · `keygen` (Ed25519/ECDSA/RSA) · `pem-jwk` · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (21)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd & Zip-Bomb 防护) · `base64-encode` · `base64-decode` · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` · `unicode-escape` · `unicode-unescape` · `string-escape` · `base-codec` (Base32/58/62/Ascii85/Bech32/Bech32m) · `text-binary` · `classic-cipher` · `punycode-qp` (IDNA / Quoted-Printable) · `byte-codec` (Varint/ZigZag/Base45) · `email-inspect` (`.eml`) · `cookie-parse` · `charset-convert` |
| **Network, URL & HTTP (15)** | `curl-parse` (11 目标：JSON/`fetch`/`reqwest`/`requests`/`go-http`/`java-okhttp`/`kotlin`/`swift`/`axios`/`php`/`csharp`) · `url-parse` · `url-build` · `ip-cidr` · `ip-subnet-split` · `http-status` · `http-headers` (OWASP 安全头审计) · `user-agent` · `url-defang` · `net-lookup` · `har-sanitize` · `db-conn-str` · `dns-records` · `openapi-diff` · `phone-format` |
| **Text, Regex & Diff (18)** | `text-diff` (Histogram/Myers) · `text-similarity` · `regex-test` (线性时间防 ReDoS) · `glob-test` · `log-parse` (Nginx/Logfmt/NDJSON) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` · `llm-token` (启发式或可选 `tiktoken` BPE) · `list-compare` · `list-convert` · `text-extract` · `text-clean` · `unicode-inspect` · `file-compare` · `code-diff` (7 语言：Rust/JS/TS/TSX/JSON/Python/Go) |
| **SQL, XML, Markdown & Dev (24)** | `sql-format` · `sql-bind` · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` · `code-format` (`oxc` / `malva` / HTML) · `semver-tool` · `env-diff` · `docker-compose` · `color-convert` (HEX/RGB/HSL/OKLCH/CMYK、Tailwind 色阶、WCAG) · `number-base` · `chmod-calc` · `math-bitwise` · `cheatsheet` (15 主题) · `xml-query` · `text-template` · `sql-transpile` · `keycode-info` · `benchmark` · `git-log-format` · `git-branch-name` · `package-diff` (Cargo/npm) · `human-readable` |
| **Time & Cron (5)** | `timestamp` · `timezone-convert` (IANA + 夏令时) · `cron-explain` (Unix & Quartz/AWS) · `duration-sla` · `ical-tool` (RFC 5545 + `RRULE`) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7, ULID, NanoID, KSUID, Snowflake, ObjectId) · `id-inspect` · `password-gen` (BIP-39 中英文) · `qr-generate` · `qr-decode` · `barcode-gen` · `svg-placeholder` · `image-inspect` (EXIF/GPS/ICC/剥离/缩放/AVIF) · `ascii-tree` · `gitignore-gen` · `meta-tags` · `lorem-gen` |
| **Tables & Data Analysis (10)** | `csv-query` · `csv-stats` · `csv-join` · `csv-diff` · `csv-pivot` · `excel-convert` · `parquet-viewer` (纯 Rust `parquet`，无 Arrow) · `data-dedup` · `fixed-width` · `data-profile` |
| **Images & Design (10)** | `image-diff` · `image-compress` · `image-crop` · `image-palette` · `image-watermark` · `favicon-gen` · `svg-optimize` · `color-blindness` · `gradient-gen` · `css-shadow` |
| **Files & Documents (11)** | `path-convert` · `pdf-merge` · `pdf-split` · `pdf-inspect` · `pdf-to-image` · `docx-markdown` · `markdown-preview` · `archive-inspect` (ZIP/TAR/TAR.GZ/TAR.ZST) · `file-type` · `directory-diff` · `duplicate-files` |

</details>

---

## 嵌入 `ferkit-core` 与 Cargo Features

`ferkit-core` 作为库默认启用 `full`（`all-tools` + `avif` + `tiktoken`）。`ferkit` CLI 与 `ferkit-gui` 二进制默认启用 `all-tools`（全部 **162 个工具**完整保留，体积压缩至 **30 MiB / 50 MiB**，将 5.14 MB `tiktoken-rs` 词表与 ~1.5 MB `rav1e` AVIF 编码器改为按需 `--features tiktoken|avif|full-codecs`）。

```toml
[dependencies]
# 仅嵌入 JSON 与 Codec 工具链，显著减少编译依赖
ferkit-core = { path = "crates/ferkit-core", default-features = false, features = ["json-data", "codec"] }
```

<details>
<summary><strong>Feature 矩阵（17 个领域与轻量子特性）</strong></summary>

| Feature | 说明 | 对应 `ToolCategory` |
| :--- | :--- | :--- |
| `json-data` | JSON / YAML / TOML / CSV / Schema / 表格等 19 个工具 | `JsonData` |
| `crypto-auth` | 证书 / JWT / SSH / 哈希 / 对称加密 / 口令与 KDF 等 17 个工具 | `CryptoAuth` |
| `codec` | Base64 / URL / Hex / HTML / Unicode / 压缩 / Base 编码 / 邮件与 Cookie 等 21 个工具 | `Codec` |
| `network-web` | URL / HTTP / CIDR / DNS / HAR / 连接串 / 电话号码等 15 个工具 | `NetworkWeb` |
| `text-diff` | Diff / Regex / Glob / 相似度 / 日志 / CJK / LLM Token 等 18 个工具 | `TextDiff` |
| `format-dev` | SQL / XML / Markdown / Code / SemVer / Docker / Git / 依赖对比 / 速查表等 24 个工具 | `FormatDev` |
| `time-schedule` | 时间戳 / 时区 / Cron / SLA / iCalendar 等 5 个工具 | `TimeSchedule` |
| `generate-media` | `generate-media-core` + `avif`（12 个工具） | `Generator` |
| `generate-media-core` / `avif` | 不含 AVIF 的轻量生成器子集 + 可选 `avif` 导出 | `Generator` |
| `table-data` | `table-data-core` + `parquet-viewer`（10 个工具） | `TableData` |
| `table-data-core` / `parquet-viewer` | 轻量表格子集 + 纯 Rust `parquet` 查看器（无 Arrow 依赖栈） | `TableData` |
| `image-design` | 图片对比、压缩、裁剪、水印、图标和 CSS 等 10 个工具 | `ImageDesign` |
| `file-docs` | `file-docs-core` + `pdf-render`（11 个工具） | `FileDocs` |
| `file-docs-core` / `pdf-render` | 轻量文件/文档子集 + 可选 PDF 光栅渲染（`hayro`） | `FileDocs` |
| `tiktoken` | 可选 `tiktoken-rs`（`o200k_base` / `cl100k_base` 精确 BPE 计数），`full` 默认包含 | — |
| `all-tools` | 全部 11 大分类（162 工具），不含 `tiktoken` 与 `avif`（CLI/GUI 默认特性） | 全部 11 类 |
| `full` | `all-tools` + `avif` + `tiktoken`（`ferkit-core` 库默认特性） | 全部 11 类 |

</details>

## 环境要求（MSRV）

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`：Rust **1.89+**
- `ferkit-gpui`：Rust **1.100+**（`gpui-kit 1.1` 的 `gpui-macros` 使用 Rust 1.100 才稳定的 `str::trim_prefix_suffix`）

## Workspace 架构与质量门禁

<details>
<summary><strong>仓库目录结构</strong></summary>

```text
ferkit/
├── Cargo.toml                  # Workspace 根配置（unsafe_code = "forbid", opt-level = "s" + Fat LTO + strip）
├── AGENTS.md / CLAUDE.md       # 贡献者与 AI Agent 工程红线规范
├── rustfmt.toml / clippy.toml  # 格式化与禁用方法静态门禁
├── deny.toml / .cargo/audit.toml
├── .ferkit/recipes/            # 9 个开箱即用 v2 项目配方（*.json，内置 assert 门禁）
├── skills/ferkit/SKILL.md      # 官方 Agent Skill（Claude Code / Cursor / Codex / Antigravity）
├── packaging/                  # Homebrew Formula & Cask、Scoop 与 Winget v1.6.0 清单模板
├── scripts/                    # check-style.py、verify-install.py、update-manifests.py、bundle-macos.sh、gen-icons.py
├── docs/                       # AGENT_GUIDE.md、RUST_STYLE_GUIDE.md、RELEASE.md、README.md
├── .github/workflows/          # ci.yml（三端测试/MSRV/风格/供应链审计）与 release.yml
└── crates/
    ├── ferkit-core/            # 纯 Rust 核心引擎：162 工具（11 个领域目录）、AirlockVault、Recipe v2、SmartDetector
    ├── ferkit-cli/             # `ferkit` CLI（setup/airlock/hook/scan/open/recipes/pipe）+ 10 模块 `src/mcp/`
    ├── ferkit-gpui/            # `ferkit-gui` 120 Hz GPUI 桌面端（5 语种、Headless UI 测试、启动视觉交接）
    └── ferkit-bench/           # Criterion 基准套件（11 大类代表工具、64 KiB SmartDetector、Pipeline）
```

</details>

```bash
# 格式化、单模块导入风格检查、零警告 Clippy 与全量测试
cargo fmt --all -- --check
python3 scripts/check-style.py
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 发布产物端到端冒烟验证（Airlock、Recipe 门禁退出码 3、Hook、SARIF 扫描、Setup、Open 与 GUI）
python3 scripts/verify-install.py target/release

# MSRV、基准烟测与供应链审计
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets
cargo +1.100 check -p ferkit-gpui --all-targets
cargo bench -p ferkit-bench -- --test
cargo deny check bans licenses sources
cargo audit --deny warnings
```

- **工程红线**：全仓 `#![forbid(unsafe_code)]`、生产禁 `.unwrap()`、禁止吞掉 `PoisonError`、严格离线执行（JSON Schema 关闭远程 `$ref`）、`cargo-deny` + `cargo-audit` 供应链门禁，以及三端自动化 CI（`ubuntu-latest` / `macos-latest` / `windows-latest`）。
- **测试覆盖**：属性回归测试（`roundtrip_proptests.rs`）、边界与取消测试（`edge_cases.rs`）、上游差异回归（`differential_regressions.rs`）、气闸与门禁单测（`airlock.rs`、`recipe_gates.rs`）、CLI/MCP v2–v3 端到端测试（`cli_v2.rs`、`cli_v3.rs`、`mcp_v2.rs`）、Headless GPUI 测试与 7 场景 120 Hz 前台 `frame-bench`（`cargo run --locked --release -p ferkit-gpui --features frame-bench -- --frame-bench`）。

## 文档、安全策略与开源许可

- **文档导航**：[文档总览](./docs/README.md) · [Agent 集成与配方指南](./docs/AGENT_GUIDE.md) · [官方 Agent Skill](./skills/ferkit/SKILL.md) · [Rust 风格指南](./docs/RUST_STYLE_GUIDE.md) · [贡献指南](./CONTRIBUTING.md) · [发版指南](./docs/RELEASE.md) · [更新记录](./CHANGELOG.md)
- **安全策略**：发现漏洞请按 [SECURITY.md](./SECURITY.md) 通过 GitHub Security Advisories 私下提交。
- **开源许可**：采用 `MIT OR Apache-2.0` 双许可（[LICENSE-MIT](./LICENSE-MIT)、[LICENSE-APACHE](./LICENSE-APACHE)、[THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)）。
