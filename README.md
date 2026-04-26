# SmartCode

<div align="center">

**Rust 构建的 AI 编程助手 CLI，面向终端研发工作流**

支持交互式 TUI、Headless 自动化、多模型后端、工具调用、权限治理、MCP 扩展、记忆系统与会话恢复。

[快速开始](#快速开始) • [核心特性](#核心特性) • [项目结构](#项目结构) • [配置说明](#配置说明) • [开发测试](#开发测试) • [生态推荐](#生态推荐)

</div>

---

## 为什么是 SmartCode

SmartCode 旨在提供一个“终端原生”的 AI 编程助手体验：

- 既能像聊天助手一样理解任务、持续对话、追踪上下文
- 也能像工程工具一样读写文件、执行命令、搜索代码、管理任务
- 还能通过配置、插件、Hook、Skill、MCP 等机制嵌入现有研发流程

如果你希望在终端里拥有一个可控、可扩展、可自动化的 AI 开发助手，SmartCode 正是为此而设计。

## 核心特性

### 交互与使用体验

- **交互式 TUI**：基于 `ratatui` + `crossterm` 构建，支持 Markdown 渲染、滚动浏览、输入历史与主题切换
- **Headless 模式**：支持 `--prompt` 触发一次性任务，便于脚本、自动化流水线与 CI/CD 集成
- **会话恢复**：支持持久化历史会话，并通过 `--resume` 恢复上下文
- **多种输出形式**：支持普通流式输出与 `--print` 最终结果输出模式

### 模型与推理能力

- **多后端支持**：兼容 Anthropic、OpenAI、Ollama、vLLM 等后端
- **可自定义模型与 API 地址**：可通过 CLI、配置文件、环境变量灵活指定 `provider`、`model`、`base_url`
- **成本感知**：提供 token 统计、费用估算和预算上限控制

### 工具系统

默认工具注册表覆盖多类研发能力：

- **文件处理**：Read / Edit / Write
- **代码搜索**：Glob / Grep
- **命令执行**：Bash
- **任务管理**：TaskCreate / TaskUpdate / TaskList / TaskGet / TodoWrite / TaskOutput / TaskStop
- **用户交互**：AskUserQuestion
- **开发增强**：NotebookEdit / LSP / Config / Brief / ToolSearch
- **扩展接口**：MCP 工具、MCP 资源访问、MCP Auth
- **协作能力**：Agent / SendMessage / TeamCreate / TeamDelete / Worktree / PlanMode
- **其他能力**：Memory / Sleep / Cron / ComputerUse 等

> 实际可用工具会受到权限模式、计划模式、配置项和插件注册结果影响。

### 安全与治理

- **多种权限模式**：`default`、`plan`、`accept-edits`、`auto`、`bypass`、`dont-ask`
- **规则与上下文治理**：支持会话级规则注入与工具禁用控制
- **文件与命令安全校验**：包含文件系统权限校验与 Bash 风险分类
- **更适合工程场景**：兼顾自动化执行和安全边界管理

### 可扩展性

- **SMARTCODE.md 注入**：项目级规则、编码规范、背景知识可自动注入上下文
- **多层配置系统**：用户级、项目级、本地级配置叠加
- **插件与 MCP 集成**：可动态加载扩展工具能力
- **Hook 系统**：在关键事件上触发 Shell/外部流程联动
- **Skill 系统**：用 Markdown 模板封装常用工作流

## 适用场景

SmartCode 适合以下场景：

- 在终端中进行日常代码分析、修改、重构与解释
- 作为 AI-native CLI 集成到研发或运维流程中
- 在脚本或 CI 中执行一次性总结、检查、生成任务
- 通过 MCP / 插件机制连接内部平台、知识库或工具系统
- 作为学习 Rust Agent CLI 架构的参考项目

## 技术栈

- **语言**：Rust 2021
- **异步运行时**：Tokio
- **CLI 解析**：Clap
- **终端 UI**：Ratatui、Crossterm
- **HTTP / 流式请求**：Reqwest、WebSocket
- **序列化**：Serde、Serde JSON、TOML
- **Markdown**：pulldown-cmark
- **语法高亮**：syntect
- **日志与追踪**：tracing、tracing-subscriber
- **测试与基准**：cargo test、criterion

## 项目结构

当前仓库的核心结构大致如下：

```text
.
├── src/
│   ├── main.rs           # CLI 入口：参数解析、模式切换、引擎启动
│   ├── lib.rs            # 模块总入口
│   ├── agent/            # Agent 执行引擎、子代理/协作逻辑
│   ├── llm/              # Provider 抽象、模型配置、流式事件
│   ├── tools/            # 工具注册表与内置工具实现
│   ├── permissions/      # 权限模式、规则、评估、安全治理
│   ├── context/          # 系统提示与上下文拼装
│   ├── memory/           # 记忆系统
│   ├── session/          # 会话持久化与恢复
│   ├── skills/           # Skill 执行与模板机制
│   ├── plugins/          # 插件系统
│   ├── hooks/            # Hook 事件与处理器
│   ├── mcp/              # MCP 协议桥接
│   ├── tui/              # 终端交互层
│   ├── config/           # 配置加载与合并
│   ├── git/              # Git 集成
│   ├── bridge/           # Bridge 相关能力
│   ├── server/           # 服务端能力
│   ├── swarm/            # 多代理协作
│   ├── ide/              # IDE 相关集成
│   └── ...
├── tests/                # 集成测试与行为测试
├── benches/              # 基准测试
├── install.sh            # 安装脚本
├── SMARTCODE.md          # 项目级规则/提示注入入口
├── PLAN.md               # 规划文档
└── TODOLIST.md           # 待办事项
```

从 `src/lib.rs` 暴露出的模块可以看出，项目已经覆盖：Agent、工具执行、权限治理、记忆、插件、MCP、TUI、Bridge、Swarm、IDE、Computer Use 等较完整能力域。

## 架构概览

一个典型的执行链路如下：

1. **CLI 入口**解析参数并切换到 TUI 或 Headless 模式
2. **Settings** 从多层配置源加载并合并配置
3. **LlmConfig** 选择 Provider、模型、token 限额等推理参数
4. **ToolRegistry** 注册默认工具，并按需加载插件 / MCP 工具
5. **PermissionContext** 构建权限模式与规则上下文
6. **AgentEngine** 接收用户消息，组织上下文并调用模型
7. **模型流式输出** 根据需要触发工具调用、权限请求、用户交互
8. **Session / Memory / Hooks** 分别负责持久化、长期信息与事件联动

## 安装

### 一键安装（推荐）

```bash
curl -fsSL https://raw.githubusercontent.com/smartcode-ai/smart-code/main/install.sh | bash
```

### 从源码构建

```bash
git clone https://github.com/smartcode-ai/smart-code.git
cd smart-code
cargo build --release
# 二进制文件位于 target/release/smart-code
```

### 本地开发安装

```bash
cargo install --path .
```

## 快速开始

### 交互式 TUI

```bash
smart-code
```

启动后可直接输入任务，例如：

- `解释这个仓库的架构`
- `搜索所有和权限系统相关的实现`
- `帮我重构 auth 模块并补测试`
- `总结当前项目的发布准备工作`

常用快捷键：

- `Enter`：发送消息
- `Shift+Enter`：换行
- `Up / Down`：浏览输入历史
- `Alt+T`：切换深色/浅色主题
- `PageUp / PageDown`：滚动聊天记录
- `Esc`：退出

### Headless 模式

```bash
# 单次提问
smart-code --prompt "解释这个项目的架构"

# 指定提供者与模型
smart-code --provider openai --model gpt-4o --prompt "优化这段代码"

# 指定工作目录
smart-code -C /path/to/project --prompt "分析这个仓库中的测试策略"

# 限制预算
smart-code --max-budget 1.0 --prompt "重构 auth 模块"

# 仅输出最终结果，适合脚本管道
smart-code --prompt "总结最近改动" --print
```

### 恢复历史会话

```bash
smart-code --resume list
smart-code --resume <session-id>
```

## 常用命令示例

```bash
# 查看帮助
smart-code --help

# 使用本地模型
smart-code --provider ollama --model qwen2.5-coder --prompt "解释 src/main.rs"

# 在指定目录运行
smart-code -C ~/work/my-project --prompt "列出需要补测试的模块"

# 指定自定义 API 地址
smart-code --provider openai --base-url http://localhost:8080/v1 --prompt "检查这个仓库"

# 输出适合脚本消费的最终结果
smart-code --prompt "生成发布说明" --print > release-notes.md
```

## 命令行参数

| 参数 | 说明 |
|---|---|
| `--prompt` | 以非交互模式发送单条提示词 |
| `--model` | 指定模型名称 |
| `--provider` | 指定后端，如 `anthropic` / `openai` / `ollama` / `vllm` |
| `--permission-mode` | 指定权限模式 |
| `--max-budget` | 指定最大预算（美元） |
| `--headless` | 强制无界面模式 |
| `--resume` | 恢复指定会话，或传入 `list` 查看最近会话 |
| `-C, --cwd` | 指定工作目录 |
| `--base-url` | 指定自定义 API 地址 |
| `--api-key` | 显式传入 API Key |
| `--max-tokens` | 限制单次响应最大 token |
| `--print` | 仅输出最终文本结果 |

## 配置说明

SmartCode 支持多层配置加载，优先级从低到高大致为：

1. `~/.config/smart-code/settings.json`
2. `<project>/.smart-code/settings.json`
3. `<project>/.smart-code/local-settings.json`
4. 环境变量
5. CLI 参数

### 配置示例

```json
{
  "model": "smartcode-sonnet-4-20250514",
  "provider": "anthropic",
  "permission_mode": "auto",
  "max_budget_usd": 5.0,
  "custom_instructions": "代码注释使用中文",
  "theme": "dark",
  "language": "zh",
  "vim_mode": true,
  "auto_compact": true,
  "max_tokens": 8192,
  "temperature": 0.2,
  "hooks_enabled": true,
  "output_style": "full"
}
```

### 常见配置字段

| 字段 | 说明 |
|---|---|
| `model` | 默认模型名称 |
| `provider` | 默认模型提供方 |
| `api_key` | API Key |
| `base_url` | 自定义接口地址 |
| `permission_mode` | 权限模式 |
| `max_budget_usd` | 预算上限 |
| `custom_instructions` | 自定义系统指令 |
| `theme` | 主题，如 `dark` / `light` |
| `language` | 语言，如 `zh` / `en` |
| `allowed_tools` / `disabled_tools` | 工具白名单 / 禁用列表 |
| `permission_rules` | 细粒度权限规则 |
| `mcp_servers` | MCP 服务配置 |
| `hooks` | Hook 配置 |
| `env` | 工具执行时注入的环境变量 |
| `vim_mode` | 是否开启 Vim 风格按键 |
| `auto_compact` | 上下文超限时是否自动压缩 |
| `max_tokens` | 单轮最大 token |
| `temperature` | 采样温度 |
| `output_style` | 输出风格 |

### 环境变量

| 变量 | 说明 |
|---|---|
| `OPENAI_API_KEY` | OpenAI API 密钥 |
| `ANTHROPIC_API_KEY` | Anthropic API 密钥 |
| `SMARTCODE_MODEL` | 默认模型 |
| `SMARTCODE_PROVIDER` | 默认 Provider |
| `SMARTCODE_PERMISSION_MODE` | 默认权限模式 |
| `SMARTCODE_MAX_BUDGET` | 默认预算上限 |
| `SMARTCODE_BASE_URL` | 自定义 API 地址 |
| `SMARTCODE_LANGUAGE` | 界面语言 |
| `SMART_CODE_LOG` | 日志级别 |

## SMARTCODE.md

在项目根目录放置 `SMARTCODE.md` 文件后，SmartCode 会自动将其中内容注入系统提示词。适合放入：

- 团队编码规范
- 目录边界约束
- 测试与提交流程要求
- 注释语言、日志风格等协作约定
- 项目背景知识和上下文补充

示例：

```md
# Project Rules
- 所有新增接口必须补充测试
- 优先复用现有模块，避免重复实现
- 注释使用中文，日志使用英文
```

## 权限模式

| 模式 | 说明 |
|---|---|
| `default` | 默认模式，逐个确认 |
| `plan` | 偏只读的计划模式 |
| `accept-edits` | 自动接受文件编辑 |
| `auto` | 由 AI 与规则综合判断 |
| `bypass` | 允许全部操作 |
| `dont-ask` | 拒绝所有需要授权的操作 |

对于自动化脚本，常见组合是：`--prompt` + `--print` + `--permission-mode`。

## 插件、Hook 与 MCP

### MCP / 插件

程序启动时会初始化插件管理器，并尝试启动 MCP 插件，然后将其能力动态注册进工具系统。因此，SmartCode 并不只是一个单体 CLI，而更像一个可以不断扩展的 Agent 运行容器。

### Hook

你可以在配置中定义 Hook，让 SmartCode 在特定事件上触发命令：

```json
{
  "hooks": [
    {
      "event": "tool_completed",
      "command": "echo tool finished",
      "timeout_ms": 3000
    }
  ]
}
```

适用场景：

- 工具执行审计
- 自动通知
- 与外部脚本联动
- 团队研发流程自动化

## 开发测试

### 运行测试

```bash
cargo test
```

### 运行指定测试

```bash
cargo test permission_flow_test
cargo test session_resume_test
```

### 运行 Benchmark

```bash
cargo bench
```

从仓库中的 `tests/` 与 `benches/` 可以看到，项目已覆盖的方向包括：

- 权限与安全
- 会话生命周期
- 配置加载
- Hook / MCP / Plugin
- Git 集成
- Skill / Tool 执行
- Swarm / Team / Agent 协作
- Bridge / IDE / Computer Use
- Token / 成本 / 吞吐表现

## FAQ

### 1. SmartCode 更适合交互使用还是脚本使用？

两者都支持。

- 如果你希望进行连续协作、逐步修改和人工确认，推荐使用 TUI
- 如果你希望做自动化分析、结果生成或流水线集成，推荐使用 `--prompt` + `--print`

### 2. 是否支持本地模型？

支持。当前 CLI 参数与配置层已经支持 `ollama`、`vllm` 等本地/自托管后端。

### 3. 是否可以限制工具权限？

可以。SmartCode 提供权限模式、规则机制和工具过滤能力，适合在不同风险级别下使用。

### 4. 是否支持项目级规范注入？

支持。你可以通过 `SMARTCODE.md` 持续向 Agent 注入项目约束和背景知识。

## 生态推荐

如果你不仅需要“AI 编程助手”，还希望配套一个“图形化的 SSH / 运维终端工具”，推荐关注 **[SmartShell](https://github.com/csiyj227/SmartShell)**。

### SmartShell 是什么

根据其公开仓库信息，SmartShell 是一个基于 **Electron + React + TypeScript** 构建的开源 SSH 终端管理工具，定位偏向现代化运维 / 远程连接工作台，核心方向包括：

- SSH 连接管理
- 多标签与终端操作
- SFTP 文件管理
- 服务器监控
- AI 辅助能力
- 多语言与跨平台桌面支持

从仓库结构与依赖看，它更偏 **桌面端远程连接与运维管理应用**，而 SmartCode 更偏 **终端内的 AI 编程/工程助手 CLI**。

### 为什么值得一起关注

两者有明显互补性：

- **SmartCode**：适合本地代码仓库、CLI 自动化、工程任务编排
- **SmartShell**：适合远程服务器连接、SSH 管理、SFTP 文件操作、运维工作台

如果你的工作流同时包含“本地研发 + 远程运维”，这两个项目可以形成很好的搭配：

- 在 **SmartCode** 中完成代码分析、修改、生成与自动化任务
- 在 **SmartShell** 中完成服务器连接、远程命令执行、文件传输与监控排障

### 推荐语

> 想找一款更偏桌面化、可视化、面向 SSH 运维场景的开源工具？可以试试 SmartShell。  
> GitHub: https://github.com/csiyj227/SmartShell

> 注：以上介绍基于其公开仓库 README、`package.json` 与项目目录结构整理，如对外定位有更新，建议以 SmartShell 官方仓库说明为准。

## 文档导航

- [快速开始](./docs/quickstart.md)
- [权限说明](./docs/permissions.md)
- [集成说明](./docs/integrations.md)
- [贡献指南](./CONTRIBUTING.md)
- [架构说明](./docs/architecture.md)
- [配置说明](./docs/configuration.md)

## 贡献指南

欢迎提交 Issue、文档改进建议、测试补充和功能 PR。

建议贡献流程：

1. Fork 仓库
2. 创建功能分支
3. 完成修改并补充必要测试
4. 确保 `cargo test` 通过
5. 提交 PR，并说明变更背景与影响范围

如果后续需要，还可以继续补充 `CONTRIBUTING.md`、`CODE_OF_CONDUCT.md` 和更细致的开发规范。

## Roadmap 参考

仓库中已包含：

- `PLAN.md`：项目规划与设计思路
- `TODOLIST.md`：功能待办与实现进度
- `SMARTCODE.md`：项目级系统提示与规范注入入口

后续建议继续补充：

1. 架构图 / 时序图
2. 完整配置字段参考
3. MCP / Plugin / Hook 实战示例
4. 发布流程与版本说明
5. FAQ 与贡献文档拆分

## 许可证

MIT License
