# FerKit (`ferkit`)

**MIT / Apache-2.0 开源 · 跨平台（macOS / Windows / Linux）· `#![forbid(unsafe_code)]` · CLI + MCP + GPUI 三形态极速离线开发者百宝箱**

FerKit 将开发者日常、安全审计、云原生与 API 研发最高频的 **112 个离线原子工具**（涵盖 JSON 修复/扁平化与体积分析/JSONPath/语义 Diff/RFC 6902 & Merge Patch 应用/Draft 2020-12 Schema 校验/`jq` 查询、PHP 序列化与移动多语言资源转换、MessagePack/CBOR/Protobuf Wire 无 Schema 解码、JSON 一键推导 Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema、XML/YAML/TOML/CSV/INI/Properties/Query 与表格/SQL INSERT 互转、`.env` 脱敏互转与双栏对比、10 万行级 Histogram Diff 与文本相似度、JWT/SAML/OAuth2 PKCE/ASN.1 BER·DER/SSH 公钥 Randomart、密钥扫描与脱敏、HAR 抓包脱敏与分析、数据库连接串/SPF·DMARC·PTR/URL 构建/CIDR 子网划分、Glob 通配符与 Nginx·Logfmt·NDJSON 日志聚合、中文盘古混排/人民币大写/简繁转换、LLM Token 估算与分块、MyBatis/JDBC SQL 参数绑定、SemVer 范围匹配、HTML/SVG 转 React JSX、IANA 时区夏令时与 SLA 停机预算、iCalendar `.ics`/RRULE、目录树/ASCII 表格/离线 `.gitignore` 与 SEO Meta/Open Graph、15 主题离线速查表、二维码/条形码/EXIF 图像处理等）整合进单一纯 Rust 核心引擎（`ferkit-core`），同时提供：

- **Unix 管道友好的 CLI（`ferkit`）**：支持 `stdin/stdout`、`-n`/`--no-newline`、`--file` 零拷流式文件输入、`--right`/`--right-file` 双栏对比输入、多步串联配方（`ferkit pipe`）、5ms 内剪贴板/输入智能识别（`ferkit detect`）、Shell 自动补全（`ferkit completions zsh|bash|fish`）与 `--output json` 结构化输出
- **AI Coding Agent 原生 MCP Server（`ferkit mcp`）**：基于 JSON-RPC 2.0 `stdio` 暴露全部 **112 个确定性工具 + `ferkit_pipeline` + `ferkit_detect`（共 114 个 MCP 工具）**，支持 **`--categories` 按分类按需裁剪工具集**（避免撑爆 Agent 上下文窗口）、MCP 协议版本协商与严格 Schema 参数校验，一行配置挂载到 Claude Code / Cursor / Codex / Windsurf
- **120fps GPUI + GPUI Kit 1.0 桌面端（`ferkit-gui`）**：支持 **5 语言（中/繁/英/日/韩）完整界面与跨语言模糊搜索**、**常用工具星标收藏置顶（`★`）与最近使用**、**按标签页独立隔离的参数与缓冲区**、**8 个双栏对比视图（`text-diff` / `json-diff` / `json-patch-apply` / `json-schema-validate` / `list-compare` / `text-similarity` / `sql-bind` / `env-diff`）与原生虚拟滚动 Diff 视图**、**智能 `Swap & Flip` 一键输出回填并反转编解码工具或方向**、**拖拽与打开任意本地二进制/文本文件（PNG/JPEG/WebP/Gzip/Zstd 等直接以 `ToolInput::File` 零转换执行）**、**可输入数值步进器（`NumberInput`）与可搜索下拉框（`Select`）及密钥掩码切换**、**亮暗主题切换与原子写盘配置持久化**、**正则编辑器实时区间高亮**、**支持任意 112 工具搜索添加与配方保存/单步参数编辑及中间输出预览的可视化 Pipeline 编排器**、**底部实时状态栏**与**零轮询事件驱动全局热键剪贴板识别**

## 环境要求（MSRV）

- `ferkit-core` / `ferkit-cli` / `ferkit-bench`：Rust **1.89+**
- `ferkit-gpui`（GPUI 桌面端）：Rust **1.95+**

## Workspace 架构与工程规范

