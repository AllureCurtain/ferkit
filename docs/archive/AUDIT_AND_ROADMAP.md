# FerKit 全量工程审计报告与治理路线图

> **审计日期**：2026-12-18  
> **审计基线**：`0cc659a`（`main` 首个基线提交，165 个文件，58,814 LOC Rust）  
> **验证环境**：`rustc 1.100.1` / `cargo 1.100.1` / macOS (`Darwin 27.3.0`)

> **整改完成状态（2026-12-20）**：Phase 0 ~ Phase 3 的 P0-1 至 P3-4 全部条目已落地，并完成二轮全栈深度审计修复（含 `ferkit-core` `.as_compact()` 选项键修复 / `totp` secret 标注 / `jwt-decode` `pinned_alg` PEM 误拒 / `kdf-derive` Argon2id `iterations` 接线 / `code-format` UTF-8 & 原始标签安全重写 / `cjk-text` `u128` 精确金额 / `image-inspect` EXIF Orientation 烘焙与 64 MiB 解码防炸弹 / `Tool::two_pane_labels` 收口 / CRLF 双栏分隔统一；`ferkit-cli` 真正非阻塞 `notifications/cancelled` 取消协作 / MCP 图片 `structuredContent` 去重 / 二进制 stdin 支持 / 冲突输出参数拒绝 / `ferkit mcp print-config`；`ferkit-gpui` 后台防抖原子写盘 / 多标签选项防覆写 / UI 线程零同步磁盘与预览解析 / `sys-locale` Windows 语言检测 / Windows 安全默认全局热键 `Ctrl+Alt+Space` 与平台隔离菜单键位 / Settings 设置面板 / Pipeline 配方密钥脱敏；以及 CI/Release/WiX ICE38·ICE64 与 `cargo-binstall` 元数据修复）。

本文档系统汇总了当前 FerKit 仓库的完成度评估、全部已知缺陷与架构债、不符合最佳实践的细节定位、可复用/替换的成熟开源 Rust 生态库评估，以及分阶段落地的技术方案与验收标准，作为后续迭代与重构的统一工程蓝图。

---

## 2026-12-23 发布前回归

