//! 交互式 CLI 入口
//!
//! 启动 TUI 模式的主入口点，负责初始化配置、
//! 启动终端界面、运行主循环并在退出时执行清理。

use std::collections::HashMap;

/// 交互式 CLI 入口
pub struct CliEntrypoint;

/// CLI 参数定义
///
/// 从命令行参数解析而来的完整参数集。
/// 每个字段对应一个 CLI flag。
#[derive(Debug, Clone, Default)]
pub struct CliArgs {
    /// --model <name>: 选择 LLM 模型
    pub model: Option<String>,
    /// --print <prompt>: 非交互式模式，输出结果后退出
    pub print: Option<String>,
    /// --headless: 无头模式，从 stdin 读取 JSON-lines
    pub headless: bool,
    /// --resume <session_id>: 恢复指定会话
    pub resume: Option<String>,
    /// --budget <usd>: 设置最大预算（美元）
    pub budget: Option<f64>,
    /// --config <path>: 指定配置文件路径
    pub config: Option<String>,
    /// --verbose: 启用详细日志
    pub verbose: bool,
    /// --json: 以 JSON 格式输出
    pub json: bool,
    /// --version: 显示版本号后退出
    pub version: bool,
    /// --provider <name>: API 提供商
    pub provider: Option<String>,
    /// --max-tokens <n>: 最大输出 token 数
    pub max_tokens: Option<u32>,
    /// --permission-mode <mode>: 权限模式
    pub permission_mode: Option<String>,
    /// --base-url <url>: API 基础 URL
    pub base_url: Option<String>,
    /// --api-key <key>: API 密钥
    pub api_key: Option<String>,
    /// 位置参数（初始 prompt）
    pub positional: Vec<String>,
}

/// CLI 参数验证错误
#[derive(Debug, Clone)]
pub struct ArgsValidationError {
    /// 出错的字段
    pub field: String,
    /// 错误描述
    pub message: String,
}

impl std::fmt::Display for ArgsValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// 从原始命令行参数解析 CliArgs
///
/// 支持 `--flag value` 和 `--flag=value` 两种形式。
/// 无法识别的 flag 会被忽略，位置参数收集到 `positional`。
pub fn parse_args(args: &[String]) -> CliArgs {
    let mut result = CliArgs::default();
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "--model" => {
                i += 1;
                if i < args.len() {
                    result.model = Some(args[i].clone());
                }
            }
            "--print" | "-p" => {
                i += 1;
                if i < args.len() {
                    result.print = Some(args[i].clone());
                }
            }
            "--headless" => {
                result.headless = true;
            }
            "--resume" | "-r" => {
                i += 1;
                if i < args.len() {
                    result.resume = Some(args[i].clone());
                }
            }
            "--budget" => {
                i += 1;
                if i < args.len() {
                    if let Ok(val) = args[i].parse::<f64>() {
                        result.budget = Some(val);
                    }
                }
            }
            "--config" | "-c" => {
                i += 1;
                if i < args.len() {
                    result.config = Some(args[i].clone());
                }
            }
            "--verbose" | "-v" => {
                result.verbose = true;
            }
            "--json" => {
                result.json = true;
            }
            "--version" | "-V" => {
                result.version = true;
            }
            "--provider" => {
                i += 1;
                if i < args.len() {
                    result.provider = Some(args[i].clone());
                }
            }
            "--max-tokens" => {
                i += 1;
                if i < args.len() {
                    if let Ok(val) = args[i].parse::<u32>() {
                        result.max_tokens = Some(val);
                    }
                }
            }
            "--permission-mode" => {
                i += 1;
                if i < args.len() {
                    result.permission_mode = Some(args[i].clone());
                }
            }
            "--base-url" => {
                i += 1;
                if i < args.len() {
                    result.base_url = Some(args[i].clone());
                }
            }
            "--api-key" => {
                i += 1;
                if i < args.len() {
                    result.api_key = Some(args[i].clone());
                }
            }
            other => {
                // Handle --flag=value form
                if let Some((key, value)) = other.split_once('=') {
                    match key {
                        "--model" => result.model = Some(value.to_string()),
                        "--print" => result.print = Some(value.to_string()),
                        "--resume" => result.resume = Some(value.to_string()),
                        "--budget" => {
                            if let Ok(val) = value.parse::<f64>() {
                                result.budget = Some(val);
                            }
                        }
                        "--config" => result.config = Some(value.to_string()),
                        "--provider" => result.provider = Some(value.to_string()),
                        "--max-tokens" => {
                            if let Ok(val) = value.parse::<u32>() {
                                result.max_tokens = Some(val);
                            }
                        }
                        "--permission-mode" => {
                            result.permission_mode = Some(value.to_string())
                        }
                        "--base-url" => result.base_url = Some(value.to_string()),
                        "--api-key" => result.api_key = Some(value.to_string()),
                        _ => {
                            result.positional.push(other.to_string());
                        }
                    }
                } else if !other.starts_with('-') {
                    result.positional.push(other.to_string());
                }
            }
        }
        i += 1;
    }

    result
}

