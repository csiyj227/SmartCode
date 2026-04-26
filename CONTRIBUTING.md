# Contributing to SmartCode

感谢你关注 SmartCode，欢迎通过 Issue、文档改进、测试补充、功能 PR 等方式参与项目建设。

## 你可以贡献什么

- 修复 Bug
- 改进 README / 文档
- 补充测试或 benchmark
- 新增工具能力
- 改进权限系统、安全策略和用户体验
- 增强 MCP / 插件 / Hook / Skill 生态

## 开发环境

- Rust 1.80+
- Cargo
- macOS / Linux / Windows 均可，但建议优先在类 Unix 环境下开发和测试

## 本地开发

```bash
git clone <your-fork-url>
cd smart-code
cargo build
cargo test
```

开发过程中建议至少执行：

```bash
cargo fmt
cargo test
```

如果仓库后续启用了 clippy，也建议执行：

```bash
cargo clippy --all-targets --all-features
```

## 分支与提交建议

建议使用清晰的分支命名：

- `feature/...`
- `fix/...`
- `docs/...`
- `refactor/...`
- `test/...`

提交信息建议简洁明确，例如：

- `feat: add MCP resource read support`
- `fix: handle session resume edge case`
- `docs: improve README configuration section`
- `test: add permission flow coverage`

## Pull Request 建议

提交 PR 时，建议说明以下内容：

1. 变更背景
2. 主要修改点
3. 是否影响现有行为
4. 是否补充测试
5. 是否需要更新文档

## 代码风格

- 优先遵循现有模块风格和命名方式
- 尽量保持单一职责，避免把多种逻辑堆叠在一个模块中
- 新增能力时，优先考虑是否可复用已有模块
- 修改工具、权限、会话等核心能力时，尽量补充测试

## 文档贡献

文档 PR 同样非常欢迎，尤其包括：

- README 优化
- CLI 参数说明补充
- 配置示例补充
- MCP / Hook / Skill 使用案例
- 架构设计说明

## Issue 建议

提 Issue 时，建议尽量包含：

- 使用场景
- 复现步骤
- 期望行为
- 实际行为
- 环境信息（系统、Rust 版本、命令行参数等）

## 安全相关问题

如果你发现的是安全问题，建议不要直接公开完整利用细节，可先通过私下渠道联系维护者，再协商披露方式。

## License

提交到本仓库的代码默认遵循项目当前许可证。