```text
ferkit/
├── Cargo.toml                  # Workspace 根配置（unsafe_code = "forbid", LTO Thin 发布优化）
├── rustfmt.toml                # 统一 Rust 格式化规范
├── CONTRIBUTING.md             # 5 分钟新增一个工具的开发指南
├── scripts/bundle-macos.sh     # 一键构建并 ad-hoc 签名 macOS 原生 Retina `dist/FerKit.app`
├── LICENSE-MIT / LICENSE-APACHE
├── .github/workflows/ci.yml    # macOS / Windows / Linux 三端 fmt + clippy(-D warnings) + headless UI CI
└── crates/
    ├── ferkit-core/            # 纯 Rust 核心引擎（零 UI 依赖：112 个模块化原子工具 / Schema / SmartDetector / Pipeline / Rope）
    ├── ferkit-cli/             # `ferkit` 命令行 + `ferkit mcp` (支持 `--categories` 裁剪) + `ferkit completions`
    ├── ferkit-gpui/            # `ferkit-gui` GPUI 桌面应用（模块化 workspace / 收藏夹 / 多标签隔离 / 双栏对比与原生 Diff / 拖拽二进制 / Pipeline 画布 / Headless 测试）
    └── ferkit-bench/           # 大文本性能基准压测（10MB JSON 格式化、10 万行 Histogram Diff 与 20MB 流式哈希）
```

## 内置 8 大分类 · 112 个离线工具一览