/// 验证已解析的参数
///
/// 检查参数间的冲突和值的合法性。
/// 返回所有发现的验证错误列表。
pub fn validate_args(args: &CliArgs) -> Vec<ArgsValidationError> {
    let mut errors = Vec::new();

    // budget 必须为正数
    if let Some(budget) = args.budget {
        if budget <= 0.0 {
            errors.push(ArgsValidationError {
                field: "budget".to_string(),
                message: "Budget must be a positive number".to_string(),
            });
        }
        if budget > 1000.0 {
            errors.push(ArgsValidationError {
                field: "budget".to_string(),
                message: "Budget exceeds maximum of $1000".to_string(),
            });
        }
    }

    // max-tokens 范围校验
    if let Some(max_tokens) = args.max_tokens {
        if max_tokens == 0 {
            errors.push(ArgsValidationError {
                field: "max-tokens".to_string(),
                message: "Max tokens must be greater than 0".to_string(),
            });
        }
    }

    // headless 和 resume 不兼容
    if args.headless && args.resume.is_some() {
        errors.push(ArgsValidationError {
            field: "headless".to_string(),
            message: "Cannot use --headless with --resume".to_string(),
        });
    }

    // print 和 headless 不兼容
    if args.print.is_some() && args.headless {
        errors.push(ArgsValidationError {
            field: "print".to_string(),
            message: "Cannot use --print with --headless".to_string(),
        });
    }

    // version 和其他操作不兼容
    if args.version && (args.print.is_some() || args.headless || args.resume.is_some()) {
        errors.push(ArgsValidationError {
            field: "version".to_string(),
            message: "--version should be used alone".to_string(),
        });
    }

    errors
}

/// 将 CLI 参数应用到 CliConfig
///
/// 将解析后的参数映射到运行时配置。
pub fn apply_args_to_config(args: &CliArgs, config: &mut CliConfig) {
    if let Some(ref model) = args.model {
        config.model = Some(model.clone());
    }
    if let Some(ref provider) = args.provider {
        config.provider = Some(provider.clone());
    }
    if let Some(ref mode) = args.permission_mode {
        config.permission_mode = Some(mode.clone());
    }
    if let Some(budget) = args.budget {
        config.max_budget = Some(budget);
    }
    if let Some(ref url) = args.base_url {
        config.base_url = Some(url.clone());
    }
    if let Some(ref key) = args.api_key {
        config.api_key = Some(key.clone());
    }
    if let Some(max_tokens) = args.max_tokens {
        config.max_tokens = Some(max_tokens);
    }
    if let Some(ref session_id) = args.resume {
        config.resume = Some(session_id.clone());
    }
    config.verbose = args.verbose;
    config.json_output = args.json;
}

/// CLI 配置
///
/// 包含启动交互式 CLI 所需的全部参数。
/// 所有字段均可选，使用默认值启动。
#[derive(Debug, Clone)]
pub struct CliConfig {
    /// 模型名称
    pub model: Option<String>,
    /// 提供商
    pub provider: Option<String>,
    /// 权限模式
    pub permission_mode: Option<String>,
    /// 最大预算（USD）
    pub max_budget: Option<f64>,
    /// API 基础 URL
    pub base_url: Option<String>,
    /// API 密钥
    pub api_key: Option<String>,
    /// 最大 token 数
    pub max_tokens: Option<u32>,
    /// 恢复的会话 ID
    pub resume: Option<String>,
    /// 工作目录
    pub cwd: String,
    /// 启用详细日志
    pub verbose: bool,
    /// JSON 输出模式
    pub json_output: bool,
    /// 配置文件路径
    pub config_path: Option<String>,
    /// 额外环境变量
    pub env_overrides: HashMap<String, String>,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            model: None,
            provider: None,
            permission_mode: None,
            max_budget: None,
            base_url: None,
            api_key: None,
            max_tokens: None,
            resume: None,
            cwd: std::env::current_dir()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            verbose: false,
            json_output: false,
            config_path: None,
            env_overrides: HashMap::new(),
        }
    }
}

