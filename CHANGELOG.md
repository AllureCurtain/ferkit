# FerKit 更新记录

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [0.1.0] · 待发布

### Added
- 内置 **162 个离线工具**（覆盖 **11 大分类**、含 **19 个双栏工具**）、Unix 管道友好的 CLI、暴露 **164 个 MCP 工具**的 `ferkit mcp` 与 5 语种（中/繁/英/日/韩）GPUI 桌面端。
- MCP Server 新增渐进式路由模式 `--mode router`（5 个元工具按需发现，大幅节省 Agent 上下文 Token）以及 `--profile <core|web|crypto|data|docs|minimal|full>` 场景预设裁剪。
- 隔离多标签工作流，支持参数表单、配方导入导出、取消运行和可选草稿恢复。
- 为 CLI 增加流式输入、管道提前关闭处理、Codex 配置生成与可选 MCP 并发。
- 增加 macOS、Windows、Linux 安装包演练和启动验证；更新检查默认关闭。

### Security
- 禁止图片/二维码等工具把文本输入隐式当作本地文件路径读盘，统一改用显式 `--file` / `ToolInput::File` 并施加字节上限。
- 为 DOCX 与 XLSX/ODS 解析增加 ZIP 条目数与未压缩总字节预检，拦截解压炸弹；为 `unpivot`、目录清单与单文件扫描补齐资源上限。
- 强化草稿持久化体积限制与配置文件 `0600` 权限保护，敏感参数永不落盘。

### Changed & Fixed
- 重构 `pdf-split` 为按需抽取目标页及可达间接对象，消除多页拆分时的整本克隆放大，并补齐多页 JPEG 预览图。
- 完善桌面端 5 语种 i18n 覆盖与渲染/交互性能优化，修复文件加载覆盖另一标签、双栏对比读取占位提示、执行失败后仍显示旧结果等问题。