下文的审计矩阵保留 12 月 18 日的历史基线。当前版本的验证入口见 [README](../../README.zh-CN.md#质量保障基准与发布)。新增回归覆盖异步加载期间的标签切换和编辑、失败和取消后的输出失效、大文件双栏对比、独立工作流、可选草稿、配方校验、管道中断和并发 MCP 请求。发布演练通过手动触发 Release 工作流进行，正式发布仍需版本标签。

## 目录

1. [项目现状与基线健康度](#1-项目现状与基线健康度)
2. [问题全景总览（优先级矩阵）](#2-问题全景总览优先级矩阵)
3. [分领域问题剖析与解决方案](#3-分领域问题剖析与解决方案)
   - [3.1 安全、隐私与跨平台 P0 缺陷](#31-安全隐私与跨平台-p0-缺陷)
   - [3.2 工具正确性与标准合规缺陷](#32-工具正确性与标准合规缺陷)
   - [3.3 架构耦合与可维护性治理](#33-架构耦合与可维护性治理)
   - [3.4 桌面端体验、CLI 与可观测性缺口](#34-桌面端体验cli-与可观测性缺口)
   - [3.5 测试深度、基准测试、CI 与发布打包基建](#35-测试深度基准测试ci-与发布打包基建)
4. [成熟开源库复用与替换全景方案](#4-成熟开源库复用与替换全景方案)
5. [分阶段执行路线图（Phase 0 ~ Phase 3）](#5-分阶段执行路线图phase-0--phase-3)
6. [重构过程通用工程约束](#6-重构过程通用工程约束)

---

## 1. 项目现状与基线健康度

### 1.1 量化基线（全部实测通过）

| 指标 | 当前实测值 | 说明 |
|---|---|---|
| Workspace 构成 | 4 个 Crate | `ferkit-core`、`ferkit-cli`、`ferkit-gpui`、`ferkit-bench` |
| 代码总量 | **58,814 LOC**（151 个 `.rs` 文件） | 全工作区 `#![forbid(unsafe_code)]`，双协议 `MIT OR Apache-2.0` |
| 原子工具数 | **112 个**（8 个 `ToolCategory`） | 含 8 个双栏对比/参数绑定工具；MCP 暴露 114 个工具（含 `ferkit_pipeline` / `ferkit_detect`） |
| 格式检查 | `cargo fmt --all -- --check` **PASS** | `rustfmt.toml` 配置 `max_width = 100` |
| 静态检查 | `cargo clippy --workspace --all-targets -- -D warnings` **0 警告** | — |
| 自动化测试 | `cargo test --workspace` **53 / 53 PASS** | `ferkit-core` 38、`ferkit-gpui` 8（Headless 隔离测试）、`ferkit-cli` 7 |
| 核心纪律扫描 | 非常良好 | 100% 工具文件含 `CancellationToken` 检查；0 处非 `try_*` 输入误用；0 处 `TODO/FIXME/HACK`；非测试 `.unwrap()` 仅 8 处（CLI/GPUI 非测试代码为 0） |

### 1.2 四大模块完成度评估

- **`ferkit-core`（核心引擎）**：抽象非常干净——`Tool` Trait（`Send + Sync`）、零拷贝 `ropey = "=2.0.0-beta.1"` 与 `gpui-kit` 版本对齐、声明式 `OptionSpec`/`ToolOptions`、`<5ms` 的 64 KiB 前缀 `SmartDetector`、CyberChef 风格 `Pipeline`、协作取消 `CancellationToken`。核心短板在于**后期批量新增工具中手写解析器偏多**，导致规范覆盖不全且目录结构按开发批次堆叠。
- **`ferkit-cli`（CLI 与 MCP Server）**：`clap` + `clap_complete` 体验完善，内置零异步运行时开销的 JSON-RPC 2.0 `stdio` MCP Server。核心短板在于 **MCP 存在 `--categories` 越权路径与部分协议细节偏离 2025-06-18 规范**，以及 CLI 缺少 `-o/--out` 二进制直出参数。
- **`ferkit-gpui`（原生桌面端）**：基于 `gpui-kit 1.0` + 12 种 tree-sitter 高亮，已完成 5 国语言（`en`/`zh-CN`/`zh-TW`/`ja`/`ko`）、多标签会话隔离、收藏/最近使用、原生虚拟化 Diff、PNG/JPEG/WebP/SVG/Color WCAG/Markdown 实时预览、可视化 Pipeline Canvas、单/双文件拖拽、全局热键 `Alt+Space` 与隔离式 Headless 测试。核心短板在于 **Windows 原子保存 Bug、新增工具需修改 7 个文件的强耦合、5,017 行单体 `i18n.rs`、窗口与布局状态未持久化、完全无日志可观测性**。
- **工程与发布基建**：已有三端 CI（`.github/workflows/ci.yml`）与 macOS `.app` 临时打包脚本（`scripts/bundle-macos.sh`），但缺少远端发布流程、图标/DMG/公证/MSI/AppImage 打包、MSRV CI 门禁以及安全/许可证依赖审计。

---

## 2. 问题全景总览（优先级矩阵）

| 编号 | 级别 | 领域 | 问题摘要 | 精准定位 |
|---|---|---|---|---|
| **I-01** | **P0** | 跨平台 Bug | Windows 下 `fs::rename` 覆盖已存在 `state.json` 必然失败且错误被吞 | `crates/ferkit-gpui/src/config.rs:173,192` |
| **I-02** | **P0** | MCP 安全 | `ferkit_pipeline` 未校验 `session.allowed_categories`，绕过 `--categories` 限制 | `crates/ferkit-cli/src/mcp.rs:348-367` |
| **I-03** | **P0** | MCP 合规 | 无条件返回 `structuredContent`、缺少 `annotations`、未校验初始化状态/取消通知、图片未返回 `ImageContent` | `crates/ferkit-cli/src/mcp.rs:210-465` |
| **I-04** | **P0** | 密码学安全 | 手写 SM4-CBC 存在 Padding Oracle 模式且静默丢弃 `aad`；缺少 `zeroize`；加密/Webhook/KDF 存在硬编码默认密钥/盐 | `crates/ferkit-core/src/tools/security_extra/aes_gcm.rs:96,374-496`<br>`webhook.rs:74`、`kdf_derive.rs:68` |
| **I-05** | **P0** | 推送阻塞 | `samples.rs` 字面量含符合 AWS/GitHub PAT/Stripe 正则的合成凭据，推送 GitHub 可能触发 Push Protection 拦截 | `crates/ferkit-gpui/src/workspace/samples.rs:207,254` |
| **I-06** | **P1** | 架构耦合 | 新增工具需改 GPUI 7 处硬编码（违背 `CONTRIBUTING.md`），输出扩展名映射已发生漂移 | `i18n.rs`、`theme.rs`、`workspace/{options,samples,io}.rs`、`views/{toolbar,preview}.rs` |
| **I-07** | **P1** | 代码膨胀 | `i18n.rs` 达 5,017 行单体 `match`；`workspace/mod.rs` 达 1,991 行 | `crates/ferkit-gpui/src/i18n.rs`<br>`crates/ferkit-gpui/src/workspace/mod.rs` |
| **I-08** | **P1** | 正确性 Bug | JSON Schema `uniqueItems` 因 `preserve_order` 对不同键序对象误判；缺失多项 Draft 2020-12 关键字 | `crates/ferkit-core/src/tools/data_more/json_schema_validate.rs:180-480` |
| **I-09** | **P1** | 正确性 Bug | JSON Patch（RFC 6902）原地修改无原子回滚，中途失败留下脏状态 | `crates/ferkit-core/src/tools/data_pro/json_patch_apply.rs` |
| **I-10** | **P1** | 正确性 Bug | 手写 JS 压缩器无视 ASI、正则字面量与模板字符串嵌套，会破坏合法 JS 语法 | `crates/ferkit-core/src/tools/data_more/code_format.rs:587-649` |
| **I-11** | **P1** | 正确性/完整度 | EXIF 检测仅靠 4 字节子串匹配（`b"http"` 误报）；HTML 解码仅支持 18/2125 命名实体；SQL 绑定未校验数值字面量；TOTP 拒绝 HOTP | `image_inspect.rs:198-207`、`codec_extra.rs:169-202`、`sql_bind.rs:253`、`totp.rs:125` |
| **I-12** | **P1** | 桌面端/CLI 体验 | 命令面板仅子串搜索非模糊匹配；未持久化窗口尺寸/侧边栏/分栏比例/每标签选项；完全无日志；CLI 缺 `-o/--out` | `registry.rs:124-164`、`config.rs`、`ferkit-cli/src/main.rs` |
| **I-13** | **P1** | 重复手写轮子 | `Cargo.lock` 已间接编译 10+ 成熟 crate，却手写了数千行同类实现（ASN.1/SemVer/Glob/Markdown/HTML5/编辑距离等） | 详见第 4 节 |
| **I-14** | **P2** | 目录与卫生 | `tools/` 按迭代期次命名（`*_extra`/`*_more`/`*_pro`）；非测试残留 8 处 `.unwrap()`；`base64` 版本重复；`ferkit-core` 无 Cargo features | `crates/ferkit-core/src/tools/`、`Cargo.toml` |
| **I-15** | **P2** | 测试/基准/CI/发布 | 缺官方规范测试向量；`ferkit-bench` 仅测 3 个工具；CI 未测 MSRV 且步骤文案过时（`"50 tools"`）；无 Release 流水线与 `.icns`/DMG/公证/MSI/AppImage | `.github/workflows/ci.yml:30`、`ferkit-bench`、`scripts/bundle-macos.sh` |

---

## 3. 分领域问题剖析与解决方案

### 3.1 安全、隐私与跨平台 P0 缺陷

#### I-01：Windows 原子保存配置文件失败且错误静默丢失
- **现状定位**：`crates/ferkit-gpui/src/config.rs:171-194`
  - `save_to` 先写 `.state.json.<pid>.tmp`，再调用 `fs::rename(&tmp_path, path)`；
  - `save` 中直接 `let _ = self.save_to(&path);`。
- **风险与根因**：在 POSIX 系统上 `rename(2)` 可原子替换目标文件，但在 Windows 上 `MoveFileExW` 不带 `MOVEFILE_REPLACE_EXISTING` 时（Rust 标准库 `std::fs::rename` 语义），目标文件一旦存在就会返回错误。结果是 Windows 用户首次保存成功后，后续每次修改主题、语言、收藏、标签、自定义 Pipeline 都会静默失败。
- **解决方案**：
  1. 在 `ferkit-gpui` 引入 **`tempfile`**（已在 `Cargo.lock` 中存在，零额外传递成本）。
  2. 使用 `tempfile::NamedTempFile::new_in(parent)` 写入 JSON、执行 `flush()`（必要时 `sync_all()`），再调用 `tmp.persist(path)` —— `tempfile` 在 Windows 内部使用 `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)`，POSIX 使用 `rename`，跨平台原子替换且异常时自动清理临时文件。
  3. 在 `save()` 中记录 `tracing::warn!(?err, ?path, "failed to persist workspace config")`，不再静默丢弃。
  4. 在 `config.rs` 单元测试中增加“连续两次 `save_to` 覆写同一路径并校验第二次内容生效”的回归测试（在 CI Windows runner 上自动验证）。

#### I-02 & I-03：MCP `--categories` 越权与协议规范对齐
- **现状定位**：`crates/ferkit-cli/src/mcp.rs`
  - 第 348-367 行：`ferkit_pipeline` 直接构造 `Pipeline::parse` 并在全量 `&registry` 上执行，完全绕过 `session.allowed_categories`。
  - 第 453-455 行：总是输出 `structuredContent`，既未在 `tools/list` 声明对应 `outputSchema`，也未按协商的 `protocolVersion`（如 `2024-11-05`）裁剪。
  - 缺少 `annotations`、缺少 `initialized` 状态机校验、缺少 `notifications/cancelled` 取消联动、图片结果（如 `qr-generate` PNG）仅以文本返回。
- **解决方案**：
  1. **补齐分类权限防线**：在执行 `ferkit_pipeline` 前遍历 `pipeline.steps()`，校验每一步解析出的 `tool.category()` 是否满足 `session.allows_category(tool.category())`；若不满足，立即返回明确错误（如 `"step #N tool 'aes-gcm' (crypto-auth) is disallowed by --categories policy"`），并同样校验 `ferkit_detect` 只返回允许分类内的候选工具（避免泄露未授权工具推荐）。
  2. **协议版本门控与 `structuredContent` 对齐**：
     - 在 `McpSession` 中记录 `initialized: bool` 与 `negotiated_version: &'static str`；未完成 `initialize` 前拒绝 `tools/list` / `tools/call`（返回 JSON-RPC `-32002`）。
     - 仅当 `negotiated_version >= "2025-06-18"` 时输出 `structuredContent`，且若输出则确保 `tools/list` 对带结构化输出的工具声明合理的通用 `outputSchema`（或明确只发 `content` 保证兼容所有严格校验客户端）。
  3. **补齐工具 `annotations`（MCP 2025-03-26/06-18）**：
     - 所有 112 个离线工具 + `ferkit_detect` + `ferkit_pipeline` 均声明：
       ```json
       "annotations": {
         "readOnlyHint": true,
         "destructiveHint": false,
         "idempotentHint": true,
         "openWorldHint": false
       }
       ```
     - 对非幂等随机生成类工具（`uuid-generate`、`keygen`、`password-gen`、`totp`、`oauth-pkce`、`lorem` 等）通过 `Tool::is_deterministic()` 标记将 `idempotentHint` 设为 `false`。
  4. **图片与取消支持**：
     - 当 `ToolOutput::Binary { bytes, mime }` 且 `mime.starts_with("image/")` 时，MCP `content` 返回标准 `{ "type": "image", "data": "<base64>", "mimeType": mime }`。
     - 维护 `in_flight: HashMap<RequestId, CancellationToken>`（若保留同步单线程 loop 可先把基础框架预留；若未来升级为多线程/异步或迁入官方 `rmcp` SDK，可直接把 `notifications/cancelled` 绑定到 `CancellationToken::cancel()`）。
  5. **补充安全单测**：在 `crates/ferkit-cli/tests/cli_and_mcp.rs` 新增测试，验证 `--categories json-data` 下 `ferkit_pipeline` 调用 `aes-gcm` / `hash` 被拒绝、`ferkit_detect` 仅返回白名单分类、`2024-11-05` 协商时不发送非法字段。

#### I-04：密码学安全加固（SM4-CBC / `zeroize` / 默认密钥）
- **现状定位**：
  - `crates/ferkit-core/src/tools/security_extra/aes_gcm.rs:96,374-496`
  - `crates/ferkit-core/src/tools/security_extra/webhook.rs:74`
  - `crates/ferkit-core/src/tools/crypto_more/kdf_derive.rs:68`
  - `crates/ferkit-core/src/tools/security_extra/password.rs`、`jwt.rs`
- **解决方案**：
  1. **敏感内存清零**：直接启用已在 `ferkit-core` 传递依赖树里的 **`zeroize`**（`features = ["alloc"]`），将所有密钥、口令派生字节、私钥缓冲包装为 `Zeroizing<Vec<u8>>` / `Zeroizing<String>`，确保函数退出或提前 `Err` 返回时自动擦除。
  2. **淘汰手写 SM4-CBC 填充循环**：
     - 引入 RustCrypto 同家族 **`cbc`** crate（与当前 `cipher 0.5`、`sm4 0.6` 完全一致）处理 CBC 与 PKCS#7，移除手写块循环与非恒定时间 padding 检查。
     - **禁止静默忽略 `aad`**：SM4-CBC 模式下若用户传入非空 `aad`，立即返回 `ToolError::InvalidOption`，提示“SM4-CBC 不支持 AAD 认证，请改用 AES-256-GCM 或 ChaCha20-Poly1305”。
     - 统一 SM4-CBC 解密错误文案（不区分 padding 错误与密文损坏），并在输出结构化元信息中显式标注 `"authenticated": false`。
     - 可进一步规划增加 **SM4-GCM**（或 `sm4-cbc-hmac-sm3` Encrypt-then-MAC）作为国密认证加密默认选项。
  3. **移除硬编码默认密钥/盐**：
     - `aes-gcm`、`webhook-verify`、`kdf-derive` 的选项默认值改为 `""`（空字符串）；执行时若缺失密钥返回清晰的 `InvalidOption` 提示；
     - 演示用的示例密钥/盐统一收口到 UI 层的演示样例加载流程（点击“加载示例”按钮时填充，而非作为真实默认参数），避免 CLI/MCP 漏传参数时用公开密钥误加密敏感数据。

#### I-05：规避 GitHub Push Protection 误报拦截
- **现状定位**：`crates/ferkit-gpui/src/workspace/samples.rs:207,254` 包含字面量 `AKIA***EXAMPLE`、`ghp_***`、`sk_live_***` 等合成测试凭据。
- **解决方案**：与 `crates/ferkit-core/tests/tools_pro.rs:339-340` 保持一致，在 `samples.rs` 中改用 `concat!("ghp_", "1234567890...")` / 运行时拼接构造示例文本，同时保持功能演示完全一致，确保 `git push` 不会被 GitHub Secret Scanning 拦截。

---

### 3.2 工具正确性与标准合规缺陷

| 问题 | 现状缺陷 | 推荐解决方案 |
|---|---|---|
| **I-08 JSON Schema 校验** (`json_schema_validate.rs`) | `uniqueItems` 用 `serde_json::to_string` 受 `preserve_order` 影响，键序不同即误判为不重复；缺失 `if/then/else`、`dependentRequired`、`propertyNames`、`unevaluatedProperties`、`contains`、`$dynamicRef` | **方案 A（推荐）**：直接替换为 **`jsonschema`** crate（支持 Draft 4/6/7/2019-09/2020-12，过官方 Test Suite），关闭网络 `$ref` 拉取确保 100% 离线。<br>**临时止血**：若暂不引入依赖，先给 `uniqueItems` 写递归规范化比较（忽略对象键序，且按 JSON 数值语义判断 `1 == 1.0`）。 |
| **I-09 JSON Patch 原子性** (`json_patch_apply.rs`) | 原地逐条 apply，中途失败留脏对象 | 替换为 **`json-patch`** crate（标准 RFC 6902 原子执行 + RFC 7396 Merge Patch + 内置 `diff`），或至少在 clone 副本上执行全部 op 成功后再返回。 |
| **I-10 JS/CSS/HTML 格式化压缩** (`code_format.rs`) | `minify_js` 破坏 ASI（`return\n42`、`const a=1\nconst b=2`）、破坏正则字面量（`/a\/b/g`、`/*`）、破坏模板字符串嵌套 | **理想方案**：引入 **`lightningcss`**（CSS）+ **`oxc_parser` / `oxc_codegen`**（JS/TS AST 级合法压缩与打印）+ **`html5ever`**（HTML）。<br>**轻量化兜底方案**：若严控体积，先为 JS 词法器补齐正则上下文状态机、模板字符串 `${}` 嵌套栈、以及 ASI 关键换行保留规则（`return`/`throw`/`break`/`continue`/`yield` 后换行与行尾缺分号识别），并补全边界回归测试。 |
| **I-11a EXIF 解析** (`image_inspect.rs:198-207`) | 仅搜 4 字节 `b"Exif"`/`b"http"`，JPEG 误报严重且无标签详情 | 引入纯 Rust **`kamadak-exif`**，解析真实 EXIF/TIFF 标签（Make/Model/DateTimeOriginal/Orientation/GPS 经纬度/Exposure），与 `image-strip` 形成“检测隐私元数据 → 一键剥离 → 复检清零”的完整闭环。 |
| **I-11b HTML 实体解码** (`codec_extra.rs:169-202`) | 仅硬编码 18 个命名实体 | 引入零依赖极轻 crate **`html-escape`**，完整支持 HTML5 全部 2,125 个命名实体与数字/十六进制实体。 |
| **I-11c SQL 参数绑定** (`sql_bind.rs:253`) | MyBatis 数值类型原样拼入未校验 | 为 `SqlLiteral::Number` 增加严格数字字面量校验（`^[+-]?(\d+(\.\d+)?|\.\d+)([eE][+-]?\d+)?$`），非法值自动降级为单引号转义字符串并在结构化输出附带 warning。 |
| **I-11d TOTP / HOTP** (`totp.rs:125`) | 拒绝 `otpauth://hotp/` URI | 补充可选 `counter: u64` 参数与 `otpauth://hotp/` 解析支持，顺手完整覆盖 RFC 4226 + RFC 6238。 |
| **I-11e 简繁转换** (`cjk_text.rs`, 1,359 行) | ~1,000 对 1-to-1 单字表，无法处理一简多繁与两岸词组 | 评估纯 Rust OpenCC 实现（如 `opencc-rust` / `ferric-opencc`，须核验无 C++ FFI 且符合 `#![forbid(unsafe_code)]`）或内置轻量词组最大正向匹配表（优先替换常见歧义词组再做单字映射）。 |
| **I-11f LLM Token 计数** (`llm_token.rs`) | ±12% 启发式估算 + 硬编码价格 | 引入 **`tiktoken-rs`**（或 `bpe-openai`）支持真实 `o200k_base` / `cl100k_base` 精准计数（可设为 `ferkit-core` 默认或可选 feature `tiktoken`）；价格估算改为可配置单价选项 + 标注“参考费率”而非写死过期模型清单。 |

---

### 3.3 架构耦合与可维护性治理

#### I-06：根治“新增一个工具需改 GPUI 7 处”的架构耦合
- **现状问题**：当前新增一个工具需要在 `ferkit-gpui` 同步修改 `i18n.rs`、`theme.rs`、`workspace/options.rs`、`workspace/samples.rs`、`workspace/io.rs`、`views/toolbar.rs`、`views/preview.rs` 共 7 个文件。已经导致 `suggested_output_extension` 漏掉多个新工具（`json-schema-gen` 多语言目标、`table-convert` 的 `sql-insert`、`ical-tool`、`svg-jsx`、`php-serialize`、`i18n-convert`、`image-inspect` 的 gif/bmp）。
- **解耦思路（元数据内聚到 `Tool` Trait）**：
  在 `crates/ferkit-core/src/tool.rs` 为 `Tool` Trait 增加带合理默认实现的声明式元数据方法：
  ```rust
  pub struct ToolUiHints {
      pub input_language: Option<&'static str>,   // e.g. Some("json")
      pub output_language: Option<&'static str>,  // e.g. Some("yaml")
      pub preview_kind: PreviewKind,              // None | Image | Svg | Color | Markdown | Html
      pub is_deterministic: bool,                 // 同步驱动 MCP idempotentHint
  }

  pub trait Tool: Send + Sync {
      // ... 现有方法 ...

      /// 根据当前选项返回输入/输出语法高亮提示（支持动态格式如 json-schema-gen / table-convert）
      fn syntax_languages(&self, _options: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
          (None, None)
      }

      /// 根据当前选项返回建议保存的文件扩展名（替代 workspace/io.rs 中的巨型 match）
      fn output_extension(&self, _options: &ToolOptions) -> &'static str {
          "txt"
      }

      /// 声明该工具支持的实时可视化预览类型
      fn preview_kind(&self, _options: &ToolOptions) -> PreviewKind {
          PreviewKind::None
      }

      /// 双向模式工具（如 mode=encode/decode）的一键反转选项规则（替代 io.rs::inverted_mode_value）
      fn invert_options(&self, _options: &mut ToolOptions) -> bool {
          false
      }

      /// 工具内置的演示样例（支持单栏/双栏）
      fn sample_input(&self) -> Option<ToolSample> {
          None
      }

      /// 工具输出是否确定性（供 MCP idempotentHint 等使用）
      fn is_deterministic(&self) -> bool {
          true
      }
  }
  ```
- **直接收益**：
  - `theme.rs`、`workspace/options.rs`、`workspace/io.rs`、`workspace/samples.rs`、`views/preview.rs` 中针对 112 个工具的 `match tool_id` 全部缩减为 1 行 trait 调用；
  - `OptionSpec` 已有 `.as_wide()`，可扩展为 `OptionWidthHint { Compact, Normal, Wide }` 消除 `views/toolbar.rs` 中按 key 名硬编码宽度的 `text_option_width`；
  - 真正兑现 `CONTRIBUTING.md` “单文件注册一个新工具即可在 Core / CLI / MCP / GPUI 全链路生效”的承诺。

#### I-07：拆分巨型单体文件（`i18n.rs` 5,017 行 & `workspace/mod.rs` 1,991 行）
- **`i18n.rs` 治理方案**：
  - 利用 `Cargo.lock` 中已存在的 **`rust-i18n`**（已被 `gpui-component` 使用），将 5 国文案拆为 5 个独立资源文件：
    - `crates/ferkit-gpui/locales/en.yml`
    - `crates/ferkit-gpui/locales/zh-CN.yml`
    - `crates/ferkit-gpui/locales/zh-TW.yml`
    - `crates/ferkit-gpui/locales/ja.yml`
    - `crates/ferkit-gpui/locales/ko.yml`
  - 编写一个自动化单测 `i18n_coverage_all_tools_and_options`：遍历 `ToolRegistry::with_builtin_tools()` 的每一个 `tool.id()` 及每个 `OptionSpec::key`，强制断言 5 个 locale 文件全部存在对应翻译 key，缺失即 CI 报错（既解耦又保证永不漏翻）。
  - 编译期嵌入，零运行时磁盘 IO，且后续社区贡献者可以只改单个语言 YAML。
- **`workspace/mod.rs` 模块化拆分**：
  - `workspace/mod.rs`：保留 `FerKitWorkspace` 结构定义与构造（~300 行）；
  - `workspace/actions.rs`：快捷键 Action 处理、主题/语言/缩放/命令面板切换；
  - `workspace/render.rs`：`impl Render for FerKitWorkspace`（标题栏、语言弹窗、主骨架装配）；
  - `workspace/tests.rs`：`#[cfg(test)]` 隔离式 Headless GPUI 集成测试独立成文件。

#### I-14：目录按领域重组、清零非测试 `.unwrap()`、对齐依赖版本
1. **工具目录按 `ToolCategory` 8 大领域重组**：
   - 将当前按迭代批次堆积的 `codec_extra / codec_more / codec_pro`、`data_extra / data_more / data_pro`、`security_extra / security_pro / crypto_more`、`text_more / text_pro`、`network_pro`、`dev_pro / dev_utils`、`media_more`、`ops_more`、`gen_pro`、`time_pro`、`web_text_extra` 统一归纳到与 `ToolCategory` 对应的 8 个清晰目录：
     ```text
     crates/ferkit-core/src/tools/
     ├── json_data/
     ├── codec/
     ├── text_diff/
     ├── crypto_auth/
     ├── format_dev/
     ├── time_cron/
     ├── network_web/
     └── generate_media/
     ```
   - 保持 `Tool::id()` 与公开导出完全兼容，属于纯内部目录整理。
2. **彻底清除非测试 `.unwrap()`**：
   - 修复现存 8 处（`codec_extra.rs:161`、`convert.rs:373,423,778`、`json.rs:302`、`network/x509.rs:133`、`network/ip_cidr.rs:74,75`），在根目录 `Cargo.toml` 的 `[workspace.lints.clippy]` 中评估启用 `unwrap_used = "deny"`（或通过 `#![cfg_attr(not(test), deny(clippy::unwrap_used))]` 仅限制生产代码，测试代码继续允许 `.unwrap()`）。
3. **统一重复依赖版本**：
   - 根目录 `Cargo.toml` 将 `base64 = "0.23"` 对齐检查与 `jsonwebtoken` 等传递依赖共用 `0.22`（或待上游升级后统一），消除 `cargo tree -d` 中的重复编译。
4. **`ferkit-core` 引入 Cargo Features**：
   - 保持 `default = ["full"]` 向后兼容，同时拆分 `crypto`、`media`、`network`、`data`、`text` 等 feature flags，方便外部 Rust 项目按需裁剪嵌入。

---

### 3.4 桌面端体验、CLI 与可观测性缺口

1. **命令面板升级为真模糊搜索（`ToolRegistry::search`）**：
   - 引入 **`nucleo-matcher`**（Helix 编辑器同款纯 Rust 极速模糊匹配器），同时支持搜工具 ID、英文名、当前 locale 本地化名称、别名与关键词（例如搜 `"jsfmt"` → `json-format`、`"b64d"` → `base64-decode`、`"简繁"` → `cjk-text`），并返回匹配字符下标以供命令面板高亮命中字符。
2. **完善 `WorkspaceConfig` 持久化字段**：
   - 扩展 `state.json`（均加 `#[serde(default)]` 保证向后兼容）：
     - `window_bounds: Option<WindowBoundsState>`（x/y/width/height + 是否最大化，启动时校验落在当前显示器可视范围内）
     - `sidebar_width: Option<f32>`、`sidebar_collapsed: bool`
     - `split_ratio: Option<f32>`
     - `tool_options: HashMap<String, ToolOptions>`（可选：记住常用工具的非敏感选项，**显式过滤所有 `OptionSpec::secret == true` 的字段**，严禁把密钥/口令写入 `state.json`！）
3. **建立轻量级结构化日志与诊断**：
   - 在 `ferkit-cli` 与 `ferkit-gpui` 接入已在 `Cargo.lock` 里的 **`tracing`** + `tracing-subscriber`（或 `log` + `env_logger`），默认安静，通过 `FERKIT_LOG=info|debug` 开启，把配置写入失败、热键注册冲突、剪贴板访问失败、文件读写异常、MCP 请求耗时全部打入可控日志。
4. **CLI 增加 `-o / --out <FILE>` 与 `--raw-binary`**：
   - 当工具返回 `ToolOutput::Binary`（如 `qr-generate` PNG、`image-inspect` 去元数据转换结果）或大文本时，支持 `ferkit run qr-generate -o qr.png` 直接落盘原始字节，无需二次解码 Data URI。

---

### 3.5 测试深度、基准测试、CI 与发布打包基建

1. **引入标准合规测试向量与模糊/属性测试**：
   - 为关键解析/编解码/转换工具补充 RFC/规范级边界用例（空输入、超大输入截断、非法 UTF-8、深度嵌套防栈溢出、Unicode 代理对、RTL/零宽字符、跨时区 DST）。
   - 对所有带 `inverse_tool_id` 的工具对建立 **Round-trip Property Test**（可复用已在 `Cargo.lock` 的 `proptest`）：验证 `decode(encode(x)) == x` 恒成立且永不 panic。
2. **升级 `ferkit-bench` 到 `criterion`**：
   - `criterion` 已在 `Cargo.lock` 中，将 `ferkit-bench` 从 3 工具手写中位数升级为覆盖 8 大类代表工具的 `criterion` 基准套件（JSON 10 MiB 格式化、`jaq` 查询、`imara-diff` 10 万行对比、Regex 扫描、BLAKE3/SHA-256 大文件、AES-GCM、SmartDetector 64 KiB 采样、Pipeline 串联），支持保存基线做性能回归对比。
3. **补强 CI 质量门禁（`.github/workflows/ci.yml`）**：
   - 修正第 30 行过时文案 `"Run core & CLI tests (50 tools + ...)"` → `"Run core & CLI tests (112 tools + ...)"`；
   - 增加 **MSRV 验证 Job**（校验 `ferkit-core`/`ferkit-cli` 在声明的 `rust-version = "1.89"`、`ferkit-gpui` 在 `1.95` 下实际可编译，若依赖已要求更高版本则如实更新 `rust-version`）；
   - 增加 **`cargo-deny`**（检查许可证兼容性与禁止的重复/废弃依赖）与 **`cargo-audit`**（CVE 漏洞扫描）；
   - Windows CI 增加 `config::tests` 覆写原子保存测试断言。
4. **完善跨平台打包与 Release 流水线**：
   - 设计并生成正式应用图标（SVG 源稿 → macOS `.icns`、Windows `.ico`、Linux PNG）；
   - 升级 `scripts/bundle-macos.sh`：补齐 `CFBundleIconFile`、`CFBundleDocumentTypes`、Universal Binary（`aarch64-apple-darwin` + `x86_64-apple-darwin` + `lipo`）、`create-dmg` 打包与可选 Apple Developer ID 签名/公证（`notarytool`）；
   - 新增 `.github/workflows/release.yml`：打 `v*` tag 自动构建三端 `ferkit` CLI 与 `ferkit-gui` 安装包（macOS `.dmg`、Windows `.msi`/`.zip`、Linux `.AppImage`/`.tar.gz`），生成 `SHA256SUMS.txt` 并发布 GitHub Release；后续可接 Homebrew Tap 与 `crates.io` 发布。

---

## 4. 成熟开源库复用与替换全景方案

通过检查 `Cargo.lock` 与 `cargo tree`，将候选开源库按“引入成本 vs 收益”分为三层决策：

### 4.1 第一层：已在 `Cargo.lock` 间接编译（零/极低增量成本，优先复用）

| 目标文件/模块 | Crate（已在 `Cargo.lock`） | 当前传递来源 | 替代/解决的具体问题 |
|---|---|---|---|
| `aes_gcm.rs` / `kdf_derive.rs` / `password.rs` / `jwt.rs` | **`zeroize`** `1.9` | `ferkit-core` (`bcrypt`/`cipher`) | 自动擦除密钥/口令内存 |
| `security_pro/asn1_decode.rs`（手写 498 行） | **`asn1-rs`** `0.7` + **`oid-registry`** `0.8` | `ferkit-core` (`x509-parser`) | 标准 BER/DER 解析 + 完整 OID 库，删 ~400 行手写代码 |
| `ferkit-gpui/src/config.rs` | **`tempfile`** `3.27` | workspace (`gpui`) | 修复 Windows `fs::rename` 覆盖失败 Bug |
| `dev_pro/semver_tool.rs`（手写 418 行） | **`semver`** `1.0` | workspace | Cargo 官方 SemVer 2.0.0 解析与范围匹配 |
| `text_pro/text_similarity.rs`（手写 329 行） | **`strsim`** `0.11` | workspace (`clap`) | 标准编辑距离 / Jaro-Winkler / Sørensen-Dice |
| `text_pro/glob_test.rs`（手写 280 行） | **`globset`** `0.4` | workspace (`rust-embed`) | ripgrep 同款精确 Glob 引擎 |
| `web_text_extra/markdown.rs`（手写 716 行） | **`markdown`** `1.0` (`markdown-rs`) | workspace (`gpui-component`) | 完整 CommonMark + GFM 规范与安全 HTML 输出 |
| `data_more/html_to_markdown.rs` 手写 tokenizer | **`html5ever`** `0.27` | workspace (`gpui-component`) | WHATWG HTML5 标准解析器，容错残缺 HTML |
| `ferkit-gpui/src/i18n.rs`（5,017 行） | **`rust-i18n`** `4.2` | workspace (`gpui-component`) | 拆分为 5 个 YAML 语言资源文件，编译期嵌入 |
| 扩展名↔MIME 手写表 | **`mime_guess`** `2.0` | workspace | 完整 IANA MIME 映射表 |
| `web_text_extra/http_headers.rs` | **`httparse`** + **`http`** | `Cargo.lock` | 标准 HTTP/1.x 零拷贝解析 |
| 全局日志缺失 | **`tracing`** / **`log`** | `Cargo.lock` | 可控诊断日志 |
| `ferkit-bench` | **`criterion`** | `Cargo.lock` | 统计学基准测试与回归对比 |
| SVG 导出增强 | **`resvg`** + **`usvg`** | `Cargo.lock` | 纯 Rust SVG 渲染与 SVG→PNG 导出 |

### 4.2 第二层：强推荐新增引入（显著消除 Bug、符合 RFC 标准）

| 目标文件/模块 | 推荐 Crate | 预期收益 | 注意事项 |
|---|---|---|---|
| `data_more/json_schema_validate.rs`（666 行） | **`jsonschema`** | 完整 Draft 4~2020-12，修掉 `uniqueItems` 键序 Bug | 禁用远程 HTTP `$ref` 保持 100% 离线 |
| `data_pro/json_path.rs`（612 行） | **`serde_json_path`** | 严格遵循 RFC 9535，通过官方 CTS | 确认过滤表达式与当前示例完全兼容 |
| `data_pro/json_patch_apply.rs`（373 行） | **`json-patch`** | RFC 6902 原子性 + RFC 7396 + 自动生成 diff | 体积小、API 简洁 |
| `security_pro/ssh_key.rs`（403 行） | **`ssh-key`** (RustCrypto) | 官方 OpenSSH 公私钥/证书/`known_hosts` | 与已有 `ed25519-dalek`/`p256`/`rsa` 同生态 |
| `media_more/image_inspect.rs` | **`kamadak-exif`** | 读取真实 EXIF/TIFF/GPS 标签，消除 4 字节误报 | 纯 Rust 无 `unsafe` |
| `codec_extra.rs` HTML 解码 | **`html-escape`** | 覆盖全部 2,125 HTML5 命名实体 | 零依赖、极轻 |
| `codec_pro/email_inspect.rs`（333 行） | **`mail-parser`** | 完整 RFC 5322 / MIME / Multipart / 附件 | 显著优于手写 header 分割 |
| `codec_pro/cookie_parse.rs`（256 行） | **`cookie`** | 标准 RFC 6265 解析与属性校验 | 极轻 |
| `codec_more/punycode_qp.rs` | **`quoted_printable`** | 标准 RFC 2045 QP 编解码 | 极轻 |
| `codec_more/base_codec.rs` | **`bs58`** + **`bech32`** | 标准 Base58Check + BIP-173/350 Bech32m | 极轻 |
| `time_pro/ical_tool.rs`（435 行） | **`icalendar`** + **`rrule`** | RFC 5545 完整支持（`EXDATE`/`BYSETPOS`/DST） | 确认与 `chrono` 版本对齐 |
| `registry.rs` 搜索 | **`nucleo-matcher`** | Helix 同款极速模糊匹配 + 高亮索引 | 纯 Rust、极轻 |
| `security_extra/aes_gcm.rs` SM4-CBC | **`cbc`** (RustCrypto) | 替换手写 CBC/PKCS#7 循环 | 与 `cipher 0.5` 版本匹配 |

### 4.3 第三层：按体积/架构权衡后决定

| 目标模块 | 候选 Crate | 收益 | 权衡点与建议策略 |
|---|---|---|---|
| `ferkit-cli/src/mcp.rs` | **`rmcp`**（官方 Rust MCP SDK） | 自动紧跟 MCP 规范演进，支持 Streamable HTTP / Resources / Prompts / Sampling / Progress | `rmcp` 引入 `tokio` 异步运行时，会增大 `ferkit` CLI 体积与冷启动时间。**建议**：若近期仅定位本地高速 `stdio` MCP，直接修补现有 700 行手写实现即可；若明确规划 Streamable HTTP 远程服务或双向 Sampling，则迁移至 `rmcp`。 |
| `text_pro/llm_token.rs` | **`tiktoken-rs`** / `bpe-openai` | 真实 `o200k_base` / `cl100k_base` 零误差 BPE 分词 | 词表增重约 2–4 MB；建议挂在 `ferkit-core` 的可选 feature `tiktoken`（桌面端默认开启，轻量 CLI 可按需关闭）。 |
| `data_more/code_format.rs` | **`lightningcss`** + **`oxc_parser`/`oxc_codegen`** | AST 级工业标准 CSS/JS/TS 压缩与格式化，彻底消除 ASI/正则/模板字符串 Bug | 会明显增加编译耗时与产物体积；建议评估是否挂在 `code-ast` feature，或先修补词法器再择机切入 `oxc`。 |
| `text_pro/cjk_text.rs` | **`opencc-rust`** / `ferric-opencc` | 词组级简繁（大陆/台湾/香港地区用词） | 必须核验纯 Rust 无 C/C++ FFI 且满足 `#![forbid(unsafe_code)]`；若不满足则采用“纯 Rust 轻量高频词组表 + 单字表”替代。 |

---

## 5. 分阶段执行路线图（Phase 0 ~ Phase 3）

### Phase 0：P0 止血、安全加固与推送就绪（预计 0.5 ~ 1 天）
- [x] **P0-1** `crates/ferkit-gpui/src/config.rs`：使用 `tempfile::NamedTempFile::new_in` + `.persist()` 修复 Windows 覆写原子保存，增加连续覆写回归测试；接入错误日志不再吞错。
- [x] **P0-2** `crates/ferkit-cli/src/mcp.rs`：
  - `ferkit_pipeline` 与 `ferkit_detect` 严格执行 `session.allowed_categories` 白名单过滤；
  - 补齐 `initialize` 状态机校验、按协商版本门控 `structuredContent`、全量工具补齐 `annotations`、二进制图片返回 `ImageContent`；
  - 在 `crates/ferkit-cli/tests/cli_and_mcp.rs` 补全对应安全与协议合规测试。
- [x] **P0-3** 密码学安全加固：
  - `ferkit-core` 引入 `zeroize` 对 `aes_gcm`、`kdf_derive`、`password`、`jwt` 密钥缓冲清零；
  - `aes_gcm.rs` 的 SM4-CBC 接入 `cbc` crate、拒绝非空 `aad`、统一解密失败报错、移除硬编码默认密钥（同步调整 `webhook.rs`、`kdf_derive.rs` 默认值与样例）。
- [x] **P0-4** `crates/ferkit-gpui/src/workspace/samples.rs`：将合成 AWS/GitHub/Stripe 凭据改为编译期 `concat!` 拼接，消除 GitHub Push Protection 误报。
- [x] **P0-5** `.github/workflows/ci.yml` 修复 `"50 tools"` 过时描述；对齐 `base64` 重复版本；清除非测试代码最后 8 处 `.unwrap()`。
- **Phase 0 完成定义（DoD）**：`cargo fmt --check` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace` 全绿，Windows 覆写测试与 MCP 分类隔离测试通过。

### Phase 1：解除架构耦合与核心交互补齐（预计 1.5 ~ 2 天）
- [x] **P1-1** 在 `ferkit-core::Tool` 新增 `syntax_languages`、`output_extension`、`preview_kind`、`invert_options`、`sample_input`、`is_deterministic` 默认方法，把散落在 GPUI 7 个文件的 112 工具分支全部收口回各工具本身，同时补齐遗漏的文件扩展名映射。
- [x] **P1-2** 将 `crates/ferkit-gpui/src/i18n.rs`（5,017 行）迁移至 `rust-i18n` 的 5 个 YAML 文件，并增加自动化全量覆盖率单测。
- [x] **P1-3** 将 `crates/ferkit-gpui/src/workspace/mod.rs`（1,991 行）拆分为 `mod.rs`、`actions.rs`、`render.rs`、`tests.rs`。
- [x] **P1-4** 命令面板 `ToolRegistry::search` 接入 `nucleo-matcher` 真模糊匹配与命中高亮。
- [x] **P1-5** `WorkspaceConfig` 增加窗口位置/尺寸、侧边栏宽度/折叠、分栏比例与非敏感工具选项持久化；接入 `tracing` 诊断日志；`ferkit-cli` 增加 `-o / --out <FILE>` 二进制直出。
- **Phase 1 完成定义（DoD）**：新增一个示例工具仅需改动 `ferkit-core` 1 个文件 + 5 个 locale YAML 即可在 CLI / MCP / GPUI 自动获得语法高亮、扩展名、预览与样例。

### Phase 2：高价值开源库替换与目录规整（预计 2 ~ 3 天）
- [x] **P2-1 第一批（`Cargo.lock` 已有 crate，零增量）**：
  - `asn1_decode.rs` → `asn1-rs` + `oid-registry`
  - `semver_tool.rs` → `semver`
  - `text_similarity.rs` → `strsim`
  - `glob_test.rs` → `globset`
  - `markdown.rs` → `markdown` (`markdown-rs`)
  - `html_to_markdown.rs` → `html5ever`
- [x] **P2-2 第二批（核心 Bug 与 RFC 标准合规）**：
  - `json_schema_validate.rs` → `jsonschema`（彻底修 `uniqueItems` 与 Draft 2020-12）
  - `json_path.rs` → `serde_json_path`（RFC 9535）
  - `json_patch_apply.rs` → `json-patch`（RFC 6902 原子性）
  - `image_inspect.rs` → `kamadak-exif`（真实 EXIF 解析）
  - `codec_extra.rs` → `html-escape`（全量 HTML5 实体）
  - `ssh_key.rs` → `ssh-key`；`email_inspect.rs` → `mail-parser`；`cookie_parse.rs` → `cookie`；`punycode_qp.rs` → `quoted_printable`；`base_codec.rs` → `bs58` + `bech32`；`ical_tool.rs` → `icalendar` + `rrule`
  - `sql_bind.rs` 数值字面量校验 + `totp.rs` HOTP 支持
  - `code_format.rs` 决策采用 `lightningcss` + `oxc` 或加固 JS 词法器
- [x] **P2-3 目录与特性整理**：
  - `crates/ferkit-core/src/tools/` 按 8 大 `ToolCategory` 领域重组；
  - `ferkit-core/Cargo.toml` 增加按领域划分的 Cargo features（`default = ["full"]`）；
  - 评估接入 `tiktoken-rs`（可选 feature）与 `cjk_text` 词组表增强。
- **Phase 2 完成定义（DoD）**：每替换 1 个工具必须保留或新增对应规范测试向量，确保对外 `Tool::id()`、选项名与结构化 JSON 输出保持向后兼容（或明确在 Changelog 注明变更）。

### Phase 3：质量护城河、性能基准与多端发布（预计 1 ~ 2 天）
- [x] **P3-1** 补充 `proptest` 双向工具 Round-trip 属性测试与关键解析器边界/畸形输入回归集。
- [x] **P3-2** `ferkit-bench` 迁至 `criterion`，覆盖 8 大类工具核心路径。
- [x] **P3-3** `.github/workflows/ci.yml` 增加 MSRV Job、`cargo-deny`、`cargo-audit`；配置 `#![cfg_attr(not(test), deny(clippy::unwrap_used))]`。
- [x] **P3-4** 设计正式图标资源（`.icns`/`.ico`/PNG），完善 `scripts/bundle-macos.sh`（图标 + Universal Binary + DMG + 公证钩子），新增 `.github/workflows/release.yml` 打通 macOS / Windows / Linux 自动化发版与校验和发布。

---

## 6. 重构过程通用工程约束

1. **红线不变**：保持全工作区 `#![forbid(unsafe_code)]`、100% 离线零遥测（所有新引入的解析器如 `jsonschema` 必须关闭远程网络拉取）、所有工具继续支持 `CancellationToken` 与 `try_borrow_*` 零拷贝安全读取。
2. **小步提交与可回滚**：按上述 `P0-1`、`P0-2`…… 颗粒度独立提交，每个 Commit 均须通过：
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
3. **依赖审慎准入**：新增任意外部 crate 前，检查三项指标——许可证与 `MIT OR Apache-2.0` 兼容、无非必要 C/C++ 系统库依赖、不引入重复大版本冲突（`cargo tree -d --workspace` 核查）。
4. **文档同步更新**：每次完成一个 Phase 后，同步刷新 `README.md`、`CONTRIBUTING.md` 及本文档勾选状态，确保文档与代码实现零漂移。
