# FerKit (`ferkit`)

[English](./README.md) | **简体中文**

**MIT / Apache-2.0 开源 · 跨平台（macOS / Windows / Linux）· `#![forbid(unsafe_code)]` · CLI + MCP + GPUI 三形态极速离线开发者百宝箱**

FerKit 将开发者日常、安全审计、云原生与 API 研发最高频的 **162 个离线原子工具**（涵盖 JSON 修复/扁平化与体积分析/JSONPath/语义 Diff/RFC 6902 & Merge Patch 应用/Draft 4~2020-12 Schema 校验/`jq` 查询、PHP 序列化与移动多语言资源转换、MessagePack/CBOR/Protobuf Wire 无 Schema 解码、JSON 一键推导 Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema、XML/YAML/TOML/CSV/INI/Properties/Query 与表格/SQL INSERT/LaTeX 互转、`.env` 脱敏互转与双栏对比、10 万行级 Histogram Diff 与文本相似度、JWT/SAML/OAuth2 PKCE/ASN.1 BER·DER/SSH 公钥 Randomart、密钥扫描与脱敏、HAR 抓包脱敏与分析、数据库连接串/SPF·DMARC·PTR/URL 构建/CIDR 子网划分/国际电话号码解析、Glob 通配符与 Nginx·Logfmt·NDJSON 日志聚合、中文盘古混排/人民币大写/词组级简繁转换、LLM Token 精确 BPE 计数与分块、MyBatis/JDBC SQL 参数绑定、SemVer 范围匹配、HTML/SVG 转 React JSX、IANA 时区夏令时与 SLA 停机预算、iCalendar `.ics`/RRULE、目录树/ASCII 表格/离线 `.gitignore` 与 SEO Meta/Open Graph、15 主题离线速查表、二维码/条形码/真实 EXIF 与图像处理、PDF 合并拆分检视渲染、DOCX/Markdown 互转、压缩包与目录对比去重、Git/依赖包差异与基准统计等）整合进单一纯 Rust 核心引擎（`ferkit-core`），同时提供：

- **Unix 管道友好的 CLI（`ferkit`）**：支持 `stdin/stdout`（支持原始二进制字节管道输入，如 `qr-generate --raw-binary | qr-decode`）、`-n`/`--no-newline`、`--file` 文件输入（哈希等工具支持流式读取）、`--right`/`--right-file` 双栏对比输入、`-O`/`--out <FILE>` 输出直写文件（自动解码 PNG/JPEG/SVG 等二进制结果）与 `--raw-binary` 原始字节直出 stdout、多步串联配方（`ferkit pipe`）、基于 64 KiB 前缀的剪贴板/输入智能识别（`ferkit detect`）、一键导出 MCP 客户端配置（`ferkit mcp print-config`）、Shell 自动补全（`ferkit completions zsh|bash|fish`）与 `--output json` 结构化输出；设置 `FERKIT_LOG=info|debug` 可开启 `tracing` 诊断日志
- **AI Coding Agent 原生 MCP Server（`ferkit mcp`）**：基于 JSON-RPC 2.0 `stdio` 暴露全部 **162 个原子工具 + `ferkit_pipeline` + `ferkit_detect`（共 164 个 MCP 工具）**，支持 **`--categories` 按分类按需裁剪工具集**（`ferkit_pipeline` 与 `ferkit_detect` 同样严格执行该白名单）、`initialize` 状态机校验与协议版本协商、**非阻塞 `notifications/cancelled` 取消协作**、按版本门控 `structuredContent`（图片结果通过标准 `ImageContent` 返回且自动去重避免 base64 双倍膨胀）、全量工具 `annotations`（`readOnlyHint` / `destructiveHint` / `idempotentHint` / `openWorldHint`）以及严格 Schema 参数校验，支持 `ferkit mcp print-config --client claude-code|cursor|claude-desktop|codex` 一键生成配置
- **GPUI + GPUI Kit 1.0 桌面端（`ferkit-gui`）**：支持 **5 语言（中/繁/英/日/韩）YAML 资源文件（`rust-i18n` 编译期嵌入 + `sys-locale` Windows/macOS/Linux 原生语言检测 + 全量覆盖率单测）与跨语言模糊搜索**、**设置面板（`Cmd+,` / `Ctrl+,`：语言、主题、剪贴板自动识别开关、可配置全局唤醒热键、清理历史与重置选项）**、**常用工具星标收藏置顶（`★`）与最近使用**、**按标签页独立隔离的参数与缓冲区**、**19 个双栏对比视图（`text-diff` / `json-diff` / `json-patch-apply` / `json-schema-validate` / `list-compare` / `text-similarity` / `sql-bind` / `env-diff` / `file-compare` / `yaml-diff` / `text-template` / `code-diff` / `openapi-diff` / `csv-join` / `csv-diff` / `image-diff` / `image-watermark` / `directory-diff` / `package-diff`）与原生虚拟滚动 Diff 视图**、**智能 `Swap & Flip` 一键输出回填并反转编解码工具或方向**、**拖拽与打开任意本地二进制/文本文件（PNG/JPEG/WebP/Gzip/Zstd 等直接以 `ToolInput::File` 零转换执行）**、**可输入数值步进器（`NumberInput`）与可搜索下拉框（`Select`）及密钥掩码切换**、**亮暗主题切换与后台防抖原子写盘配置持久化（窗口位置/尺寸、侧边栏宽度/折叠、分栏比例及过滤密钥后的非敏感工具选项与流水线配方，`FERKIT_LOG=info|debug` 诊断日志）**、**正则编辑器实时区间高亮**、**支持任意 162 工具搜索添加与配方保存/单步参数编辑及中间输出预览的可视化 Pipeline 编排器**、**底部实时状态栏**与**零轮询事件驱动全局热键剪贴板识别**