| 分类 | 内置工具 ID |
| :--- | :--- |
| **JSON & Data Formats (15)** | `json-format` · `json-query` (`jq`/`jaq`) · `json-path` (JSONPath `$..`/`[*]`/切片/过滤与路径列表) · `json-repair` (修复 JSON5/LLM/Python 字典与注释/单引号/尾逗号) · `json-flatten` (扁平化/嵌套还原/体积占比分析) · `json-patch-apply` (双栏应用 RFC 6902 Patch / RFC 7396 Merge Patch) · `data-convert` (JSON/YAML/TOML/CSV/XML/Query/INI/Properties) · `binary-codec` (MsgPack / CBOR / Protobuf Wire 无 Schema 解码) · `json-schema-gen` (推导 Rust/TS/Go/Python/Zod/SQL/Kotlin/Java/C#/GraphQL/Protobuf/JSON Schema) · `env-convert` (`.env` ↔ JSON/YAML/TOML/Export/Docker + 脱敏) · `json-diff` (双栏语义 JSON Diff & RFC 6902 Patch) · `json-schema-validate` (双栏 Draft 2020-12 Schema 校验) · `table-convert` (表格 ↔ MD/ASCII/Unicode/HTML/SQL INSERT/CSV/TSV/JSON + 行列转置) · `php-serialize` (PHP `serialize()`/数组 ↔ JSON) · `i18n-convert` (Android XML / iOS `.strings` / Gettext `.po` / JSON 互转) |
| **Auth, Hashing & Certs (17)** | `x509-decode` (PEM 证书链 / DER SSL 解析) · `asn1-decode` (递归 ASN.1 BER/DER TLV 与 X.509 OID 解码) · `ssh-key` (OpenSSH 公钥/`known_hosts` 指纹、Randomart 与 RFC 4716) · `jwt-decode` (防算法混淆验签) · `jwt-sign` (12 算法 JWT 签发) · `saml-decode` (SAML 2.0 URL+Base64+Deflate 解码与声明提取) · `oauth-pkce` (OAuth 2.0 PKCE S256 生成/派生/校验与授权 URL) · `secret-scan` (离线扫描并脱敏 AWS/GitHub/Stripe/JWT/私钥等敏感凭证) · `hash` (SHA-2/3, Keccak-256, BLAKE2b/3, 国密 SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, 识别, HMAC, 流式哈希) · `password-hash` (Argon2id & Bcrypt) · `aes-gcm` (AES-256-GCM / ChaCha20-Poly1305 / 国密 SM4-CBC + AAD) · `totp` (RFC 6238 & `otpauth://`) · `webhook-verify` (Stripe/GitHub/Slack/Standard Webhooks 常量时间验签) · `keygen` (Ed25519/ECDSA/RSA 密钥对) · `pem-jwk` (PEM ↔ JWK/JWKS & CSR) · `basic-auth` · `kdf-derive` (PBKDF2/HKDF/Scrypt/Argon2id) |
| **Encoders & Compression (20)** | `gzip-compress` · `gzip-decompress` (Gzip/Zlib/Deflate/Brotli/Zstd & Zip-Bomb 防护) · `base64-encode` · `base64-decode` (Data URI & MIME 嗅探) · `url-encode` · `url-decode` · `hex-encode` · `hex-decode` · `html-encode` · `html-decode` · `unicode-escape` · `unicode-unescape` · `string-escape` (JSON/Shell/SQL) · `base-codec` (Base32/58/62/Ascii85/Bech32) · `text-binary` (二进制/十进制/Hexdump/端序翻转) · `classic-cipher` (ROT13/47/Caesar/XOR/Morse/NATO) · `punycode-qp` (IDNA/QP/RFC 2047) · `byte-codec` (Protobuf Varint/ZigZag、Base45、Rust/C/Python 字节数组、Data URI 检视) · `email-inspect` (原始 `.eml` 解析与邮箱规范化) · `cookie-parse` (HTTP Cookie / `Set-Cookie` 解析审计与构建) |
| **Network, URL & HTTP (13)** | `curl-parse` (cURL → JSON/`fetch`/`reqwest`/`requests`) · `url-parse` · `url-build` (键值/JSON 构建排序编码 URL) · `ip-cidr` (IPv4/IPv6 子网计算) · `ip-subnet-split` (CIDR 等分划分子网、重叠检测与包含判断) · `http-status` · `http-headers` (Cookie 提取 & OWASP 安全头审计) · `user-agent` · `url-defang` (IOC Defang/SafeLinks/UTM 清理) · `net-lookup` (IPv4 转换/IP 段归并/ULA/MAC OUI/MIME/端口) · `har-sanitize` (HAR 抓包敏感信息脱敏与慢请求分析) · `db-conn-str` (Postgres/MySQL/Redis/Mongo/SQLite 连接串解析与构建) · `dns-records` (SPF/DMARC/DKIM/CAA 解析、IP→PTR 与 DMARC 生成) |
| **Text, Regex & Diff (15)** | `text-diff` (Histogram/Myers) · `text-similarity` (双栏 Levenshtein/Dice/Jaccard/余弦相似度) · `regex-test` (实时高亮与替换) · `glob-test` (`.gitignore` / Glob 路径通配符批量测试) · `log-parse` (Nginx/Logfmt/NDJSON 日志解析与聚合) · `case-convert` · `slugify` · `line-tools` · `text-stats` · `cjk-text` (盘古中英加空格、全/半角、人民币财务大写、简繁互转与脚本统计) · `llm-token` (离线中英代码混合 LLM Token 估算与重叠分块) · `list-compare` (双栏集合运算) · `list-convert` (批量转 SQL `IN`/JSON/YAML/Rust/Python/Go) · `text-extract` (离线提取 IOC/URL/Email/哈希/JWT/UUID) · `text-clean` (去 ANSI、PII 脱敏、去零宽字符) |
| **SQL, XML, Markdown & Dev (15)** | `sql-format` · `sql-bind` (双栏 MyBatis/JDBC `?`/`$1`/`:param` SQL 参数绑定与格式化) · `xml-format` · `markdown-html` · `html-to-markdown` · `svg-jsx` (HTML/SVG → React JSX/TSX 组件、SVG 压缩与 CSS Data URI) · `code-format` (CSS/HTML/JS) · `semver-tool` (SemVer 2.0.0 解析/升级/排序/npm & Cargo 范围匹配) · `env-diff` (双栏 `.env` 配置对比与密钥脱敏) · `docker-compose` (`docker run` ↔ `compose.yaml`) · `color-convert` (`#HEX`/RGB/HSL/OKLCH/CMYK、Tailwind 50–950 色阶与双色 WCAG AA/AAA 对比度) · `number-base` · `chmod-calc` · `math-bitwise` (公式/位运算/IEEE-754/单位换算) · `cheatsheet` (15 主题离线速查：Git/Docker/K8s/jq/Nginx/Vim/tmux/SQL/Markdown/Regex/HTTP/Chmod/Cron/ASCII/ANSI) |
| **Time & Cron (5)** | `timestamp` (秒/毫秒/微秒/纳秒/ISO-8601) · `timezone-convert` (基于 IANA 数据库的全球时区与夏令时转换) · `cron-explain` (5 段 Unix & 6/7 段 Quartz/AWS Cron) · `duration-sla` (ISO-8601/人类时长、SRE SLA 停机预算与传输带宽 ETA) · `ical-tool` (`.ics` 日历解析、RFC 5545 `RRULE` 展开与事件生成) |
| **IDs, QR & Generators (12)** | `id-gen` (UUID v4/v7 / ULID / NanoID / KSUID / Snowflake / ObjectId) · `id-inspect` · `password-gen` (强密码/Token/BIP-39 中英文助记词/熵审计) · `qr-generate` (Unicode/SVG/PNG/Wi-Fi) · `qr-decode` · `barcode-gen` (Code 128 & EAN-13) · `svg-placeholder` · `image-inspect` (元数据/EXIF 剥离/缩放转换) · `ascii-tree` (路径/缩进目录树与 Unicode/ASCII 框线表格) · `gitignore-gen` (15+ 技术栈离线 `.gitignore`/`.dockerignore` 组合器) · `meta-tags` (SEO Meta/Open Graph/Twitter Card/JSON-LD/`robots.txt`) · `lorem-gen` (占位文本 & Mock 用户 JSON) |

## 快速上手

### 1. CLI、代码生成、Webhook 验签与管道工作流

```bash
# 查看全部 112 个已注册工具与分类，或查看单个工具的 JSON Schema 描述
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

# 生成二维码 PNG Data URI 并直接管道离线解码回原文
cargo run -p ferkit-cli -- pipe "qr-generate render=png-data-uri | qr-decode" "https://ferkit.dev"

# 生成 Zsh / Bash / Fish 自动补全脚本
cargo run -p ferkit-cli -- completions zsh > ~/.zfunc/_ferkit
```

### 2. 挂载为 Claude Code / Cursor / Codex 的 MCP Server

支持全量挂载（114 个 MCP 工具）或使用 `--categories` 按需裁剪分类以节省 Agent 上下文：

```json
{
  "mcpServers": {
    "ferkit": {
      "command": "ferkit",
      "args": ["mcp", "--categories", "json-data,crypto-auth,codec"]
    }
  }
}
```

### 3. 启动 GPUI 桌面应用（`ferkit-gui`）或打包 macOS `FerKit.app`

```bash
# 开发态直接启动 GPUI 桌面端
cargo run -p ferkit-gpui

# 一键编译 LTO Release 并生成原生 Retina 应用包 dist/FerKit.app
./scripts/bundle-macos.sh
open dist/FerKit.app
```

桌面端核心快捷键与交互（macOS 使用 `Cmd` / `Option`，Windows/Linux 使用 `Ctrl` / `Alt`）：
- `Cmd+K` / `Ctrl+K`：呼出 112 工具模糊搜索命令面板（`↑` / `↓` 滚动跟随、`Enter` 打开、`Esc` 关闭）
- `Cmd+T` / `Cmd+W`：新建独立缓冲区与独立选项状态的标签页 / 关闭当前标签页
- `Cmd+O` / `Cmd+S` / **拖拽文件入窗口**：打开或拖拽本地文本/二进制文件（图片/压缩包自动以 `ToolInput::File` 挂载；双栏工具支持一次拖入 2 个文件）；根据输出语言自动匹配扩展名后台异步保存输出
- **智能 `Swap & Flip`**：在成对工具（如 `base64-encode` ↔ `base64-decode`、`markdown-html` ↔ `html-to-markdown`）或带方向选项工具上点击即可将输出回填输入并自动翻转方向；双栏对比工具一键 `Swap L⇄R`
- `Cmd+Shift+C` / `Cmd+Shift+K` / `Cmd+Shift+V`：复制输出 / 清空当前输入输出（双栏模式同时清空左右两侧） / 刷新剪贴板智能识别
- `Cmd+Shift+D`：切换暗色（Dark）与亮色（Light）主题（与收藏夹、流水线参数一并原子写盘到 OS 配置目录：macOS 为 `~/Library/Application Support/ferkit/state.json`，Linux 为 `~/.config/ferkit/state.json`）
- `Cmd+Enter` / `Ctrl+Enter`：立即执行当前工具或流水线
- `Option+Space` / `Alt+Space`：零轮询事件驱动全局热键唤醒窗口并刷新剪贴板 **Smart Detection** 推荐横幅

## 开源许可

采用 `MIT OR Apache-2.0` 双许可发布（详见 [LICENSE-MIT](./LICENSE-MIT) 与 [LICENSE-APACHE](./LICENSE-APACHE)）。
