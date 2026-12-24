# FerKit 工具扩展实施文档

基线为 2026-12-23 的 8449ccc 及工作区已有桌面优化。目标是从 112 个离线工具扩展到 162 个，另增强 12 个已有工具。先按 8A–8E 交付。下方各节给出输入、预期结果、复用来源和验证命令。

## 1. 执行顺序

| 批次 | 实施项 | 原子工具 / MCP | 验收重点 | 状态 |
|---|---|---:|---|---|
| 8A | jsonl-convert、unicode-inspect | 114 / 116 | 跨块、错误行号、字素簇、规范化和定位 | 回归通过 |
| 8B | charset-convert、file-compare | 116 / 118 | 字节导出、二进制双输入与流水线、十六进制跳转 | 回归通过 |
| 8C | json-tree、json-mock、yaml-diff，增强 json-format、json-diff | 119 / 121 | 树编辑与撤销、固定种子回验、多文档和按键比较 | 核心回归通过 |
| 8D | xml-query、text-template | 121 / 123 | 命名空间、离线限制、严格变量与资源上限 | 回归通过 |
| 8E | sql-transpile、code-diff、openapi-diff | 124 / 126 | 六向 SQL、源码定位、兼容性规则正反例 | 部分完成 |
| 9 | 表格和数据分析 10 项 | 134 / 136 | Excel、Parquet、十万行虚拟表格 | 部分完成 |
| 10 | 图片和设计 10 项，增强二维码、条形码和图片分析 | 144 / 146 | 像素对照、编辑预览、多文件 ZIP | 部分完成 |
| 11 | 文件和文档 10 项 | 154 / 156 | PDF、DOCX、压缩包、目录对比和去重 | 部分完成 |
| 12 | 开发辅助 8 项及其余 7 项增强 | 162 / 164 | 五语言、三平台、安装、帧率和发行演练 | 部分完成 |

每批通过同一注册表接入 Core、CLI、MCP、GPUI 和 Pipeline。保留旧工具 ID、选项、配方与默认行为。执行完全离线、零遥测，Core / CLI / Bench 兼容 Rust 1.89，GPUI 兼容 Rust 1.100。沿用现有 unsafe、unwrap 和敏感选项约束。功能缺口或未验证项标为部分完成。

## 实施记录

- 基线为 112 个工具、114 个 MCP 入口、8 个双输入。第 3 节的依赖试验来自上次会话的隔离工程，当前工作区结果按批次记录。

- 8A–8D 已接入 JSONL、Unicode、字符集、文件比较、JSON 树、Schema 模拟、YAML、XPath 和模板工具。JSON 格式与按键比较已扩展。见 [专项测试](../../crates/ferkit-core/tests/tool_expansion.rs)。
- 8E 已覆盖六向 SQL、五种源码格式和 OpenAPI 变更。Difftastic 与 oasdiff 全量差异对照待完成。
- 9 已接入表格分析 10 项，十万行多行字段、XLSX/ODS、Parquet、数据流水线与五语言回归通过。第 9 阶段的 Release 安装验证、Criterion 冒烟测试通过，64 KiB 识别中位数 1.184 ms。qsv、xan 的完整对照和前台表格滚动仍待验证。
- 10 已接入 [图片与设计](../../crates/ferkit-core/src/tools/image_design) 10 项，支持输出预览、二进制流水线、PNG/JPEG/WebP、图标 ZIP、二维码样式与回读、四种新增条码、ICC 检查及 AVIF 导出。[图片测试](../../crates/ferkit-core/tests/image_design.rs) 覆盖 2×2 像素差异、透明度、Brettel、裁剪旋转、调色板、目标大小、图标清单、多层 CSS 和 SVG 引用。SVG 使用 svgtypes 与 quick-xml，OXVG 0.0.10/11 的路径库依赖 Rust 1.89 尚未稳定的常量 round。待完成拖拽裁剪、输入对照缩放、AVIF 解码和 SVG 渲染对照。
- 11 已接入 [文件与文档](../../crates/ferkit-core/src/tools/file_docs) 核心 10 项工具（连同 Phase 12 的 `path-convert` 共 11 项），PDF 合并/拆分/检视/渲染、DOCX/Markdown 互转、压缩包检视提取、文件头识别、目录对比与重复文件专项测试通过；大文档（>256 KiB）Markdown 增量预览、压缩包与目录专用桌面视图待补充。
- 12 已接入全部 162 个原子工具 / 164 个 MCP 工具（含 19 个双栏工具），完成五语言全量选项描述覆盖、Phase 12 专项回归测试、Rust 1.89 / 1.100 MSRV 与 Clippy / Cargo Audit / Cargo Deny 检查；按键实时捕获面板、162 工具前台 120 Hz 复测与三端发行演练待完成。
- Phase 11/12 实际依赖选型：`hayro 0.5`（PDF 渲染）、`lopdf`（PDF 页树/合并/拆分/元信息）、`office_oxide`（DOCX 读写）、`phonenumbers-rs`（电话号码解析格式化）、`malva`（CSS/SCSS 格式化）、`oxc_codegen`（JS/TS/JSX/TSX 格式化，已知特性：仅保留语句级前导注释）。同时已在 macOS `FerKit.app` / CLI tarball 与 Linux AppImage 打包产物中补齐 `THIRD_PARTY_NOTICES.md`、`LICENSE-MIT` 与 `LICENSE-APACHE`。
- XPath 引擎改为 xmloom 0.1.0。Xee 0.1.5 的传递依赖 json 及 proc-macro-error 触发停止维护告警。新实现禁用文件、集合和外部实体，命名空间、XPath 3.1 序列及 XML 片段已回归，Cargo Audit 与 Deny 通过。下文的依赖试验保留选型背景。

## 2. 开源代码复用策略

### 2.1 实施优先级

| 优先级 | 情况 | 处理方式 |
|---|---|---|
| P0 | FerKit 已经存在相同底层能力 | 抽取公共实现，多个工具共享 |
| P1 | 有成熟且兼容的 Rust crate | 直接引入依赖 |
| P2 | 开源项目使用 Rust，内部模块可独立使用 | 提取源码并适配 FerKit |
| P3 | 开源项目使用 Rust，内部实现与 CLI 强耦合 | 提取算法、数据结构和测试，重写调用层 |
| P4 | 上游使用 TypeScript、JavaScript、Go、Python、C# 等 | 使用 Rust 重写功能，并与上游进行差异测试 |
| P5 | 上游许可证与项目发行方式存在冲突 | 根据公开功能、规范和自建测试数据独立实现 |
| P6 | 缺少可靠的现成实现 | 根据标准规范自行实现 |

直接引入依赖时使用 crates.io 发布版本，按照工作区现有依赖管理方式维护。

直接复制源码时记录以下信息。

- 上游项目地址。
- 完整 Git commit SHA。
- 原始文件路径。
- 原始版权及许可证。
- FerKit 对源码进行的修改。
- 对应回归测试。

实际引入第三方源码后维护 `THIRD_PARTY_NOTICES.md`，并将需要随软件分发的声明包含在发行产物中。

### 2.2 核心参考仓库

以下仓库已检查实际项目结构和相关源码。