## 环境要求（MSRV）

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`：Rust **1.89+**
- `ferkit-gpui`（GPUI 桌面端）：Rust **1.100+**（`gpui-kit 1.0` 的 `gpui-macros 0.3.0` 使用 Rust 1.100 才稳定的 `str::trim_prefix_suffix`，1.99 及以下无法编译）

## Cargo Features（按领域裁剪 `ferkit-core`）

默认启用 `full`，包含全部 162 个工具与 `tiktoken` 精确分词：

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
| `table-data-core` / `parquet-viewer` | 不含 Arrow/Parquet 重依赖的轻量表格子集（`table-data-core`）及可选 `parquet-viewer` | `TableData` |
| `image-design` | 图片对比、压缩、裁剪、水印、图标和 CSS 等 10 个工具 | `ImageDesign` |
| `file-docs` | PDF、DOCX/Markdown、压缩包、文件类型、路径互转、目录对比与去重等 11 个工具（`file-docs-core` + `pdf-render`） | `FileDocs` |
| `file-docs-core` / `pdf-render` | 不含 PDF 光栅渲染的轻量文件/文档子集（`file-docs-core`）及可选 `pdf-render`（`hayro`） | `FileDocs` |
| `tiktoken` | 可选启用 `tiktoken-rs`（`o200k_base` / `cl100k_base` 精确 BPE 计数），`full` 默认包含 | — |
| `full` | 以上全部 11 个领域 Feature（162 个工具）+ `tiktoken`（默认） | — |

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
├── Cargo.toml                  # Workspace 根配置（unsafe_code = "forbid", LTO Thin 发布优化, 依赖版本统一）
├── rustfmt.toml                # 统一 Rust 格式化规范
├── deny.toml                   # cargo-deny 许可证/来源/重复依赖策略
├── .cargo/audit.toml           # cargo-audit 忽略策略（仅离线/未维护提示）
├── CONTRIBUTING.md             # 5 分钟新增一个工具的开发指南
├── scripts/gen-icons.py        # SVG 源稿 → PNG / .icns / .ico 图标生成脚本
├── scripts/bundle-macos.sh     # 一键构建 Universal `.app`（.icns + DMG + 公证钩子 + ad-hoc/Developer ID 签名）
├── assets/icons/               # 正式图标资源（SVG 源稿与生成的 PNG/.icns/.ico）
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
    │       ├── table_data/     # TableData 工具
    │       ├── image_design/   # ImageDesign 工具
    │       ├── file_docs/      # FileDocs 工具
    │       ├── samples.rs / util.rs / mod.rs
    ├── ferkit-cli/             # `ferkit` 命令行 + `ferkit mcp` (支持 `--categories` 裁剪) + `ferkit completions`
    ├── ferkit-gpui/            # `ferkit-gui` GPUI 桌面应用（模块化 workspace / 收藏夹 / 多标签隔离 / 双栏对比与原生 Diff / 拖拽二进制 / Pipeline 画布 / Headless 测试 / 5 语言 YAML）
    └── ferkit-bench/           # Criterion 基准套件（覆盖 11 大类代表工具、SmartDetector 64 KiB 采样与 Pipeline 串联）
```

