# SmartCode — AI 驱动的编程助手 CLI

Rust 实现的 SmartCode 开源复刻，运行在终端中。

## 构建与测试

```bash
cargo build              # 编译
cargo test --lib         # 运行单元测试
cargo run                # 启动 TUI 交互模式
cargo run -- --prompt "你好"  # headless 模式
```

## 项目结构

```
src/
├── main.rs              # 入口：CLI 参数解析，run_tui / run_headless
├── lib.rs               # 库根
├── agent/               # Agent 引擎核心
│   ├── engine.rs        # AgentEngine：submit_message, build_system_prompt
│   ├── loop.rs          # agent_loop：LLM 调用 → 工具执行 → 多轮循环
│   ├── context.rs       # ToolUseContext：工具执行上下文
│   ├── state.rs         # LoopState：循环状态管理
│   └── subagent.rs      # 子 Agent 类型定义和工具过滤
├── llm/                 # LLM 后端抽象
│   ├── config.rs        # LlmConfig, ProviderType
│   ├── types.rs         # Message, ContentBlock, AgentEvent, StreamEvent
│   ├── anthropic.rs     # SmartCode Compatible 后端
│   ├── openai.rs        # OpenAI 兼容后端（也支持 DashScope 等）
│   └── provider.rs      # LlmProvider trait
├── tools/               # 工具实现（每个文件一个工具）
│   ├── trait.rs         # Tool trait 定义
│   ├── registry.rs      # ToolRegistry：工具注册与查找
│   ├── executor.rs      # 并发工具执行器
│   ├── bash/            # Bash 工具（命令执行 + 沙箱）
│   ├── file_read.rs     # Read 工具
│   ├── file_edit.rs     # Edit 工具
│   ├── file_write.rs    # Write 工具
│   ├── glob.rs          # Glob 文件搜索
│   ├── grep.rs          # Grep 内容搜索
│   ├── agent/           # Agent 子 Agent 工具
│   ├── send_message.rs  # SendMessage 工具
│   ├── ask_user.rs      # AskUserQuestion 工具
│   ├── task.rs          # TaskCreate/TaskUpdate/TaskList
│   ├── web_search.rs    # WebSearch 工具
│   └── ...
├── tui/                 # TUI 界面（ratatui）
│   ├── app.rs           # App 主循环, UserCommand, UiEvent
│   ├── chat.rs          # 聊天渲染, render_welcome_banner（皮卡丘横幅）
│   ├── input.rs         # 输入框
│   ├── markdown.rs      # Markdown 渲染
│   ├── permission_dialog.rs  # 权限确认弹窗
│   └── tool_display.rs  # 工具调用显示
├── permissions/         # 权限系统
│   ├── mod.rs           # PermissionMode, PermissionDecision
│   ├── context.rs       # PermissionContext
│   └── security.rs      # SecurityChain 风险检测
├── context/             # 系统提示词构建
│   └── system_prompt.rs # SystemPromptBuilder, DefaultPromptFactory
├── constants/           # 常量
│   └── prompts.rs       # IDENTITY_PROMPT, BEHAVIOR_RULES 等模板
├── config/              # 配置系统
│   ├── settings.rs      # Settings 多层配置加载
│   └── smartcode_md.rs     # SMARTCODE.md 发现与解析
├── hooks/               # Hook 系统
├── session/             # 会话持久化
├── i18n/                # 国际化
└── skills/              # 技能（/commit 等快捷命令）
```

## 关键架构

- **Agent 循环**: `agent_loop` 在 `src/agent/loop.rs` — 发送消息给 LLM，解析工具调用，执行工具，把结果追加到消息列表，循环直到 LLM 不再调用工具
- **权限检查**: 每次工具调用前经过 `PermissionContext.check()` — 返回 Allow / Deny / Ask
- **TUI 双通道**: `UserCommand`（用户→引擎）和 `UiEvent`（引擎→界面）通过 `mpsc::unbounded_channel` 通信
- **LLM Provider**: trait `LlmProvider`，支持 Anthropic、OpenAI 兼容（DashScope/vLLM/Ollama）

## 注意事项

- 目标是 1:1 复刻 SmartCode 的功能和行为
- TUI 使用 ratatui + crossterm
- 支持中英文双语