| 开源项目 | 语言 | 许可证 | FerKit 采用方式 |
|---|---|---|---|
| [qsv](https://github.com/dathere/qsv) | Rust | MIT | 提取 CSV、Excel、统计和关联算法 |
| [xan](https://github.com/medialab/xan) | Rust | Unlicense / MIT | 直接复用独立聚合器，适配查询与透视逻辑 |
| [Difftastic](https://github.com/Wilfred/difftastic) | Rust | MIT | 移植结构化差异算法 |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | Rust | Apache-2.0 / MIT + BSD | 直接依赖 |
| [sql-glot-rust](https://github.com/protegrity/sql-glot-rust) | Rust | MIT | 直接依赖 |
| [Xee](https://github.com/Paligo/xee) | Rust | MIT | 直接依赖 XPath 引擎 |
| [OXVG](https://github.com/noahbald/oxvg) | Rust | MIT | 直接复用 SVG 优化器 |
| [DevToys](https://github.com/DevToys-app/DevToys) | C# | MIT | 原生桌面交互参考 |
| [DevToys.Tools](https://github.com/DevToys-app/DevToys.Tools) | C# | MIT | 重写图像、颜色及交互工具 |
| [IT-Tools](https://github.com/CorentinTh/it-tools) | TypeScript | GPL-3.0 | 对照公开功能独立实现 |
| [OmniTools](https://github.com/iib0011/omni-tools) | TypeScript | MIT | 重写图片、PDF 和文件处理功能 |
| [Pixelmatch](https://github.com/mapbox/pixelmatch) | JavaScript | ISC | 移植当前像素差异算法 |
| [SQLGlot](https://github.com/tobymao/sqlglot) | Python | MIT | 作为 SQL 方言功能对照 |
| [oasdiff](https://github.com/oasdiff/oasdiff) | Go | Apache-2.0 | 重写 OpenAPI 兼容性规则 |
| [JSON Schema Faker](https://github.com/json-schema-faker/json-schema-faker) | TypeScript | MIT | 重写 Schema 遍历和随机数据生成 |
| [curlconverter](https://github.com/curlconverter/curlconverter) | TypeScript | MIT | 移植各语言代码生成器 |
| [Pandoc](https://github.com/jgm/pandoc) | Haskell | GPL | 对照文档转换行为独立实现 |
| [Saxon-HE](https://github.com/Saxonica/Saxon-HE) | Java 等 | MPL-2.0 | XPath 兼容性对照 |

### 2.3 可以直接取用的源码位置

#### qsv

当前考察版本为 `7bc98ed028448747c4b6e4cc509cf058baae207a`。

| 源码 | 对应工具 |
|---|---|
| [src/cmd/join.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/join.rs) | csv-join |
| [src/cmd/diff.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/diff.rs) | csv-diff |
| [src/cmd/excel.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/excel.rs) | excel-convert |
| [src/cmd/stats.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/stats.rs) | csv-stats |
| [src/cmd/dedup.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/dedup.rs) | data-dedup |
| [src/cmd/jsonl.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/jsonl.rs) | JSONL 错误行处理 |
| [src/cmd/profile.rs](https://github.com/dathere/qsv/blob/7bc98ed028448747c4b6e4cc509cf058baae207a/src/cmd/profile.rs) | data-profile |

当前 qsv 使用 Rust 1.100，存在 CLI 配置、全局状态和 Git 补丁依赖。

适合直接提取的部分包括 `inner_join`、`full_outer_join`、工作表区域解析、合并单元格处理、列选择和统计逻辑。将输入改为 FerKit 的 `ToolInput`，取消机制改为 `CancellationToken`。

#### xan

当前考察版本为 `ad81007333c6a64f450c4d560db3f7a6de5c7ff3`，声明最低 Rust 版本 1.88。

| 源码 | 采用方式 |
|---|---|
| [welford.rs](https://github.com/medialab/xan/blob/ad81007333c6a64f450c4d560db3f7a6de5c7ff3/src/moonblade/agg/aggregators/welford.rs) | 直接复用在线均值、方差、标准差及合并算法 |
| [count.rs](https://github.com/medialab/xan/blob/ad81007333c6a64f450c4d560db3f7a6de5c7ff3/src/moonblade/agg/aggregators/count.rs) | 直接复用计数和比例计算 |
| [frequencies.rs](https://github.com/medialab/xan/blob/ad81007333c6a64f450c4d560db3f7a6de5c7ff3/src/moonblade/agg/aggregators/frequencies.rs) | 替换项目内部集合类型后复用 |
| [pivot.rs](https://github.com/medialab/xan/blob/ad81007333c6a64f450c4d560db3f7a6de5c7ff3/src/cmd/pivot.rs) | 复用透视表行为，适配聚合器 |
| [test_pivot.rs](https://github.com/medialab/xan/blob/ad81007333c6a64f450c4d560db3f7a6de5c7ff3/tests/test_pivot.rs) | 功能对齐测试 |

统计实现需要明确区分总体方差与样本方差，保持空集合和单元素集合的返回语义。

#### Difftastic

当前考察版本为 `b1c45a0af5a2995accce68c9b70a68aceef7cb06`。

优先检查以下模块。

- [变化状态 changes.rs](https://github.com/Wilfred/difftastic/blob/b1c45a0af5a2995accce68c9b70a68aceef7cb06/src/diff/changes.rs)
- [差异图 graph.rs](https://github.com/Wilfred/difftastic/blob/b1c45a0af5a2995accce68c9b70a68aceef7cb06/src/diff/graph.rs)
- [最短路径 shortest_path.rs](https://github.com/Wilfred/difftastic/blob/b1c45a0af5a2995accce68c9b70a68aceef7cb06/src/diff/shortest_path.rs)
- [语法节点 syntax.rs](https://github.com/Wilfred/difftastic/blob/b1c45a0af5a2995accce68c9b70a68aceef7cb06/src/parse/syntax.rs)
- [差异样例 sample_files](https://github.com/Wilfred/difftastic/tree/b1c45a0af5a2995accce68c9b70a68aceef7cb06/sample_files)

提取 `ChangeMap`、语法节点匹配、相同子树剪枝、图搜索和变化范围生成。终端输出替换为 FerKit 的结构化变化结果。

其解析器部分包含特定语言的原生调用，实施时通过兼容的安全 Rust 解析接口接入。

---

## 3. 已完成的依赖可行性验证

本轮使用隔离的 Rust 工程以及真实 FerKit 工作区副本进行了编译和功能试验。

### 3.1 第一批推荐依赖

| 依赖 | 推荐验证版本 | 用途 | 验证情况 |
|---|---|---|---|
| `encoding_rs` | 0.8.44 | 多字符集转换 | 通过 |
| `chardetng` | 1.0.0 | 编码检测 | 编译通过 |
| `unicode-normalization` | 0.1.26 | Unicode 规范化 | 通过 |
| `unicode-segmentation` | 1.14.0 | 字素簇识别 | 通过 |
| `minijinja` | 3.1.0 | 模板渲染 | 通过 |
| `xee-xpath` | 0.1.5 | XPath 查询 | 兼容版本组合通过 |
| `sqlglot-rust` | 0.13.2 | SQL 方言转换 | 通过 |
| `syn` | 2.0.119 | Rust AST | 通过 |
| `proc-macro2` | 1.0.107 | AST 位置 | 通过 |
| `oxc_parser` | 0.102.0 | JS/TS 解析 | 通过 |
| `oxc_allocator` | 0.102.0 | Oxc 内存分配 | 通过 |
| `oxc_span` | 0.102.0 | 源码范围 | 通过 |

### 3.3 已发现的依赖问题

#### Tree-sitter 版本冲突

当前桌面依赖关系为：

```text
ferkit-gpui
  └── gpui-kit 1.0.0
       └── gpui-component 1.0.0
            └── tree-sitter 0.27.3
```

Tree-sitter 0.27 系列要求 Rust 1.90。兼容 Rust 1.89 的 0.26.13 与现有桌面依赖发生 `links=tree-sitter` 冲突，已经实际复现。

Phase 8 的结构化代码差异优先采用以下方案。

- Rust 通过 `syn` 解析。
- JavaScript、TypeScript、TSX 通过 Oxc 解析。
- JSON 通过保留源码范围的解析实现处理。
- 将各语言转换到共用的差异分析节点。
- 桌面端继续使用现有语法高亮依赖。

#### XPath 传递依赖

`xee-xpath` 使用的 `ordered-float` 与当前锁文件的 `5.5.1` 组合要求 Rust 1.90。

已经验证 `5.4.0` 可以满足 Rust 1.89。

实施时若复现该问题，运行：

```bash
cargo +1.89 update -p ordered-float@5.5.1 --precise 5.4.0
```

随后检查锁文件的其他联动变化，以及 GPUI 构建情况。

#### Python 解析器

`rustpython-parser 0.4.0` 在 Rust 1.89 下可以解析 Python 代码，但其传递依赖 `unicode_names2` 使用 `Unicode-DFS-2016`，会触发现有许可证检查失败。

实现 Python 差异支持时需先解决该依赖选型问题。

#### JSON Schema Faker

crates.io 上同名的 `json-schema-faker 0.1.0` 使用 Wasmtime 包装预编译的实现，并且公开接口缺少完整的种子控制能力。

采用 Rust 原生重写生成规则，复用 FerKit 已有的 `jsonschema` 离线校验器。

## 4. 工具分类

计划将当前 8 大分类扩展为 11 大分类。

| 分类 | Rust 枚举 | Cargo Feature | 最终数量 |
|---|---|---|---:|
| JSON 与数据格式 | JsonData | json-data | 19 |
| 编解码与压缩 | Codec | codec | 21 |
| 认证、哈希与证书 | CryptoAuth | crypto-auth | 17 |
| 网络与 Web | NetworkWeb | network-web | 15 |
| 文本、正则与差异 | TextDiff | text-diff | 18 |
| SQL、XML 与开发辅助 | FormatDev | format-dev | 24 |
| 时间与调度 | TimeSchedule | time-schedule | 5 |
| ID 与生成器 | Generator | generate-media | 12 |
| 表格与数据分析 | TableData | table-data | 10 |
| 图片与设计 | ImageDesign | image-design | 10 |
| 文件与文档 | FileDocs | file-docs | 11 |
| **合计** | | | **162** |

原有工具继续使用现有分类，保证现有 MCP 分类过滤、收藏夹和 Cargo Feature 构建行为兼容。

## 5. 底层能力改造

检查现有源码后，以下公共能力需要随功能实施逐步补齐。

### 5.1 二进制双输入

当前 `ToolInput` 已支持：

```rust
Empty
Text(String)
Rope(Rope)
Bytes(Vec<u8>)
File(PathBuf)
Stdin
Pair { left, right }
RopePair { left, right }
```

现有双输入主要针对 UTF-8 文本。CLI 的 `--right-file` 以及 GPUI 的 `resolve_pair` 都会按照文本读取内容。

针对文件对比、图片对比和图片水印，建议增加字节来源类型。

```rust
#[derive(Debug, Clone)]
pub enum BinarySource {
    Bytes(Vec<u8>),
    File(PathBuf),
}
```

在 `ToolInput` 增加：

```rust
BinaryPair {
    left: BinarySource,
    right: BinarySource,
}
```

同时增加工具输入能力声明，默认采用当前文本模式。

实施要求：

- 支持文件与内存字节混合输入。
- 两个文件独立读取。
- 支持流式读取大文件。
- 支持任务取消和读取错误传播。
- 保留二进制原始字节。
- 双端读取长度不一致时正确处理 EOF。
- 桌面文件预览只用于显示，实际运算使用完整文件来源。

相关文件：

- [tool.rs](../../crates/ferkit-core/src/tool.rs)
- [CLI main.rs](../../crates/ferkit-cli/src/main.rs)
- [workspace/io.rs](../../crates/ferkit-gpui/src/workspace/io.rs)
- [workspace/execution.rs](../../crates/ferkit-gpui/src/workspace/execution.rs)

### 5.2 Pipeline 二进制传递

当前 Pipeline 中间步骤主要传递 `ToolOutput.text`。

新增图片和文件工具后，需要支持以下工作流。

```text
读取图片
  ↓
裁剪
  ↓
压缩
  ↓
添加水印
  ↓
生成图标
  ↓
导出 ZIP
```

建议在支持字节输入的新工具中增加参数：

```text
input_encoding=text
input_encoding=data-uri
input_encoding=previous-binary
```

当下一步声明 `previous-binary` 时，将上一步的 `binary.bytes` 移动到新的 `ToolInput::Bytes`。

验收要求：

- 已有文本配方结果保持兼容。
- 新增二进制配方可正常保存、恢复和重放。
- 缺失上一阶段附件时返回明确步骤错误。
- 中间结果预览使用受限摘要。
- 大型附件避免反复 Base64 编解码和完整克隆。
- 支持完整的步骤进度和取消机制。

相关实现见 [pipeline.rs](../../crates/ferkit-core/src/pipeline.rs)。

### 5.3 多文件输入输出

需要支持 PDF 合并、PDF 拆分、多尺寸图标和压缩包处理。

MCP 及文本形式的多文件输入采用以下结构。

```json
{
  "files": [
    {
      "name": "a.pdf",
      "data": "data:application/pdf;base64,..."
    },
    {
      "name": "b.pdf",
      "data": "data:application/pdf;base64,..."
    }
  ]
}
```

多文件输出统一优先使用 ZIP 附件，并提供结构化文件清单。

```json
{
  "file_count": 2,
  "files": [
    {
      "name": "page-001.png",
      "mime": "image/png",
      "byte_length": 12345
    },
    {
      "name": "page-002.png",
      "mime": "image/png",
      "byte_length": 23456
    }
  ]
}
```

要求 ZIP 条目使用稳定顺序、稳定文件名、相对路径和可复现的时间戳。

### 5.4 结构化桌面视图

当前已有四种布局。

- `DualPaneTransform`
- `SideBySideDiff`
- `TwoPaneCompare`
- `PipelineCanvas`

计划根据实际工具增加以下专用视图。

| 视图 | 使用工具 |
|---|---|
| JsonTreeView | json-tree |
| StructuredDiffView | code-diff、yaml-diff、openapi-diff |
| BinaryDiffView | file-compare |
| DataGridView | CSV、Excel、Parquet、Regex 表格 |
| ImageCompareView | image-diff、image-compress |
| ImageEditorView | image-crop、image-watermark |
| PaletteView | image-palette、color-blindness |
| CssDesignerView | gradient-gen、css-shadow |
| DocumentPreviewView | PDF、Markdown |
| ArchiveBrowserView | archive-inspect |
| DirectoryDiffView | directory-diff、duplicate-files |

所有视图共享现有工作区的标签页、后台任务、取消状态、主题、语言和文件导出逻辑。

视图数据按标签页隔离，大表格、目录树和 JSON 树使用虚拟化渲染。

---

# 6. Phase 8 · 高频开发工具

**优先级 P0，共 12 个工具。**

建议拆分为五个可独立验收的批次。

| 批次 | 工具 | 完成后总数 |
|---|---|---:|
| 8A | JSONL、Unicode | 114 |
| 8B | 字符集转换、文件对比 | 116 |
| 8C | JSON 树、模拟数据、YAML 对比 | 119 |
| 8D | XPath、模板渲染 | 121 |
| 8E | SQL、代码结构差异、OpenAPI | 124 |

## 6.1 JSONL 数据转换

**工具 ID**　`jsonl-convert`

**文件**　`tools/json_data/jsonl_convert.rs`

复用 `serde_json`，另可评估 `serde-jsonlines 0.7.0`。

### 功能

- JSONL 转 JSON 数组。
- JSON 数组转 JSONL。
- NDJSON 兼容。
- 空行处理。
- 错误行定位。
- 无效记录跳过及错误汇总。
- 大文件分块处理。
- UTF-8 BOM 和 CRLF 处理。

### 参数

| 参数 | 可选值 | 默认值 |
|---|---|---|
| direction | jsonl-to-array、array-to-jsonl | jsonl-to-array |
| blank_lines | skip、error | skip |
| on_error | stop、skip | stop |

### 结构化结果

```json
{
  "direction": "jsonl-to-array",
  "records": 2,
  "skipped_blank": 1,
  "invalid_count": 1,
  "errors": [
    {
      "line": 3,
      "column": 2,
      "message": "invalid JSON"
    }
  ],
  "truncated": false
}
```

### 验收

- 输入对象、数组、数字、布尔值和 null 均能逐行解析。
- 超过 64 KiB 的单行记录正常处理。
- UTF-8 字符横跨两个读取块正常处理。
- 错误位置对应原文件物理行号。
- 双向转换保持 JSON 值语义。
- 超大数据处理过程中能够取消。

## 6.2 Unicode 检查器

**工具 ID**　`unicode-inspect`

**文件**　`tools/text_diff/unicode_inspect.rs`

### 功能

- Unicode 码点查看。
- UTF-8 字节表示。
- UTF-16 编码单元。
- 字素簇识别。
- NFC、NFD、NFKC、NFKD。
- 零宽字符检查。
- 双向文本控制符检查。
- 原文位置高亮和跳转。
- 规范化前后对比。

### 参数

| 参数 | 可选值 |
|---|---|
| unit | scalar、grapheme |
| normalization | none、nfc、nfd、nfkc、nfkd |
| output | report、normalized、json |
| limit | 默认 1000 |

### 验收

使用 `e\u0301👩‍💻` 作为标准样例，先将转义序列解码为字符。

| 指标 | 预期结果 |
|---|---:|
| UTF-8 字节 | 14 |
| UTF-16 单元 | 7 |
| Unicode 标量 | 5 |
| 字素簇 | 2 |

规范化后首字符应为 `é`。

## 6.3 多字符集转换

**工具 ID**　`charset-convert`

**文件**　`tools/codec/charset_convert.rs`

### 功能

- 自动检测源字符集。
- UTF-8、UTF-16LE、UTF-16BE。
- GBK、GB18030、Big5。
- Shift_JIS、Windows-1252。
- BOM 添加和删除。
- 严格错误处理。
- 有损替换模式。
- 乱码逆向修复。
- 原始文件导出。

### 参数

`mode`、`from`、`to`、`misread_as`、`errors`、`bom`。

自动检测优先顺序为 BOM、严格 UTF-8、chardetng。

UTF-16 输出使用 Rust 的 `encode_utf16` 配合指定字节序实现。

### 验收

- GBK 中文字节 `D6 D0 CE C4` 转换为 UTF-8 的 `E4 B8 AD E6 96 87`。
- `cafÃ©` 按错误字符集逆转换后恢复为 `café`。
- GB18030 四字节字符跨块正常。
- UTF-16 奇数字节长度返回错误。
- 不能表示的目标字符返回详细位置。
- 保存文件后重新打开，字节与目标编码一致。

## 6.4 二进制文件对比

**工具 ID**　`file-compare`

**文件**　`tools/text_diff/file_compare.rs`

### 功能

- 双文件逐字节对比。
- 十六进制左右对照。
- 首个不同位置定位。
- 连续差异区间合并。
- 差异数量及比例。
- 文件长度不同处理。
- 上一处和下一处差异跳转。
- 大文件流式比较。

### 参数

`offset`、`length`、`max_ranges`、`context_bytes`、`output`。

### 验收

```text
Left   00 FF 10
Right  00 00 10 20
```

预期差异数为 2，首个差异偏移为 1。

差异区间采用左闭右开方式表示。

```json
{
  "equal": false,
  "first_diff": 1,
  "different_bytes": 2,
  "ranges": [
    { "start": 1, "end": 2 },
    { "start": 3, "end": 4 }
  ]
}
```

另测 16 MiB 之后才出现差异的文件、空文件、读取中取消和跨读取块连续差异。

## 6.5 JSON 树形编辑器

**工具 ID**　`json-tree`

**文件**　`tools/json_data/json_tree.rs`

### 功能

- JSON 树形展示。
- 节点展开和折叠。
- 全部折叠及指定层级展开。
- 节点键名搜索。
- 节点值搜索。
- JSON Pointer 复制。
- JSONPath 复制。
- 复制节点值。
- 修改、添加、删除节点。
- 撤销和重做。
- 错误位置定位。
- 大型 JSON 虚拟滚动。

### 复用现有实现

- [json_path.rs](../../crates/ferkit-core/src/tools/json_data/json_path.rs)
- [json_patch_apply.rs](../../crates/ferkit-core/src/tools/json_data/json_patch_apply.rs)
- [json_flatten.rs](../../crates/ferkit-core/src/tools/json_data/json_flatten.rs)

### CLI 和 MCP 参数

`action=children/get/search/replace/add/remove`，配合 `pointer`、`query`、`value_json`、`offset`、`limit`。

### 验收

以下 JSON 的 `/a~1b/~0x/1` 应正确定位布尔值 `false`。

```json
{
  "a/b": {
    "~x": [0, false]
  }
}
```

编辑时只修改指定节点，失败时保留原始输入。

对 10,000 条 JSON 数据重复展开、搜索和滚动，验证响应性能。

## 6.6 JSON Schema 模拟数据生成

**工具 ID**　`json-mock`

**文件**　`tools/json_data/json_mock.rs`

### 参考源码

- [Schema Walker](https://github.com/json-schema-faker/json-schema-faker/blob/2dce4f3ab0a033425fbbba4db51562830c801d2e/src/schema-walker.ts)
- [随机数与种子](https://github.com/json-schema-faker/json-schema-faker/blob/2dce4f3ab0a033425fbbba4db51562830c801d2e/src/random.ts)
- [上游测试样例](https://github.com/json-schema-faker/json-schema-faker/tree/2dce4f3ab0a033425fbbba4db51562830c801d2e/tests/schema-faker-tests/core)

### 支持能力

- string、integer、number、boolean、null。
- object、array。
- properties、required、additionalProperties。
- enum、const。
- minimum、maximum、multipleOf。
- minLength、maxLength、pattern。
- 日期、时间、Email、UUID 等 format。
- minItems、maxItems、uniqueItems。
- 本地 `$ref`、`$defs`。
- allOf、anyOf、oneOf、not。
- 指定随机种子。
- 批量生成和 JSONL 导出。

### 参数

| 参数 | 默认值 |
|---|---|
| seed | 42 |
| count | 1 |
| max_depth | 16 |
| output | array |

复用现有 `json-schema-validate` 的离线校验配置，每条生成数据都通过原 Schema 回验。

### 验收

```json
{
  "type": "integer",
  "minimum": 7,
  "maximum": 7
}
```

生成三条数据，结果为：

```json
[7, 7, 7]
```

相同 Schema 和 seed 应产生可复现数据。冲突约束、无限递归和重试次数耗尽需要返回具体错误。

## 6.7 YAML 语义差异

**工具 ID**　`yaml-diff`

**文件**　`tools/json_data/yaml_diff.rs`

基于 `serde_yaml_ng` 和现有 JSON 差异遍历实现。

### 功能

- 双栏 YAML 语义比较。
- 忽略注释、缩进及映射键顺序。
- 可选忽略数组顺序。
- YAML 锚点与别名处理。
- 多文档 YAML。
- 节点路径定位。
- 新增、删除、修改分类。
- 类型变化识别。

### 验收

`a: 1` 与 `{a: 1}` 应当相等。

`a: 1` 与 `a: "1"` 应报告类型变化。

YAML 的 `---` 属于合法文档分隔符，双输入应优先使用明确的左右参数或输入封装。

## 6.8 XPath 查询

**工具 ID**　`xml-query`

**文件**　`tools/format_dev/xml_query.rs`

使用 `xmloom` 的 XPath 3.1 接口，参考 [Xee 命名空间示例](https://github.com/Paligo/xee/blob/2752918378c10c5e431a865b5864d9514e20abda/xee-xpath/examples/namespaces-and-functions.rs)。

### 功能

- XPath 表达式执行。
- 元素、属性及文本提取。
- 命名空间映射。
- 条件和位置谓词。
- count、string、boolean 函数。
- 多结果序列。
- XML、文本和 JSON 导出。
- 查询结果定位。
- 解析和表达式错误提示。

### 验收

```xml
<r xmlns="urn:x">
    <a>7</a>
</r>
```

命名空间配置：

```json
{"p":"urn:x"}
```

查询：

```xpath
string(/p:r/p:a)
```

结果为 `7`。

外部文档和实体读取受到离线执行约束。

## 6.9 模板渲染

**工具 ID**　`text-template`

**文件**　`tools/format_dev/text_template.rs`

使用 `minijinja`。

### 功能

- 左侧模板、右侧 JSON 数据。
- 变量插值。
- 条件判断。
- 循环。
- 过滤器。
- HTML 转义。
- 批量渲染。
- 错误行定位。
- 渲染结果复制与导出。

### 示例

```jinja
Hello {{ name }}
```

```json
{
  "name": "FerKit"
}
```

输出：

```text
Hello FerKit
```

配置严格变量模式、执行燃料、递归深度和最大输出字节数。模板运行环境只提供输入上下文。

## 6.10 SQL 方言转换

**工具 ID**　`sql-transpile`

**文件**　`tools/format_dev/sql_transpile.rs`

使用 `sqlglot-rust` 的 `transpile`、`transpile_statements` 和目标方言检查能力。

### 功能

- MySQL。
- PostgreSQL。
- SQLite。
- 六个方向双向转换。
- 多语句处理。
- 标识符引号转换。
- NULL 处理函数。
- 日期函数。
- 字符串拼接。
- 类型映射。
- LIMIT/OFFSET。
- CTE。
- 常见 DDL。
- 不支持语法的错误和警告。

### 验收

针对每组源方言、目标方言建立测试集。

1. 源方言解析成功。
2. 转换后使用目标方言重新解析。
3. 对照 SQLGlot 的转换结果。
4. 验证字符串和注释中的特殊字符。
5. 对不能可靠转换的语法提供明确诊断。

参考 [Rust 转换入口](https://github.com/protegrity/sql-glot-rust/blob/6d0f2804432e811bf45e5bffd887e202ae013b6e/src/lib.rs) 和 [SQLGlot 方言用例](https://github.com/tobymao/sqlglot/tree/e43ff350b195336b1890ed1785d97d165f8889cd/tests/dialects)。

## 6.11 代码结构化差异

**工具 ID**　`code-diff`

**目录**　`tools/text_diff/code_diff/`

### 首批支持语言

- Rust
- JavaScript
- TypeScript
- TSX
- JSON

### 功能

- 语法树结构对比。
- 忽略无意义的空白变化。
- 可选忽略注释。
- 变化节点定位。
- 新增、删除、修改。
- 源码范围高亮。
- 复杂度预算。
- 解析失败时可配置文本差异回退。
- 左右视图同步导航。

### 算法流程

```text
左右源码
   ↓
分别解析语法树
   ↓
生成统一节点表示
   ↓
相同子树剪枝
   ↓
差异图构建
   ↓
最短路径匹配
   ↓
相邻变更归并
   ↓
生成左右源码位置
   ↓
GPUI 高亮 / CLI / MCP
```

### 验收

```rust
fn f(){g(1);}
```

对比：

```rust
fn f() {
    g(2);
}
```

应将差异定位到 `1` 与 `2`。

只有格式变化的情况下，语义差异数量为零。

字符串字面量内部空格变化需要被识别。

## 6.12 OpenAPI 变更分析

**工具 ID**　`openapi-diff`

**目录**　`tools/network_web/openapi_diff/`

以 [oasdiff checker](https://github.com/oasdiff/oasdiff/tree/0c746b57664729be500c1144ea7937f92d94c4e8/checker) 为规则对照来源。

### 支持范围

- OpenAPI 3.0 和 3.1。
- JSON、YAML 输入。
- Path 增删改。
- HTTP Method 增删改。
- 请求参数变化。
- 请求体变化。
- 响应体变化。
- Required 属性变化。
- 字段类型变化。
- 枚举值变化。
- Nullable 变化。
- 响应状态及媒体类型变化。
- 本地引用解析。
- Breaking Change 分类。

### 输出契约

```json
{
  "breaking_count": 1,
  "changes": [
    {
      "rule_id": "operation-removed",
      "severity": "breaking",
      "method": "GET",
      "path": "/pets",
      "pointer": "/paths/~1pets/get",
      "before": {},
      "after": null
    }
  ]
}
```

### 规则实现要求

每个兼容性规则独立记录上游规则名称、适用方向、严重度、Rust 实现函数和正反例。

按旧客户端访问新服务的方向判断兼容性。

| 场景 | 预期 |
|---|---|
| 删除现有接口 | Breaking |
| 添加可选 Query 参数 | Compatible |
| 添加必填请求字段 | Breaking |
| 请求枚举范围缩小 | Breaking |
| 响应字段类型变化 | Breaking |
| JSON 改为等价 YAML | 无变化 |

最终逐条核对上游规则清单，尚未覆盖的检查项保持待完成状态。

---

# 7. Phase 9 · 表格与数据分析

**新增 10 个工具，完成后共 134 个。**

优先采用 `csv`、qsv、xan、calamine、rust_xlsxwriter 和 Apache Arrow Rust 生态。

## 7.1 公共表格能力

当前 [table_convert.rs](../../crates/ferkit-core/src/tools/json_data/table_convert.rs) 已经存在 `TableData`、分隔符解析和多格式渲染逻辑。

将可共享的部分提取到公共模块。

需要支持：

- 自动识别分隔符。
- 表头和无表头数据。
- UTF-8 BOM。
- 引号字段和多行字段。
- 前导零保留。
- 空字段与空格区分。
- 按列名或列号操作。
- 多列复合键。
- 大表格虚拟滚动。
- 数据行错误定位。
- 预览和全量导出范围区分。

## 7.2 工具清单与验收标准

| 工具 ID | 功能和主要参数 | 核心验收 |
|---|---|---|
| `csv-query` | `select`、`filter`、`sort`、`offset`、`limit`，支持条件组合和多列排序 | 数值列 10、2 正确按数值排序，ID 001 保留前导零 |
| `csv-stats` | 空值率、频率、唯一值、极值、均值、中位数、方差、标准差 | 1、2、3、空值四条记录均值为 2，空值率 25% |
| `csv-join` | inner、left、full，单键与复合键关联 | 左键 1、2，右键 2、2、3，三种关联分别生成 2、3、4 行 |
| `csv-diff` | 主键匹配、忽略列、逐字段变化、报告导出 | 数据行重新排序后零变化，改值能准确定位行列 |
| `csv-pivot` | 行维度、列维度、聚合值、透视和逆透视 | 相同分组的 2 和 3 聚合求和得到 5 |
| `excel-convert` | XLS、XLSX、ODS 读取，CSV、JSON、XLSX、ODS 转换 | 选择第二张表、区域读取、日期、公式和合并单元格正常 |
| `parquet-viewer` | Schema、Row Group、列投影、分页、JSONL 和 CSV 导出 | 只读取指定行组及列，保持 decimal 和时间单位精度 |
| `data-dedup` | 指定字段去重、保留首条或末条、提取重复组 | 保持稳定顺序，按手机号去重时保留指定记录 |
| `fixed-width` | 固定字节宽度、字符宽度、显示宽度，双向转换 | 中文边界不会被截断成非法 UTF-8 |
| `data-profile` | 类型推断、空值、异常值、重复率、混合类型诊断 | 1、2、2、3、100 可按 IQR 规则标记异常值 |

## 7.3 推荐依赖

| 依赖 | 调研版本 | 用途 |
|---|---|---|
| csv | 1.4.0 | 已有 CSV 处理 |
| csv-diff | 0.1.2 | CSV 差异 |
| calamine | 0.40.0 | Excel 和 ODS 读取 |
| rust_xlsxwriter | 0.107.0 | XLSX 写出 |
| spreadsheet-ods | 1.0.4 | ODS 写出 |
| parquet | 60.2.0 | Parquet 文件 |
| unicode-width | 0.2.3 | 显示宽度计算 |

这些版本进入实际工作区时需逐一验证传递依赖和发行包体积。

## 7.4 工作流验收

最终应该可以在 GPUI 和 CLI 中组合以下处理流程。

```text
Excel 文件
   ↓
选择 Contacts 工作表
   ↓
按手机号去重
   ↓
选择 phone、name 字段
   ↓
转换为 JSON
   ↓
生成 TypeScript 类型
```

预期配方：

```bash
ferkit pipe "excel-convert sheet=Contacts to=csv | data-dedup keys='[\"phone\"]' keep=first | csv-query select='[\"phone\",\"name\"]' | table-convert from=csv to=json | json-schema-gen target=typescript" --file contacts.xlsx
```

---

# 8. Phase 10 · 图片与设计

**新增 10 个工具，完成后共 144 个。**

## 8.1 公共图片处理能力

从当前图像工具中抽取以下能力。

- 图片字节加载。
- Data URI 解析。
- EXIF 方向处理。
- 图像尺寸检测。
- RGBA 色彩处理。
- 图片格式编码。
- 原始二进制导出。
- GPUI 图像预览。

当前实现参考 [image_inspect.rs](../../crates/ferkit-core/src/tools/generate_media/image_inspect.rs)。

## 8.2 工具清单与验收标准

| 工具 ID | 功能 | 核心验收 |
|---|---|---|
| `image-diff` | 像素差异、阈值、抗锯齿、透明度、热力图、差异比例 | 2×2 图片改变一个像素得到 25% 差异 |
| `image-compress` | JPEG、PNG、WebP 压缩，质量调整、目标字节、前后对比 | 输出体积、质量及目标达成情况准确 |
| `image-crop` | 拖拽裁剪、坐标裁剪、旋转、翻转、等比缩放 | 旋转后宽高及四角像素正确 |
| `image-palette` | 主色提取、HEX、RGB、占比、CSS 变量 | 红蓝各半图片得到两个主要颜色，各占 50% |
| `image-watermark` | 文本和图片水印、定位、边距、透明度、平铺 | 透明度 0% 时像素与原图完全一致 |
| `favicon-gen` | 多尺寸 PNG、ICO、Manifest、HTML 标签 | ICO 多尺寸正确，ZIP 中引用文件完整 |
| `svg-optimize` | 路径简化、结构优化、属性清理、精度控制 | 保留 viewBox、渐变、遮罩、引用及视觉效果 |
| `color-blindness` | 红色盲、绿色盲、蓝色盲和强度调节 | 强度 0% 与原图相同，100% 对照原算法 |
| `gradient-gen` | 线性、径向、圆锥渐变，色标和 CSS 输出 | 色标位置、角度、透明度及预览正确 |
| `css-shadow` | 多层阴影、内阴影、偏移、模糊、扩散、CSS 输出 | 阴影顺序和生成 CSS 一致 |

## 8.3 图片差异算法

Pixelmatch 当前考察版本为 `40558aa7a835ce822771b564c88b644b455627df`。

该版本已经使用 OKLab HyAB 色差计算。

目前 crates.io 的 `pixelmatch 0.1.0` 使用旧版 YIQ 色差算法，直接采用会造成部分结果与上游不一致。

因此需要按当前上游算法移植以下能力。

- OKLab HyAB 色差。
- 抗锯齿像素识别。
- Alpha 混合。
- 透明背景棋盘格。
- 差异掩码。
- 正反向差异颜色。
- 差异像素计数。
- 差异边界框。

对照 [Pixelmatch 核心源码](https://github.com/mapbox/pixelmatch/blob/40558aa7a835ce822771b564c88b644b455627df/index.js) 和 [测试集](https://github.com/mapbox/pixelmatch/blob/40558aa7a835ce822771b564c88b644b455627df/test/test.js)。

## 8.4 色盲模拟算法

实际实现位于 DevToys.Tools。

使用 Brettel 1997 双平面投影模型。

计算流程：

```text
输入 sRGB
  ↓
线性化 RGB
  ↓
选择分离平面
  ↓
颜色投影
  ↓
模拟强度混合
  ↓
重新编码 sRGB
```

测试时对照原实现，要求每个通道误差最多 1 个 8 位色阶，Alpha 保持一致。

参考 [ColorBlindnessSimulatorHelper.cs](https://github.com/DevToys-app/DevToys.Tools/blob/de655a558b1d0e32a2ee8df2cb2a02eefe0b46e0/src/DevToys.Tools/Helpers/ColorBlindnessSimulatorHelper.cs)。

## 8.5 推荐依赖

| 依赖 | 用途 |
|---|---|
| image | 当前图片基础能力 |
| image-webp | WebP 编解码 |
| oxipng | PNG 无损优化 |
| palette | 色彩空间转换 |
| ab_glyph | 文字水印 |
| oxvg_optimiser | SVG 优化 |
| resvg | SVG 渲染回归 |
| csscolorparser | CSS 颜色解析 |
| zip | 图标及多文件输出 |

`imagequant` 当前发布版本使用 GPL-3.0-or-later，按照现有许可证策略选择兼容的替代实现。

---

# 9. Phase 11 · 文件与文档

**新增 10 个工具，完成后共 154 个。**

## 9.1 工具清单与验收标准

| 工具 ID | 功能 | 核心验收 |
|---|---|---|
| `pdf-merge` | 多文件合并、页序调整、指定范围合并 | A2、A1、B1 顺序正确，字体和图片资源完整 |
| `pdf-split` | 单页提取、指定页范围、分组拆分 | 5 页文件按 1-2 和 5,3 分组得到两份各两页文档 |
| `pdf-inspect` | 页数、尺寸、旋转、字体、元信息、加密状态 | 正确读取混合页面尺寸及继承资源 |
| `pdf-to-image` | 页码、DPI、PNG、JPEG、批量导出 | 72×144 pt 页面在 144 DPI 下输出 144×288 px |
| `docx-markdown` | Word 与 Markdown 双向转换 | 标题、段落、列表、表格、图片和链接有效往返 |
| `markdown-preview` | 原生实时预览、同步滚动、目录、代码复制 | 大于 256 KiB 的文档支持增量布局 |
| `archive-inspect` | ZIP、TAR、TAR.GZ 内容查看和选择提取 | 提取后内容逐字节一致，损坏条目有诊断 |
| `file-type` | 文件头检测、真实格式、MIME、扩展名检查 | 改为 JPG 后缀的 PNG 被正确识别 |
| `directory-diff` | 两个目录新增、删除、修改、类型变化对比 | 同长度不同内容文件可正确识别 |
| `duplicate-files` | 重复文件查找、重复组和空间估算 | 三份相同的 5 字节文件估算可回收 10 字节 |

### 9.2 PDF 技术选型

| 依赖 | 调研版本 | 用途 |
|---|---|---|
| lopdf | 0.48.0 | PDF 页树、元信息、拆分和合并 |
| pdf_oxide | 0.3.78 | PDF 渲染候选 |
| docx-rs | 0.4.22 | DOCX 读写 |
| zip | 9.10.1 | ZIP |
| tar | 0.4.47 | TAR |
| file-format | 0.29.0 | 文件内容识别 |

`hayro 0.10.0` 要求 Rust 1.92，现阶段优先验证兼容 Rust 1.89 的 PDF 渲染方案。

PDF 处理工具统一使用从 1 开始的页码和范围表达式。

```text
1,3-5,8
```

多文件合并支持以下顺序参数。

```json
[
  {
    "file": 1,
    "pages": "2,1"
  },
  {
    "file": 2,
    "pages": "1"
  }
]
```

### 9.3 原生 Markdown 预览

现有工具已经包含 `markdown-html` 和 `html-to-markdown`。

新工具重点实现独立预览视图。

- 左侧 Markdown 源码。
- 右侧原生文档渲染。
- 编辑和预览同步滚动。
- 标题目录。
- 表格。
- 代码高亮。
- 代码块复制。
- 任务列表。
- 本地资源显示。
- HTML 导出。
- 超大 Markdown 增量渲染。

复用 [markdown.rs](../../crates/ferkit-core/src/tools/format_dev/markdown.rs) 中的 AST 和标题提取能力。

### 9.4 目录比较与重复文件

目录扫描由 CLI 和 GPUI 的本地文件适配层完成。

通用输入采用规范化文件清单。

```json
{
  "entries": [
    {
      "path": "src/a.txt",
      "kind": "file",
      "size": 3,
      "data": "data:application/octet-stream;base64,YWJj"
    }
  ]
}
```

重复文件处理顺序：

```text
按文件大小分组
  ↓
跳过唯一大小文件
  ↓
计算文件摘要
  ↓
对候选文件逐字节复核
  ↓
输出重复组和空间估算
```

处理符号链接、硬链接、不可读取文件、读取期间文件变化和任务取消。

---

# 10. Phase 12 · 开发辅助工具

**新增 8 个工具，完成后共 162 个。**

| 工具 ID | 具体功能 | 技术实现与验收 |
|---|---|---|
| `phone-format` | 国际号码、本地号码、地区识别、分机、E.164、RFC3966 | 使用 Rust `phonenumber`，英国本地格式可转换为国际格式 |
| `keycode-info` | 按键、组合键、修饰键、重复状态、按下及松开 | GPUI 焦点区域记录事件，CLI/MCP 使用事件 JSON |
| `benchmark` | 多组耗时比较、均值、中位数、标准差、P95、P99 | 共用统计模块，1 到 100 的均值为 50.5，P95 为 95 |
| `git-log-format` | Git 日志转 Markdown、分组、版本摘要 | 解析 Conventional Commits、scope 和 Breaking Change |
| `git-branch-name` | 分支名与提交标题生成、Issue 编号、类型前缀 | 复用 slugify，处理命名限制和 Unicode |
| `package-diff` | Cargo.toml、Cargo.lock、package.json、package-lock.json 差异 | 识别新增、移除、升级、降级、约束和来源变化 |
| `path-convert` | Windows、Unix、File URI、UNC 路径互转 | 使用平台无关词法解析，覆盖中文、空格和百分号 |
| `human-readable` | 数字、字节、时间、计量单位格式化与反向解析 | 共用当前单位换算代码，覆盖 SI、IEC 和精度 |

### 键盘事件工具

桌面端在用户进入按键检测面板并获得焦点时记录事件。

CLI 和 MCP 接受以下等价输入。

```json
{
  "kind": "down",
  "key": "k",
  "modifiers": ["ctrl"]
}
```

输出标准化按键名称和快捷键表示。

### Benchmark 统计约定

分位数使用 nearest-rank 算法。

```text
rank = ceil(p × n / 100)
```

偶数样本的中位数使用中间两项平均值。

统一支持 ns、µs、ms 和 s 输入，允许指定基准组，输出相对变化率。

---

# 11. 现有 12 个工具增强

本轮已核对现有工具实际参数，以下功能均基于当前实现继续增强。

## 11.1 增强清单

| 工具 | 已有能力 | 新增功能 |
|---|---|---|
| `curl-parse` | JSON、Fetch、Rust Reqwest、Python Requests、Go HTTP | Java OkHttp、Kotlin、Swift、Axios、PHP、C# |
| `json-format` | 缩进、压缩、递归键排序 | JSON5 输出、自然排序、倒序、指定层级折叠 |
| `json-diff` | 数组顺序忽略、报告、JSON Patch | 忽略指定路径、数组主键匹配 |
| `regex-test` | 捕获组数据、区间高亮、替换 | 捕获组表格、CSV/JSONL 导出、点击定位 |
| `cron-explain` | Cron 解析及未来执行时间 | 可视化表达式编辑器、指定基准时间 |
| `timestamp` | 秒、毫秒、微秒、纳秒、固定偏移 | 批量转换、时间差、日历选择 |
| `qr-generate` | 四种纠错等级、SVG、PNG、Unicode | Logo、前景色、背景色、圆角 |
| `barcode-gen` | Code 128、EAN-13 | Code 39、EAN-8、UPC-A、Data Matrix |
| `image-inspect` | EXIF、缩放、基础格式转换 | AVIF、ICC 色彩配置分析 |
| `code-format` | CSS、HTML、JS | TypeScript、JSX、TSX、SCSS |
| `line-tools` | 去重、排序、反转、行号 | 随机打乱、指定列排序、批量前后缀 |
| `table-convert` | CSV、TSV、Markdown、HTML、SQL、JSON | Excel 剪贴板兼容、LaTeX 表格 |

## 11.2 cURL 代码生成器

参考 [curlconverter 各语言生成器](https://github.com/curlconverter/curlconverter/tree/acd94053bdcc25228b24e4ac4e5ae1d645ac5eee/src/generators)。

现有 [curl.rs](../../crates/ferkit-core/src/tools/network_web/curl.rs) 已经实现 cURL 参数解析、请求头处理、请求体解析和多个目标生成器。

建议拆分为：

```text
network_web/curl/
├── mod.rs
├── parser.rs
├── request.rs
└── generators/
    ├── fetch.rs
    ├── reqwest.rs
    ├── python_requests.rs
    ├── go_http.rs
    ├── java_okhttp.rs
    ├── kotlin.rs
    ├── swift.rs
    ├── axios.rs
    ├── php.rs
    └── csharp.rs
```

新增目标：

```text
java-okhttp
kotlin
swift
axios
php
csharp
```

每个生成器必须覆盖字符串转义、重复请求头、查询参数、JSON 请求体、表单数据以及多行输入。

## 11.3 JSON 差异增强

新增参数：

```json
{
  "ignore_paths": [
    "/created_at",
    "/updated_at",
    "/metadata/request_id"
  ],
  "array_keys": {
    "/users": "id",
    "/products": "sku"
  }
}
```

数组按指定主键匹配。

重复主键和缺失主键需要返回路径错误。

生成 JSON Patch 后，应用结果应当在相同的比较规则下与目标数据等价。

## 11.4 二维码增强

原有二维码已经支持 L、M、Q、H 四种纠错级别。

新增能力：

- Logo 图片。
- Logo 尺寸比例。
- 前景色。
- 背景色。
- 透明背景。
- 模块圆角。
- 定位框样式。
- 配色预览。
- 生成结果回读验证。

所有增强后的二维码都通过 `qr-decode` 进行回读测试，并覆盖中文、透明背景和较高遮挡面积。

---

# 12. CLI、MCP、GPUI 与 Pipeline 一致性

## 12.1 每个工具必须提供的元数据

按现有 `Tool` Trait 实现适用方法。

```rust
fn id(&self) -> &'static str;
fn name(&self) -> &'static str;
fn summary(&self) -> &'static str;
fn category(&self) -> ToolCategory;

fn aliases(&self) -> &'static [&'static str];
fn keywords(&self) -> &'static [&'static str];

fn options_schema(&self) -> Vec<OptionSpec>;

fn sample_input(&self) -> Option<ToolSample>;

fn is_two_pane(&self) -> bool;
fn accepts_empty_input(&self) -> bool;
fn is_deterministic(&self) -> bool;
```

同时根据工具内容实现语法高亮、文件扩展名、预览类型、反向参数和智能识别逻辑。

## 12.2 CLI 验收

新增工具应能通过以下方式使用。

```bash
ferkit tools list
ferkit tools describe jsonl-convert

ferkit run jsonl-convert --file records.jsonl

ferkit run charset-convert \
  --file input.txt \
  -o from=gbk \
  -o to=utf-8 \
  -O output.txt

ferkit run file-compare \
  --file old.bin \
  --right-file new.bin

ferkit run sql-transpile \
  'SELECT IFNULL(a, 0) FROM t' \
  -o from=mysql \
  -o to=postgres
```

## 12.3 MCP 验收

统一使用下划线形式的工具名称。

```text
ferkit_jsonl_convert
ferkit_charset_convert
ferkit_json_tree
ferkit_image_diff
ferkit_pdf_merge
```

需要验证：

- `tools/list` 自动发现。
- 参数 JSON Schema。
- 必填参数。
- 双输入参数。
- 未知参数拒绝。
- 类别过滤。
- 取消请求。
- 结构化结果。
- 图片内容去重。
- 大型结果大小限制。
- 幂等性声明。
- Pipeline 间接调用的类别检查。

MCP 的非图片附件可以增加显式 Data URI 导出选项和响应大小限制。

## 12.4 五语言国际化

以下五个资源文件必须同步修改。

```text
crates/ferkit-gpui/locales/
├── en.yml
├── zh-CN.yml
├── zh-TW.yml
├── ja.yml
└── ko.yml
```

新增内容包括：

- `tool_name`
- `tool_summary`
- `option_label`
- `option_description`
- `two_pane`
- 专用视图交互文案
- 分类名称
- 导出和错误提示

复用已有国际化覆盖率测试，避免出现非英文界面大量回退到英文的情况。

---

# 13. 性能与资源要求

## 13.1 桌面性能

继承上轮已经建立的前台性能基准。

```bash
cargo run --locked --release \
  -p ferkit-gpui \
  --features frame-bench \
  -- --frame-bench
```

每个场景预热 60 帧，采样 360 次，至少重复三轮。

现有性能基线：

| 场景 | 上轮实测 |
|---|---:|
| 工作区连续重绘 | 约 120 FPS |
| 10,000 条 JSON 数据滚动 | 约 120 FPS |
| 编辑器连续输入 | 约 120 FPS |
| Metal 稳态正常呈现比例 | 99.72% |

新增工具需要扩展以下场景的性能测试。

- 万级 JSON 树节点展开与滚动。
- 十万行 CSV 表格滚动。
- 双图片缩放和对比。
- 大型文件差异定位。
- Markdown 实时预览。
- 多页 PDF 缩略图。
- 162 个工具的侧栏和命令面板搜索。

## 13.2 大数据处理

| 项目 | 验收目标 |
|---|---|
| 智能识别 | 64 KiB 样本低于 5 ms |
| JSONL | 支持跨读取块记录和逐行取消 |
| CSV | 过滤和投影支持逐行处理 |
| 二进制比较 | 固定大小分块读取 |
| 图片 | 解码前验证尺寸和像素预算 |
| PDF | 分页处理和取消 |
| 压缩包 | 限制实际展开字节数和条目数 |
| Pipeline | 避免重复保存完整大型中间结果 |
| UI | 文件及 CPU 密集操作进入后台执行 |

需要分别测量计算内存和完整输出占用。

部分工具即使采用流式输入，最终 `ToolOutput.text` 仍然持有完整输出，这部分需要纳入资源预算。

---

# 14. 功能对齐与自动化测试

## 14.1 开源功能对齐标准

每个需要移植的工具都要维护一份功能对照记录。

| 字段 | 内容 |
|---|---|
| upstream | 上游仓库 |
| revision | 固定 SHA 或 crate 版本 |
| source | 源码文件 |
| capability | 对应功能 |
| input | 测试输入 |
| options | 上游与本地参数映射 |
| expected | 上游预期结果 |
| actual | FerKit 实际结果 |
| status | pending、partial、passed |
| regression | 回归测试名称 |
| difference | 已知差异及原因 |

对齐方式按数据类型选择。

| 类型 | 比较标准 |
|---|---|
| 文本转换 | 原始文本、换行、转义和编码 |
| JSON | 值语义及需要保留的顺序 |
| 二进制 | 逐字节比较 |
| 图片 | 解码像素、掩码和统计结果 |
| PDF | 页序、资源、尺寸、正文及渲染 |
| Office | 段落、表格、图片、样式及关系 |
| SQL | AST、目标语法和样例查询结果 |
| OpenAPI | 规则 ID、严重度、路径和数量 |
| 随机生成 | 固定种子和 Schema 有效性 |
| GUI | 操作路径、状态、预览和导出 |

任何仍然存在功能缺失、占位实现或未验证降级的项目，保持 `partial` 状态。

## 14.2 当前需要同步维护的硬编码

现有工程包含多处对 112 个工具、114 个 MCP 工具、8 个双栏工具和分类数量的显式断言。

每批新增工具时需要同步检查以下文件。

| 文件 | 需要更新的内容 |
|---|---|
| [engine.rs](../../crates/ferkit-core/tests/engine.rs) | 注册数量、双输入集合、分类 |
| [tools_pro.rs](../../crates/ferkit-core/tests/tools_pro.rs) | 分类计数、别名、双输入数量 |
| [main.rs](../../crates/ferkit-cli/src/main.rs) | CLI 帮助中的工具数量 |
| [mcp.rs](../../crates/ferkit-cli/src/mcp.rs) | MCP 数量及 Schema 断言 |
| [cli_and_mcp.rs](../../crates/ferkit-cli/tests/cli_and_mcp.rs) | CLI/MCP 集成测试 |
| [workspace/tests.rs](../../crates/ferkit-gpui/src/workspace/tests.rs) | 桌面全工具及默认示例 |
| [i18n.rs](../../crates/ferkit-gpui/src/i18n.rs) | 类别和五语言覆盖 |
| [verify-install.py](../../scripts/verify-install.py) | 安装包工具数量断言 |
| [ci.yml](../../.github/workflows/ci.yml) | Feature 编译循环及测试描述 |
| [README.md](../../README.md) | 功能清单、示例和统计 |

优先建立集中维护的注册数量预期，保留工具集合、别名唯一性和分类完整性断言。

## 14.3 每批必须执行的检查

```bash
cargo fmt --all -- --check
```

```bash
cargo clippy --locked --workspace \
  --all-targets -- -D warnings
```

```bash
cargo test --locked --workspace
```

```bash
cargo +1.89 check --locked \
  -p ferkit-core \
  -p ferkit-cli \
  -p ferkit-bench \
  --all-targets
```

```bash
cargo +1.100 check --locked \
  -p ferkit-gpui \
  --all-targets
```

```bash
cargo deny check bans licenses sources
cargo audit --deny warnings
```

```bash
cargo bench --locked -p ferkit-bench -- --test
```

```bash
cargo build --locked --release \
  -p ferkit-cli \
  -p ferkit-gpui
```

```bash
python3 scripts/verify-install.py target/release
```

新增分类后单独验证 Feature。

```bash
cargo check --locked -p ferkit-core \
  --no-default-features \
  --features table-data
```

```bash
cargo check --locked -p ferkit-core \
  --no-default-features \
  --features image-design
```

```bash
cargo check --locked -p ferkit-core \
  --no-default-features \
  --features file-docs
```

---

# 15. 最终交付验收标准

| 项目 | 目标 |
|---|---|
| 原子工具 | 162 |
| MCP 工具 | 164 |
| 工具分类 | 11 |
| 原有工具增强 | 12 |
| 新增工具默认示例 | 全部通过 |
| 五语言覆盖 | 100% |
| CLI 调用 | 全部通过 |
| MCP 参数校验及调用 | 全部通过 |
| GPUI 自动化测试 | 全部通过 |
| Pipeline 组合 | 按支持的输入输出类型全部通过 |
| Rustfmt | 通过 |
| Clippy | 零警告 |
| Cargo Deny | 通过 |
| Cargo Audit | 通过 |
| Core MSRV | Rust 1.89 |
| GPUI MSRV | Rust 1.100 |
| macOS | 构建及安装验证 |
| Windows | 构建、安装、升级及卸载验证 |
| Linux | 构建及启动验证 |
| 桌面性能 | 120 Hz 前台回归达标 |
| 开源代码来源 | 可追溯 |
| 已承诺功能对齐 | 每项均有对应验证记录 |