## 内置 11 大分类 · 162 个离线工具一览

| 分类 | 内置工具 ID |
| :--- | :--- |
| **JSON & Data Formats (19)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (RFC 9535 JSONPath：`$..`/`[*]`/切片/过滤与路径列表) · `json-repair` (修复 JSON5/LLM/Python 字典与注释/单引号/尾逗号) · `json-flatten` (扁平化/嵌套还原/体积占比分析) · `json-patch-apply` (RFC 6902 原子 Patch / RFC 7396 Merge Patch，失败不污染原文档) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (MsgPack / CBOR / Protobuf Wire 无 Schema 解码) · `json-schema-gen` (推导 Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` (`.env` ↔ JSON/YAML/TOML/Export/Docker + 脱敏) · `json-diff` (双栏语义 JSON Diff & RFC 6902 Patch) · `json-schema-validate` (双栏 Draft 4~2020-12 离线 Schema 校验，修复 `uniqueItems` 键序误判) · `table-convert` (表格 ↔ MD/ASCII/Unicode/HTML/SQL INSERT/CSV/TSV/JSON/LaTeX + Excel 剪贴板与行列转置) · `php-serialize` (PHP `serialize()`/数组 ↔ JSON) · `i18n-convert` (Android XML / iOS `.strings` / Gettext `.po` / JSON 互转) · `jsonl-convert` · `json-tree` · `json-mock` · `yaml-diff` |
| **Auth, Hashing & Certs (17)** | `x509-decode` (PEM 证书链 / DER SSL 解析) · `asn1-decode` (基于 `asn1-rs` + `oid-registry` 的递归 ASN.1 BER/DER TLV 与 X.509 OID 解码) · `ssh-key` (OpenSSH 公钥/`known_hosts` 指纹、Randomart 与 RFC 4716) · `jwt-decode` (防算法混淆验签) · `jwt-sign` (12 算法 JWT 签发) · `saml-decode` (SAML 2.0 URL+Base64+Deflate 解码与声明提取) · `oauth-pkce` (OAuth 2.0 PKCE S256 生成/派生/校验与授权 URL) · `secret-scan` (离线扫描并脱敏 AWS/GitHub/Stripe/JWT/私钥等敏感凭证) · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, 国密 SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, 识别, HMAC, 流式哈希) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / 国密 SM4-CBC，CBC 拒绝非空 AAD，`zeroize` 擦除密钥缓冲) · `totp` (RFC 6238 TOTP 与 RFC 4226 HOTP、`otpauth://totp/` & `otpauth://hotp/` 生成/解析) · `webhook-verify` (Stripe/GitHub/Slack/Standard Webhooks 常量时间验签) · `keygen` (Ed25519/ECDSA/RSA 密钥对) · `pem-jwk` (PEM ↔ JWK/JWKS & CSR) · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (21)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd & Zip-Bomb 防护) · `base64-encode` · `base64-decode` (Data URI & MIME 嗅探) · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` (完整 HTML5 命名/数字/十六进制实体解码) · `unicode-escape` · `unicode-unescape` · `string-escape` (JSON/Shell/SQL) · `base-codec` (Base32/58/62/Ascii85/Bech32/Bech32m) · `text-binary` (二进制/十进制/Hexdump/端序翻转) · `classic-cipher` (ROT13/47/Caesar/XOR/Morse/NATO) · `punycode-qp` (IDNA/QP RFC 2045/RFC 2047) · `byte-codec` (Protobuf Varint/ZigZag、Base45、Rust/C/Python 字节数组、Data URI 检视) · `email-inspect` (RFC 5322 / MIME `.eml` 解析与邮箱规范化) · `cookie-parse` (RFC 6265 `Cookie` / `Set-Cookie` 解析审计与构建) · `charset-convert` |
| **Network, URL & HTTP (15)** | `curl-parse` (cURL → JSON/`fetch`/`reqwest`/`requests`/`go-http`/`java-okhttp`/`kotlin`/`swift`/`axios`/`php`/`csharp` 共 11 目标) · `url-parse` · `url-build` (键值/JSON 构建排序编码 URL) · `ip-cidr` (IPv4/IPv6 子网计算) · `ip-subnet-split` (CIDR 等分划分子网、重叠检测与包含判断) · `http-status` · `http-headers` (Cookie 提取 & OWASP 安全头审计) · `user-agent` · `url-defang` (IOC Defang/SafeLinks/UTM 清理) · `net-lookup` (IPv4 转换/IP 段归并/ULA/MAC OUI/MIME/端口) · `har-sanitize` (HAR 抓包敏感信息脱敏与慢请求分析) · `db-conn-str` (Postgres/MySQL/Redis/Mongo/SQLite 连接串解析与构建) · `dns-records` (SPF/DMARC/DKIM/CAA 解析、IP→PTR 与 DMARC 生成) · `openapi-diff` · `phone-format` (国际/本地电话号码解析、地区识别与 E.164/RFC3966 格式化) |
| **Text, Regex & Diff (18)** | `text-diff` (Histogram/Myers) · `text-similarity` (双栏 Levenshtein/Dice/Jaccard/余弦相似度) · `regex-test` (实时高亮与替换，线性时间防 ReDoS 退化) · `glob-test` (`.gitignore` / Glob 路径通配符批量测试) · `log-parse` (Nginx/Logfmt/NDJSON 日志解析与聚合) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` (盘古中英加空格、全/半角、人民币财务大写、词组级简繁互转与脚本统计) · `llm-token` (离线启发式估算或 `tiktoken` 精确 BPE 计数、可配置单价/上下文窗口与重叠分块) · `list-compare` (双栏集合运算) · `list-convert` (批量转 SQL `IN`/JSON/YAML/Rust/Python/Go) · `text-extract` (离线提取 IOC/URL/Email/哈希/JWT/UUID) · `text-clean` (去 ANSI、PII 脱敏、去零宽字符) · `unicode-inspect` · `file-compare` · `code-diff` |
| **SQL, XML, Markdown & Dev (24)** | `sql-format` · `sql-bind` (双栏 MyBatis/JDBC `?`/`$1`/`:param` SQL 参数绑定与格式化，严格校验数值字面量并输出 warning) · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` (HTML/SVG → React JSX/TSX 组件、SVG 压缩与 CSS Data URI) · `code-format` (CSS/SCSS/HTML/JS/TS/JSX/TSX 格式化) · `semver-tool` (SemVer 2.0.0 解析/升级/排序/npm & Cargo 范围匹配) · `env-diff` (双栏 `.env` 配置对比与密钥脱敏) · `docker-compose` (`docker run` ↔ `compose.yaml`) · `color-convert` (`#HEX`/RGB/HSL/OKLCH/CMYK、Tailwind 50–950 色阶与双色 WCAG AA/AAA 对比度) · `number-base` · `chmod-calc` · `math-bitwise` (公式/位运算/IEEE-754/单位换算) · `cheatsheet` (15 主题离线速查：Git/Docker/K8s/jq/Nginx/Vim/tmux/SQL/Markdown/Regex/HTTP/Chmod/Cron/ASCII/ANSI) · `xml-query` · `text-template` · `sql-transpile` · `keycode-info` · `benchmark` (多组耗时均值/中位数/标准差/P95/P99 对比) · `git-log-format` · `git-branch-name` · `package-diff` (双栏 Cargo/npm 依赖差异) · `human-readable` (数字/字节/时长/单位格式化与反向解析) |
| **Time & Cron (5)** | `timestamp` (秒/毫秒/微秒/纳秒/ISO-8601、批量转换与时间差值) · `timezone-convert` (基于 IANA 数据库的全球时区与夏令时转换) · `cron-explain` (5 段 Unix & 6/7 段 Quartz/AWS Cron) · `duration-sla` (ISO-8601/人类时长、SRE SLA 停机预算与传输带宽 ETA) · `ical-tool` (RFC 5545 `.ics` 日历解析、`RRULE` 展开与事件生成) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7 / ULID / NanoID / KSUID / Snowflake / ObjectId) · `id-inspect` · `password-gen` (强密码/Token/BIP-39 中英文助记词/熵审计) · `qr-generate` (Unicode/SVG/PNG/Wi-Fi、Logo/配色/圆角) · `qr-decode` · `barcode-gen` (Code 128 / Code 39 / EAN-13 / EAN-8 / UPC-A / Data Matrix) · `svg-placeholder` · `image-inspect` (基于 `kamadak-exif` 的真实 EXIF/GPS/方向/曝光读取、ICC 色彩分析、元数据剥离/缩放与 AVIF 导出) · `ascii-tree` (路径/缩进目录树与 Unicode/ASCII 框线表格) · `gitignore-gen` (15+ 技术栈离线 `.gitignore`/`.dockerignore` 组合器) · `meta-tags` (SEO Meta/Open Graph/Twitter Card/JSON-LD/`robots.txt`) · `lorem-gen` (占位文本 & Mock 用户 JSON) |
| **Tables & Data Analysis (10)** | `csv-query` · `csv-stats` · `csv-join` · `csv-diff` · `csv-pivot` · `excel-convert` · `parquet-viewer` · `data-dedup` · `fixed-width` · `data-profile` |
| **Images & Design (10)** | `image-diff` · `image-compress` · `image-crop` · `image-palette` · `image-watermark` · `favicon-gen` · `svg-optimize` · `color-blindness` · `gradient-gen` · `css-shadow` |
| **Files & Documents (11)** | `path-convert` (Windows/Unix/File URI/UNC 路径互转) · `pdf-merge` · `pdf-split` · `pdf-inspect` · `pdf-to-image` · `docx-markdown` · `markdown-preview` · `archive-inspect` (ZIP/TAR/TAR.GZ) · `file-type` (魔数真实格式识别) · `directory-diff` (双栏目录对比) · `duplicate-files` (重复文件检测与空间估算) |