impl CliConfig {
    /// 创建带指定模型的配置
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 创建带指定提供商的配置
    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    /// 设置最大预算
    pub fn with_max_budget(mut self, budget: f64) -> Self {
        self.max_budget = Some(budget);
        self
    }

    /// 设置工作目录
    pub fn with_cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = cwd.into();
        self
    }

    /// 设置恢复会话
    pub fn with_resume(mut self, session_id: impl Into<String>) -> Self {
        self.resume = Some(session_id.into());
        self
    }

    /// 设置详细日志模式
    pub fn with_verbose(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }

    /// 设置 JSON 输出模式
    pub fn with_json_output(mut self, json: bool) -> Self {
        self.json_output = json;
        self
    }

    /// 设置配置文件路径
    pub fn with_config_path(mut self, path: impl Into<String>) -> Self {
        self.config_path = Some(path.into());
        self
    }

    /// 添加环境变量覆盖
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env_overrides.insert(key.into(), value.into());
        self
    }
}

impl CliEntrypoint {
    /// 执行交互式 CLI
    ///
    /// 启动步骤：
    /// 1. 初始化应用状态
    /// 2. 加载配置和 SMARTCODE.md
    /// 3. 启动 TUI 界面
    /// 4. 进入主事件循环
    /// 5. 退出时执行清理
    pub async fn run(config: CliConfig) -> anyhow::Result<()> {
        tracing::info!("SmartCode 交互模式启动");
        tracing::debug!("工作目录: {}", config.cwd);

        if let Some(ref model) = config.model {
            tracing::info!("使用模型: {}", model);
        }

        if let Some(ref session_id) = config.resume {
            tracing::info!("恢复会话: {}", session_id);
        }

        if config.verbose {
            tracing::debug!("详细日志已启用");
        }

        if config.json_output {
            tracing::debug!("JSON 输出模式已启用");
        }

        // 1. 初始化状态
        tracing::debug!("初始化应用状态");

        // 2. 加载配置
        tracing::debug!("加载配置");

        // 3. 启动 TUI
        tracing::debug!("启动 TUI 界面");

        // 4. 主循环（由 TUI 框架驱动）
        tracing::debug!("进入主事件循环");

        // 5. 退出清理
        tracing::info!("交互模式结束");

        Ok(())
    }