## 安装与升级

在 [Releases](https://github.com/AllureCurtain/ferkit/releases) 选择版本，用同一发行页的 `SHA256SUMS.txt` 核对下载文件。首个版本发布前，可在源码根目录运行 `cargo build --locked --release -p ferkit-cli -p ferkit-gpui`，产物位于 `target/release/`。

- macOS 用户打开 Universal DMG，将 FerKit.app 拖入「应用程序」。CLI 位于 `/Applications/FerKit.app/Contents/MacOS/ferkit`，独立 CLI 也提供通用版 tar.gz。
- Windows x64 用户运行 MSI 安装到当前用户目录，重新打开终端后可使用 `ferkit`。也可解压 ZIP 直接启动。MSI 版本可从系统「已安装的应用」卸载。
- Linux x64 用户给 AppImage 增加执行权限后启动，或解压 tar.gz 后运行 `./ferkit-gui` 和 `./ferkit`。桌面端需要图形会话和可用的 GPU 驱动。
- **包管理器分发清单（`packaging/`）**：仓库内置面向 **Homebrew**（`packaging/homebrew/ferkit.rb` CLI Formula 与 `packaging/homebrew/ferkit-cask.rb` macOS Cask）、**Scoop**（`packaging/scoop/ferkit.json`）和 **Winget**（`packaging/winget/AllureCurtain.FerKit*.yaml`，v1.6.0 schema）的清单模板。发版生成 `SHA256SUMS.txt` 后，可运行 `python3 scripts/update-manifests.py --version <VERSION> --checksums path/to/SHA256SUMS.txt`（支持 `--dry-run`）一键刷新全部版本号与 SHA-256。
- 升级时退出旧版，运行新版 MSI 或替换原应用。设置中的「检查更新」访问 GitHub 发布页 API，发现新版本后可打开下载页。启动检查默认关闭。工具执行、剪贴板检测、配方与草稿处理均在本机进行。

## 快速上手

### 1. CLI、代码生成、Webhook 验签与管道工作流

```bash
# 查看全部 162 个已注册工具与分类，或查看单个工具的 JSON Schema 描述
cargo run -p ferkit-cli -- tools list
cargo run -p ferkit-cli -- tools describe json-schema-gen

# 双栏 JSON 语义 Diff（生成 RFC 6902 JSON Patch）
cargo run -p ferkit-cli -- run json-diff '{"a":1,"b":2}' --right '{"a":1,"b":3,"c":4}' -o format=json-patch

# 从任意 JSON 载荷一键推导带 #[serde(rename)] 的 Rust 结构体
cargo run -p ferkit-cli -- run json-schema-gen -o target=rust-serde -o root_name=PaymentEvent \
  '{"orderId":"ord_01","type":"checkout.paid","amountCents":4900}'

# 64KB 常量内存流式计算大文件 SHA-256 / 国密 SM3，使用 -n 抑制尾部换行
cargo run -p ferkit-cli -- -n run hash --file ./Cargo.lock -o algorithm=sha256

# 本地生成并校验 Stripe Webhook 签名头（常量时间比对）
cargo run -p ferkit-cli -- run webhook-verify -o provider=stripe -o secret=whsec_test_123 \
  '{"id":"evt_1","type":"checkout.session.completed"}'

# 生成二维码 PNG 并直接写出二进制文件（无需手动解析 Data URI）
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri -O qr.png

# 生成二维码 PNG 并以原始二进制字节直出 stdout
cargo run -p ferkit-cli -- run qr-generate "https://ferkit.dev" -o render=png-data-uri --raw-binary > qr.png

# 生成二维码 Data URI 并直接管道离线解码回原文
cargo run -p ferkit-cli -- pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"

# 列出并执行项目目录 .ferkit/recipes/ 下的团队共享配方
cargo run -p ferkit-cli -- recipes list
cargo run -p ferkit-cli -- recipes run <recipe-name> "input payload"

# 生成 Zsh / Bash / Fish 自动补全脚本
cargo run -p ferkit-cli -- completions zsh > ~/.zfunc/_ferkit
```

> 注：CLI 中 `-o key=value` 用于设置工具选项，`-O <FILE>` / `--out <FILE>` 用于将结果写入文件，`--raw-binary` 将二进制结果直接输出到 stdout；`ferkit recipes list` / `ferkit recipes run` 用于发现并执行 `.ferkit/recipes/` 中的项目配方。

### 2. 挂载为 Claude Code / Cursor / Codex 的 MCP Server

支持全量挂载（164 个 MCP 工具）、`--mode router` 渐进式发现（仅暴露 5 个元工具，大幅节省上下文 Token）、`--profile <core|web|crypto|data|docs|minimal|full>` 场景预设，或使用 `--categories` 按分类按需裁剪；非图片类二进制产出（如 PDF、DOCX、XLSX、ZIP 及压缩包）会以标准 MCP `EmbeddedResource` 二进制附件（`blob` + `mimeType`）返回，图片类产出则以去重 `ImageContent` 返回。也可直接用 `ferkit mcp print-config` 一键生成各客户端配置：

```bash
# 推荐：渐进式路由模式（仅暴露 5 个元工具，按需发现并调用全部 162 个工具，显著节省上下文 Token）
ferkit mcp --mode router
ferkit mcp print-config --client claude-code --mode router

# 按场景预设裁剪（可选：core | web | crypto | data | docs | minimal | full）
ferkit mcp --profile web
ferkit mcp print-config --client cursor --profile core

# 将 Codex 输出的 TOML 合并到 ~/.codex/config.toml
ferkit mcp print-config --client codex --categories json-data,codec
# 一键生成 Claude Code / Cursor / Claude Desktop 配置片段
ferkit mcp print-config --client claude-code --categories json-data,crypto-auth,codec
ferkit mcp print-config --client cursor --categories json-data,crypto-auth,codec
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

默认单工作线程。需要并行处理时使用 `ferkit mcp --jobs 4`（1–8），客户端按请求 ID 关联结果。队列容纳 32 个待处理请求，繁忙时返回 `-32000`，可稍后重试。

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
- `Cmd+O` / `Cmd+S` / **拖拽文件入窗口**：打开或拖拽本地文本/二进制文件（图片/压缩包自动以 `ToolInput::File` 挂载；双栏工具支持一次拖入 2 个文件）；根据输出语言自动匹配扩展名后台异步保存输出
- **智能 `Swap & Flip`**：在成对工具（如 `base64-encode` ↔ `base64-decode`、`markdown-html` ↔ `html-to-markdown`）或带方向选项工具上点击即可将输出回填输入并自动翻转方向；双栏对比工具一键 `Swap L⇄R`
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`：复制输出 / 清空当前输入输出（双栏模式同时清空左右两侧） / 刷新剪贴板智能识别
- `Cmd+Shift+D` / `Ctrl+Shift+D`：切换暗色（Dark）与亮色（Light）主题（与窗口位置/尺寸、侧边栏宽度/折叠、分栏比例、收藏夹、流水线参数及过滤密钥后的非敏感工具选项一并后台防抖原子写盘到 OS 配置目录：macOS 为 `~/Library/Application Support/ferkit/state.json`，Windows 为 `%APPDATA%\ferkit\state.json`，Linux 为 `~/.config/ferkit/state.json`）
- `Cmd+,` / `Ctrl+,`：打开设置面板（语言切换、主题、剪贴板自动识别开关、全局唤醒热键开关与预设、清空最近使用、重置工具默认选项）
- `Cmd+Enter` / `Ctrl+Enter`：立即执行当前工具或流水线
- `Option+Space`（macOS/Linux）/ `Ctrl+Alt+Space`（Windows，可在设置中调整）：零轮询事件驱动全局热键唤醒窗口并按设置刷新剪贴板 **Smart Detection** 推荐横幅

### 桌面工作区

- 首次启动的「使用指南」可从标题栏重新打开，显示当前工具的示例和参数说明。设置支持自定义全局唤醒键。
- 标签各自保留编辑器、撤销历史、工作流步骤和执行结果。关闭含编辑内容的标签前会提示。可在设置中启用「恢复草稿和光标位置」，编辑过的文本会明文写入本机 `state.json`，可能含敏感内容。默认关闭，关闭后下次保存配置会移除草稿。附件和结果仅保留在当前会话中。
- 双栏可拖入两份文件。超过 16 MiB 的文本以附件加载，界面仅显示前 16 KiB 预览，执行比较时后台按块读取完整 UTF-8 文本。编辑预览会解除附件关联。比较算法和输出仍需与输入或结果大小相关的内存。
- 运行期间可查看耗时、流水线步骤进度并点击「取消」。工具在下一处取消检查停止，过期结果会被丢弃。
- 在工作流步骤点击「参数」使用表单，也可直接输入 `key=value`。配方以 JSON 导入新标签，导出时过滤 Schema 标为敏感的参数。复制 CLI 命令会包含当前参数，仅在可信环境使用。

## 质量保障、基准与发布

```bash
# 格式、零警告静态检查与全量测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 发布构建启动验证，Python 3.11+，使用隔离工作区
python3 scripts/verify-install.py target/release

# 前台帧率基准（在目标刷新率下运行，测试期间保持窗口可见且有焦点）
cargo run --locked --release -p ferkit-gpui --features frame-bench -- --frame-bench

# MSRV 验证（CI 同时校验 ferkit-gpui @ 1.100）
cargo +1.89 check -p ferkit-core -p ferkit-cli --all-targets

# 属性测试 / 边界回归 / Criterion 基准（覆盖 11 大类工具 + SmartDetector + Pipeline）
cargo test -p ferkit-core --test roundtrip_proptests --test edge_cases
cargo bench -p ferkit-bench
cargo bench -p ferkit-bench -- --test   # CI 烟测，快速验证全部 benchmark 可运行

# 许可证、来源与安全公告门禁（本地需安装 cargo-deny / cargo-audit）
cargo deny check bans licenses sources
cargo audit --deny warnings
```

- **测试与属性验证**：`roundtrip_proptests.rs` 覆盖全部 8 对 `inverse_tool_id` 与编解码 Round-trip；`edge_cases.rs` 覆盖空输入、1 MiB 取消联动、5000 层嵌套 JSON、非法 UTF-8 文件、Unicode 代理对/孤立代理、RTL/零宽字符、DST 边界、ReDoS 线性时间与畸形解码输入。
- **CI 门禁**：`.github/workflows/ci.yml` 在 macOS / Windows / Linux 运行 fmt、clippy（`-D warnings`）、core/CLI/MCP 测试、GPUI Headless 测试、Windows 原子配置覆写回归、MSRV（1.89 / 1.100）以及 `cargo-deny` + `cargo-audit`。
- **前台帧率**。在 120 Hz 显示器上运行上面的 `frame-bench` 命令，依次测量工作区重绘、滚动 10,000 条 JSON 记录和连续输入。每项预热 60 帧，采样 360 次，按 GPUI 提交帧间隔数和实际用时计算 FPS，并报告帧间隔分位数及 CPU 绘制耗时。失焦或窗口被完全遮挡会使测试无效。macOS 可在命令前加 `MTL_HUD_ENABLED=1 MTL_HUD_LOG_ENABLED=1` 查看 Metal 的呈现时间。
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