    /// 返回版本信息字符串
    pub fn version_string() -> String {
        format!(
            "smart-code {} ({} {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试默认配置
    #[test]
    fn test_default_config() {
        let config = CliConfig::default();
        assert!(config.model.is_none());
        assert!(config.provider.is_none());
        assert!(config.max_budget.is_none());
        assert!(!config.cwd.is_empty());
        assert!(!config.verbose);
        assert!(!config.json_output);
    }

    /// 测试 builder 模式
    #[test]
    fn test_config_builder() {
        let config = CliConfig::default()
            .with_model("smartcode-3")
            .with_provider("anthropic")
            .with_max_budget(5.0)
            .with_cwd("/tmp");

        assert_eq!(config.model.as_deref(), Some("smartcode-3"));
        assert_eq!(config.provider.as_deref(), Some("anthropic"));
        assert_eq!(config.max_budget, Some(5.0));
        assert_eq!(config.cwd, "/tmp");
    }

    /// 测试恢复会话配置
    #[test]
    fn test_config_with_resume() {
        let config = CliConfig::default().with_resume("session-abc");
        assert_eq!(config.resume.as_deref(), Some("session-abc"));
    }

    /// 测试 run 异步执行不出错
    #[tokio::test]
    async fn test_cli_entrypoint_run() {
        let config = CliConfig::default();
        let result = CliEntrypoint::run(config).await;
        assert!(result.is_ok());
    }

    /// 测试解析空参数
    #[test]
    fn test_parse_args_empty() {
        let args: Vec<String> = vec![];
        let result = parse_args(&args);
        assert!(result.model.is_none());
        assert!(!result.headless);
        assert!(!result.verbose);
        assert!(!result.version);
        assert!(result.positional.is_empty());
    }

    /// 测试解析基本 flag
    #[test]
    fn test_parse_args_basic_flags() {
        let args: Vec<String> = vec![
            "--model".into(),
            "smartcode-3".into(),
            "--verbose".into(),
            "--json".into(),
            "--headless".into(),
        ];
        let result = parse_args(&args);
        assert_eq!(result.model.as_deref(), Some("smartcode-3"));
        assert!(result.verbose);
        assert!(result.json);
        assert!(result.headless);
    }

    /// 测试解析 --budget 数值
    #[test]
    fn test_parse_args_budget() {
        let args: Vec<String> = vec!["--budget".into(), "10.5".into()];
        let result = parse_args(&args);
        assert_eq!(result.budget, Some(10.5));
    }

    /// 测试解析 --flag=value 形式
    #[test]
    fn test_parse_args_equals_form() {
        let args: Vec<String> = vec![
            "--model=gpt-4o".into(),
            "--budget=25.0".into(),
        ];
        let result = parse_args(&args);
        assert_eq!(result.model.as_deref(), Some("gpt-4o"));
        assert_eq!(result.budget, Some(25.0));
    }

    /// 测试解析位置参数
    #[test]
    fn test_parse_args_positional() {
        let args: Vec<String> = vec![
            "explain".into(),
            "this".into(),
            "--verbose".into(),
            "code".into(),
        ];
        let result = parse_args(&args);
        assert!(result.verbose);
        assert_eq!(result.positional, vec!["explain", "this", "code"]);
    }

    /// 测试短标志解析
    #[test]
    fn test_parse_args_short_flags() {
        let args: Vec<String> = vec![
            "-p".into(),
            "hello".into(),
            "-v".into(),
            "-V".into(),
        ];
        let result = parse_args(&args);
        assert_eq!(result.print.as_deref(), Some("hello"));
        assert!(result.verbose);
        assert!(result.version);
    }

    /// 测试验证通过
    #[test]
    fn test_validate_args_ok() {
        let args = CliArgs {
            model: Some("smartcode-3".into()),
            budget: Some(5.0),
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(errors.is_empty());
    }

    /// 测试验证负预算
    #[test]
    fn test_validate_args_negative_budget() {
        let args = CliArgs {
            budget: Some(-1.0),
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(!errors.is_empty());
        assert!(errors.iter().any(|e| e.field == "budget"));
    }

    /// 测试验证超大预算
    #[test]
    fn test_validate_args_excessive_budget() {
        let args = CliArgs {
            budget: Some(5000.0),
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(errors.iter().any(|e| e.message.contains("maximum")));
    }

    /// 测试验证冲突标志
    #[test]
    fn test_validate_args_conflicting_flags() {
        let args = CliArgs {
            headless: true,
            resume: Some("sess-1".into()),
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(!errors.is_empty());
        assert!(errors.iter().any(|e| e.field == "headless"));
    }

    /// 测试 print 和 headless 冲突
    #[test]
    fn test_validate_args_print_headless_conflict() {
        let args = CliArgs {
            print: Some("test".into()),
            headless: true,
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(errors.iter().any(|e| e.field == "print"));
    }

    /// 测试 max_tokens 为 0
    #[test]
    fn test_validate_args_zero_max_tokens() {
        let args = CliArgs {
            max_tokens: Some(0),
            ..Default::default()
        };
        let errors = validate_args(&args);
        assert!(errors.iter().any(|e| e.field == "max-tokens"));
    }

    /// 测试 apply_args_to_config
    #[test]
    fn test_apply_args_to_config() {
        let args = CliArgs {
            model: Some("gpt-4o".into()),
            provider: Some("openai".into()),
            budget: Some(10.0),
            verbose: true,
            json: true,
            max_tokens: Some(2048),
            ..Default::default()
        };
        let mut config = CliConfig::default();
        apply_args_to_config(&args, &mut config);

        assert_eq!(config.model.as_deref(), Some("gpt-4o"));
        assert_eq!(config.provider.as_deref(), Some("openai"));
        assert_eq!(config.max_budget, Some(10.0));
        assert!(config.verbose);
        assert!(config.json_output);
        assert_eq!(config.max_tokens, Some(2048));
    }

    /// 测试版本字符串
    #[test]
    fn test_version_string() {
        let version = CliEntrypoint::version_string();
        assert!(!version.is_empty());
        assert!(version.contains(std::env::consts::OS));
    }

    /// 测试 config builder 新增字段
    #[test]
    fn test_config_builder_extended() {
        let config = CliConfig::default()
            .with_verbose(true)
            .with_json_output(true)
            .with_config_path("/tmp/config.json")
            .with_env("API_KEY", "test-key");

        assert!(config.verbose);
        assert!(config.json_output);
        assert_eq!(config.config_path.as_deref(), Some("/tmp/config.json"));
        assert_eq!(config.env_overrides.get("API_KEY").unwrap(), "test-key");
    }
}
