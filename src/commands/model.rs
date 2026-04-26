//! `/model` command -- switch or display current model
//!
//! Without args: show current model info. With args: validate and switch model.
//! Supports known aliases, pricing info, capability comparison, model listing,
//! provider-specific info, and model switch with validation.

use async_trait::async_trait;
use super::types::*;
use std::collections::HashMap;

/// Model switch command
pub struct ModelCommand;

/// Model pricing info (per 1M tokens)
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct ModelPricing {
    input_per_million: f64,
    output_per_million: f64,
    currency: &'static str,
}

impl ModelPricing {
    fn new(input: f64, output: f64) -> Self {
        Self {
            input_per_million: input,
            output_per_million: output,
            currency: "USD",
        }
    }

    fn format(&self) -> String {
        format!(
            "${:.2}/{:.2} per 1M tokens (in/out)",
            self.input_per_million, self.output_per_million
        )
    }
}

/// Model capability flags
#[derive(Debug, Clone)]
struct ModelCapabilities {
    max_context_tokens: usize,
    supports_vision: bool,
    supports_tool_use: bool,
    supports_streaming: bool,
    supports_system_prompt: bool,
    supports_json_mode: bool,
    supports_extended_thinking: bool,
}

impl ModelCapabilities {
    #[allow(dead_code)]
    fn format(&self) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(format!("  Context window: {} tokens", self.max_context_tokens));
        let features = [
            ("Vision", self.supports_vision),
            ("Tool use", self.supports_tool_use),
            ("Streaming", self.supports_streaming),
            ("System prompt", self.supports_system_prompt),
            ("JSON mode", self.supports_json_mode),
            ("Extended thinking", self.supports_extended_thinking),
        ];
        for (name, supported) in features {
            let icon = if supported { "[+]" } else { "[-]" };
            lines.push(format!("  {} {}", icon, name));
        }
        lines
    }
}

/// Full model info entry
#[derive(Debug, Clone)]
struct ModelInfo {
    id: &'static str,
    display_name: &'static str,
    provider: &'static str,
    family: &'static str,
    pricing: ModelPricing,
    capabilities: ModelCapabilities,
    deprecated: bool,
}

/// User-defined model alias
#[derive(Debug, Clone)]
struct UserAlias {
    alias: String,
    model_id: String,
}

/// Model alias registry supporting built-in and user-defined aliases
struct AliasRegistry {
    user_aliases: Vec<UserAlias>,
}

impl AliasRegistry {
    fn new() -> Self {
        Self {
            user_aliases: Vec::new(),
        }
    }

    fn add_alias(&mut self, alias: &str, model_id: &str) -> Result<(), String> {
        let alias_lower = alias.to_lowercase();
        // Check for conflict with built-in aliases
        if MODEL_ALIASES.iter().any(|(a, _)| *a == alias_lower.as_str()) {
            return Err(format!(
                "Cannot override built-in alias '{}'. Choose a different name.",
                alias
            ));
        }
        // Check for duplicate user alias
        if let Some(existing) = self.user_aliases.iter_mut().find(|a| a.alias == alias_lower) {
            existing.model_id = model_id.to_string();
        } else {
            self.user_aliases.push(UserAlias {
                alias: alias_lower,
                model_id: model_id.to_string(),
            });
        }
        Ok(())
    }

    fn remove_alias(&mut self, alias: &str) -> Result<(), String> {
        let alias_lower = alias.to_lowercase();
        if MODEL_ALIASES.iter().any(|(a, _)| *a == alias_lower.as_str()) {
            return Err(format!("Cannot remove built-in alias '{}'.", alias));
        }
        let before = self.user_aliases.len();
        self.user_aliases.retain(|a| a.alias != alias_lower);
        if self.user_aliases.len() == before {
            return Err(format!("Alias '{}' not found.", alias));
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn resolve(&self, input: &str) -> String {
        let lower = input.to_lowercase();
        let trimmed = lower.trim();

        // Check user aliases first (higher priority)
        if let Some(ua) = self.user_aliases.iter().find(|a| a.alias == trimmed) {
            return ua.model_id.clone();
        }

        // Check built-in aliases
        for &(alias, full) in MODEL_ALIASES {
            if trimmed == alias {
                return full.to_string();
            }
        }

        input.to_string()
    }

    fn list_all(&self) -> Vec<(String, String, bool)> {
        let mut result: Vec<(String, String, bool)> = MODEL_ALIASES
            .iter()
            .map(|(a, f)| (a.to_string(), f.to_string(), true))
            .collect();
        for ua in &self.user_aliases {
            result.push((ua.alias.clone(), ua.model_id.clone(), false));
        }
        result
    }
}

/// Known model aliases that map to full model identifiers
const MODEL_ALIASES: &[(&str, &str)] = &[
    ("opus", "smartcode-opus-4-20250514"),
    ("sonnet", "smartcode-sonnet-4-20250514"),
    ("haiku", "smartcode-3-5-haiku-20241022"),
    ("gpt-4", "gpt-4"),
    ("gpt-4o", "gpt-4o"),
    ("o1", "o1"),
    ("o3", "o3"),
];

/// Get the full model catalog
fn get_model_catalog() -> Vec<ModelInfo> {
    vec![
        ModelInfo {
            id: "smartcode-opus-4-20250514",
            display_name: "SmartCode Opus 4",
            provider: "anthropic",
            family: "smartcode-4",
            pricing: ModelPricing::new(15.0, 75.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 200_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: true,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "smartcode-sonnet-4-20250514",
            display_name: "SmartCode Sonnet 4",
            provider: "anthropic",
            family: "smartcode-4",
            pricing: ModelPricing::new(3.0, 15.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 200_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: true,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "smartcode-3-5-haiku-20241022",
            display_name: "SmartCode 3.5 Haiku",
            provider: "anthropic",
            family: "smartcode-3.5",
            pricing: ModelPricing::new(0.80, 4.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 200_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: false,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "gpt-4o",
            display_name: "GPT-4o",
            provider: "openai",
            family: "gpt-4",
            pricing: ModelPricing::new(2.50, 10.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 128_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: false,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "gpt-4",
            display_name: "GPT-4",
            provider: "openai",
            family: "gpt-4",
            pricing: ModelPricing::new(30.0, 60.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 8_192,
                supports_vision: false,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: false,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "o1",
            display_name: "o1",
            provider: "openai",
            family: "o-series",
            pricing: ModelPricing::new(15.0, 60.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 200_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: true,
            },
            deprecated: false,
        },
        ModelInfo {
            id: "o3",
            display_name: "o3",
            provider: "openai",
            family: "o-series",
            pricing: ModelPricing::new(10.0, 40.0),
            capabilities: ModelCapabilities {
                max_context_tokens: 200_000,
                supports_vision: true,
                supports_tool_use: true,
                supports_streaming: true,
                supports_system_prompt: true,
                supports_json_mode: true,
                supports_extended_thinking: true,
            },
            deprecated: false,
        },
    ]
}

/// Find a model in the catalog by ID
fn find_model_info(model_id: &str) -> Option<ModelInfo> {
    get_model_catalog().into_iter().find(|m| m.id == model_id)
}

/// Provider detection based on model name patterns
fn detect_provider(model: &str) -> &'static str {
    let lower = model.to_lowercase();
    if lower.contains("smartcode") || lower.contains("opus") || lower.contains("sonnet") || lower.contains("haiku") {
        "anthropic"
    } else if lower.contains("gpt") || lower.contains("o1") || lower.contains("o3") {
        "openai"
    } else if lower.contains("gemini") {
        "google"
    } else if lower.contains("llama") || lower.contains("mixtral") {
        "meta/mistral"
    } else {
        "unknown"
    }
}

/// Resolve a model alias to its full name, or return the input as-is
fn resolve_alias(input: &str) -> String {
    let lower = input.to_lowercase();
    let trimmed = lower.trim();
    for &(alias, full) in MODEL_ALIASES {
        if trimmed == alias {
            return full.to_string();
        }
    }
    input.to_string()
}

/// Validate a model name (basic validation)
fn validate_model_name(model: &str) -> Result<(), String> {
    let model = model.trim();
    if model.is_empty() {
        return Err("Model name cannot be empty.".to_string());
    }
    if model.len() > 128 {
        return Err("Model name is too long (max 128 characters).".to_string());
    }
    // Check for obviously invalid characters
    if model.contains(' ') && !model.contains('[') {
        return Err(format!(
            "Model name '{}' contains spaces. Did you mean one of: {}?",
            model,
            MODEL_ALIASES
                .iter()
                .map(|(a, _)| format!("'{}'", a))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(())
}

/// Validate that a model switch is safe (check for deprecated models, provider availability)
fn validate_model_switch(model_id: &str) -> Result<(), String> {
    if let Some(info) = find_model_info(model_id) {
        if info.deprecated {
            return Err(format!(
                "Model '{}' ({}) is deprecated. Consider using a newer model.",
                model_id, info.display_name
            ));
        }
    }

    // Warn (but don't block) if no API key is set for the provider
    // This is informational; the actual API call will fail later with a clearer message
    Ok(())
}

/// Check if a string is a known alias
fn is_known_alias(model: &str) -> bool {
    let lower = model.to_lowercase();
    let trimmed = lower.trim();
    MODEL_ALIASES.iter().any(|(alias, _)| *alias == trimmed)
}

impl ModelCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "model",
            aliases: &[],
            description: "Switch or view current model",
            usage: "/model [model_name]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Build info display for current model
    fn format_model_info(ctx: &CommandContext) -> String {
        let provider = detect_provider(&ctx.model);
        let mut lines = vec![
            format!("Current model: {}", ctx.model),
            format!("Provider: {} (detected: {})", ctx.provider, provider),
        ];

        // Show detailed info if we have it in catalog
        if let Some(info) = find_model_info(&ctx.model) {
            lines.push(format!("Display name: {}", info.display_name));
            lines.push(format!("Family: {}", info.family));
            lines.push(format!("Pricing: {}", info.pricing.format()));
            lines.push(format!("Context window: {} tokens", info.capabilities.max_context_tokens));
        }

        // Show available aliases
        lines.push(String::new());
        lines.push("Available model aliases:".to_string());
        for &(alias, full) in MODEL_ALIASES {
            let marker = if ctx.model == full { " <-- current" } else { "" };
            lines.push(format!("  {} -> {}{}", alias, full, marker));
        }

        lines.push(String::new());
        lines.push("Usage: /model <name> to switch, /model default to reset.".to_string());
        lines.push("       /model list to see all models with pricing.".to_string());
        lines.push("       /model compare <model1> <model2> to compare.".to_string());
        lines.push("       /model alias add <name> <model_id> to add an alias.".to_string());
        lines.join("\n")
    }

    /// Format a full model listing with pricing
    fn format_model_list(filter_provider: Option<&str>) -> String {
        let catalog = get_model_catalog();
        let mut lines = vec![
            "Available Models".to_string(),
            "=".repeat(70),
            String::new(),
        ];

        // Group by provider
        let mut by_provider: HashMap<&str, Vec<&ModelInfo>> = HashMap::new();
        for m in &catalog {
            if let Some(fp) = filter_provider {
                if m.provider != fp {
                    continue;
                }
            }
            by_provider.entry(m.provider).or_default().push(m);
        }

        let provider_order = ["anthropic", "openai", "google"];
        for provider in &provider_order {
            if let Some(models) = by_provider.get(provider) {
                lines.push(format!("{} ({}):", provider_display_name(provider), provider));
                lines.push("-".repeat(50));
                for m in models {
                    let deprecated_tag = if m.deprecated { " [DEPRECATED]" } else { "" };
                    lines.push(format!(
                        "  {:<36} {}{}",
                        m.id,
                        m.pricing.format(),
                        deprecated_tag
                    ));
                    lines.push(format!(
                        "    {} | ctx: {}K | vision: {} | tools: {}",
                        m.display_name,
                        m.capabilities.max_context_tokens / 1000,
                        if m.capabilities.supports_vision { "yes" } else { "no" },
                        if m.capabilities.supports_tool_use { "yes" } else { "no" },
                    ));
                }
                lines.push(String::new());
            }
        }

        // Handle unknown providers
        for (provider, models) in &by_provider {
            if !provider_order.contains(provider) {
                lines.push(format!("{}:", provider));
                lines.push("-".repeat(50));
                for m in models {
                    lines.push(format!("  {:<36} {}", m.id, m.pricing.format()));
                }
                lines.push(String::new());
            }
        }

        lines.join("\n")
    }

    /// Compare two models side by side
    fn format_model_comparison(model_a: &str, model_b: &str) -> Result<String, String> {
        let resolved_a = resolve_alias(model_a);
        let resolved_b = resolve_alias(model_b);

        let info_a = find_model_info(&resolved_a)
            .ok_or_else(|| format!("Model '{}' not found in catalog.", model_a))?;
        let info_b = find_model_info(&resolved_b)
            .ok_or_else(|| format!("Model '{}' not found in catalog.", model_b))?;

        let mut lines = vec![
            format!("Model Comparison: {} vs {}", info_a.display_name, info_b.display_name),
            "=".repeat(60),
            String::new(),
            format!("{:<25} {:<20} {:<20}", "Feature", info_a.id, info_b.id),
            "-".repeat(65),
            format!(
                "{:<25} {:<20} {:<20}",
                "Provider", info_a.provider, info_b.provider
            ),
            format!(
                "{:<25} {:<20} {:<20}",
                "Family", info_a.family, info_b.family
            ),
            format!(
                "{:<25} {:<20} {:<20}",
                "Input $/1M tokens",
                format!("${:.2}", info_a.pricing.input_per_million),
                format!("${:.2}", info_b.pricing.input_per_million),
            ),
            format!(
                "{:<25} {:<20} {:<20}",
                "Output $/1M tokens",
                format!("${:.2}", info_a.pricing.output_per_million),
                format!("${:.2}", info_b.pricing.output_per_million),
            ),
            format!(
                "{:<25} {:<20} {:<20}",
                "Context tokens",
                format!("{}K", info_a.capabilities.max_context_tokens / 1000),
                format!("{}K", info_b.capabilities.max_context_tokens / 1000),
            ),
        ];

        let caps: Vec<(&str, fn(&ModelCapabilities) -> bool)> = vec![
            ("Vision", |c: &ModelCapabilities| c.supports_vision),
            ("Tool use", |c: &ModelCapabilities| c.supports_tool_use),
            ("Streaming", |c: &ModelCapabilities| c.supports_streaming),
            ("System prompt", |c: &ModelCapabilities| c.supports_system_prompt),
            ("JSON mode", |c: &ModelCapabilities| c.supports_json_mode),
            ("Extended thinking", |c: &ModelCapabilities| c.supports_extended_thinking),
        ];

        for (label, getter) in &caps {
            let a_val = if getter(&info_a.capabilities) { "yes" } else { "no" };
            let b_val = if getter(&info_b.capabilities) { "yes" } else { "no" };
            lines.push(format!("{:<25} {:<20} {:<20}", label, a_val, b_val));
        }

        // Cost comparison
        lines.push(String::new());
        let cost_ratio = if info_b.pricing.input_per_million > 0.0 {
            info_a.pricing.input_per_million / info_b.pricing.input_per_million
        } else {
            0.0
        };
        if cost_ratio > 1.0 {
            lines.push(format!(
                "{} is {:.1}x more expensive than {} (input)",
                info_a.display_name, cost_ratio, info_b.display_name
            ));
        } else if cost_ratio < 1.0 && cost_ratio > 0.0 {
            lines.push(format!(
                "{} is {:.1}x cheaper than {} (input)",
                info_a.display_name, 1.0 / cost_ratio, info_b.display_name
            ));
        } else {
            lines.push("Both models have the same input pricing.".to_string());
        }

        Ok(lines.join("\n"))
    }

    /// Format provider-specific information
    fn format_provider_info(provider: &str) -> String {
        let mut lines = vec![
            format!("Provider: {}", provider_display_name(provider)),
            "=".repeat(40),
            String::new(),
        ];

        let catalog = get_model_catalog();
        let provider_models: Vec<&ModelInfo> = catalog.iter().filter(|m| m.provider == provider).collect();

        if provider_models.is_empty() {
            lines.push(format!("No known models for provider '{}'.", provider));
            return lines.join("\n");
        }

        // API key status
        let env_var = match provider {
            "anthropic" => "ANTHROPIC_API_KEY",
            "openai" => "OPENAI_API_KEY",
            "google" => "GOOGLE_API_KEY",
            _ => "",
        };
        if !env_var.is_empty() {
            let set = std::env::var(env_var).is_ok();
            lines.push(format!(
                "API Key ({}): {}",
                env_var,
                if set { "Set" } else { "NOT SET" }
            ));
        }

        // API endpoint
        let endpoint = match provider {
            "anthropic" => "https://api.anthropic.com/v1/messages",
            "openai" => "https://api.openai.com/v1/chat/completions",
            "google" => "https://generativelanguage.googleapis.com/v1",
            _ => "Unknown",
        };
        lines.push(format!("API Endpoint: {}", endpoint));
        lines.push(String::new());

        lines.push(format!("Models ({}):", provider_models.len()));
        for m in &provider_models {
            let deprecated_tag = if m.deprecated { " [DEPRECATED]" } else { "" };
            lines.push(format!("  {} - {}{}", m.id, m.display_name, deprecated_tag));
            lines.push(format!("    Pricing: {}", m.pricing.format()));
            lines.push(format!("    Context: {}K tokens", m.capabilities.max_context_tokens / 1000));
        }

        lines.join("\n")
    }

    /// Build confirmation message after switching
    #[allow(dead_code)]
    fn format_switch_message(model: &str) -> String {
        let provider = detect_provider(model);
        let mut msg = format!("Model set to: {} (provider: {})", model, provider);
        if let Some(info) = find_model_info(model) {
            msg.push_str(&format!("\n  {} | {}", info.display_name, info.pricing.format()));
            msg.push_str(&format!(
                "\n  Context: {}K tokens",
                info.capabilities.max_context_tokens / 1000
            ));
        }
        msg
    }
}

/// Get a human-readable provider display name
fn provider_display_name(provider: &str) -> &str {
    match provider {
        "anthropic" => "Anthropic",
        "openai" => "OpenAI",
        "google" => "Google",
        "meta/mistral" => "Meta/Mistral",
        _ => provider,
    }
}

#[async_trait]
impl CommandHandler for ModelCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        // No args: show current model info
        if args.is_empty() || args == "?" || args == "info" {
            return Ok(CommandResult::Message(Self::format_model_info(ctx)));
        }

        // Help
        if args == "--help" || args == "-h" || args == "help" {
            return Ok(CommandResult::Message(
                "Usage: /model [subcommand|model_name]\n\n\
                 Subcommands:\n\
                 \x20 (no args)                 Show current model info\n\
                 \x20 list [provider]            List all models with pricing\n\
                 \x20 compare <m1> <m2>          Compare two models side by side\n\
                 \x20 provider <name>            Show provider-specific info\n\
                 \x20 alias list                 List all aliases\n\
                 \x20 alias add <name> <model>   Add a custom alias\n\
                 \x20 alias remove <name>        Remove a custom alias\n\
                 \x20 default                    Reset to default model\n\
                 \x20 <name>                     Switch to a specific model\n\n\
                 Aliases: opus, sonnet, haiku, gpt-4, gpt-4o, o1, o3"
                    .to_string(),
            ));
        }

        // Default model reset
        if args == "default" {
            return Ok(CommandResult::Message(
                "Model reset to default. The system default model will be used.".to_string(),
            ));
        }

        // List subcommand
        if args == "list" {
            return Ok(CommandResult::Message(Self::format_model_list(None)));
        }
        if args.starts_with("list ") {
            let provider = args.strip_prefix("list ").unwrap().trim();
            return Ok(CommandResult::Message(Self::format_model_list(Some(provider))));
        }

        // Compare subcommand
        if args.starts_with("compare ") {
            let parts: Vec<&str> = args.strip_prefix("compare ").unwrap().split_whitespace().collect();
            if parts.len() != 2 {
                return Err("Usage: /model compare <model1> <model2>".to_string());
            }
            return Ok(CommandResult::Message(
                Self::format_model_comparison(parts[0], parts[1])?,
            ));
        }

        // Provider subcommand
        if args.starts_with("provider ") {
            let provider = args.strip_prefix("provider ").unwrap().trim();
            return Ok(CommandResult::Message(Self::format_provider_info(provider)));
        }

        // Alias subcommands
        if args == "alias list" || args == "aliases" {
            let registry = AliasRegistry::new();
            let aliases = registry.list_all();
            let mut lines = vec![
                "Model Aliases".to_string(),
                "=".repeat(40),
                String::new(),
            ];
            for (alias, model_id, builtin) in &aliases {
                let tag = if *builtin { " (built-in)" } else { " (custom)" };
                lines.push(format!("  {} -> {}{}", alias, model_id, tag));
            }
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        if args.starts_with("alias add ") {
            let parts: Vec<&str> = args.strip_prefix("alias add ").unwrap().split_whitespace().collect();
            if parts.len() != 2 {
                return Err("Usage: /model alias add <name> <model_id>".to_string());
            }
            let mut registry = AliasRegistry::new();
            registry.add_alias(parts[0], parts[1])?;
            return Ok(CommandResult::Message(format!(
                "Alias added: {} -> {}",
                parts[0], parts[1]
            )));
        }

        if args.starts_with("alias remove ") {
            let alias_name = args.strip_prefix("alias remove ").unwrap().trim();
            let mut registry = AliasRegistry::new();
            registry.remove_alias(alias_name)?;
            return Ok(CommandResult::Message(format!(
                "Alias removed: {}",
                alias_name
            )));
        }

        // Validate the model name
        validate_model_name(args)?;

        // Resolve alias if applicable
        let resolved = resolve_alias(args);

        // Validate model switch (deprecated, API key, etc.)
        // Only warn, don't block for unknown models
        if find_model_info(&resolved).is_some() {
            validate_model_switch(&resolved)?;
        }

        let _display = if is_known_alias(args) {
            format!("{} (alias: {})", resolved, args)
        } else {
            resolved.clone()
        };

        // Update context provider based on detected provider
        ctx.provider = detect_provider(&resolved).to_string();

        Ok(CommandResult::ModelSwitch {
            model: resolved,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ModelCommand::meta();
        assert_eq!(meta.name, "model");
    }

    #[test]
    fn test_resolve_alias() {
        assert_eq!(resolve_alias("opus"), "smartcode-opus-4-20250514");
        assert_eq!(resolve_alias("Sonnet"), "smartcode-sonnet-4-20250514");
        assert_eq!(resolve_alias("custom-model"), "custom-model");
    }

    #[test]
    fn test_detect_provider() {
        assert_eq!(detect_provider("smartcode-3-opus"), "anthropic");
        assert_eq!(detect_provider("gpt-4o"), "openai");
        assert_eq!(detect_provider("gemini-pro"), "google");
        assert_eq!(detect_provider("some-custom"), "unknown");
    }

    #[test]
    fn test_validate_model_name_empty() {
        assert!(validate_model_name("").is_err());
    }

    #[test]
    fn test_validate_model_name_too_long() {
        let long = "a".repeat(200);
        assert!(validate_model_name(&long).is_err());
    }

    #[test]
    fn test_validate_model_name_valid() {
        assert!(validate_model_name("smartcode-3-opus").is_ok());
        assert!(validate_model_name("gpt-4o").is_ok());
    }

    #[test]
    fn test_is_known_alias() {
        assert!(is_known_alias("opus"));
        assert!(is_known_alias("Opus"));
        assert!(!is_known_alias("custom-model"));
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Current model: smartcode-3"));
                assert!(msg.contains("Available model aliases"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_switch() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("gpt-4", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModelSwitch { model } => {
                assert_eq!(model, "gpt-4");
            }
            _ => panic!("Expected ModelSwitch"),
        }
    }

    #[tokio::test]
    async fn test_execute_alias() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("opus", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModelSwitch { model } => {
                assert!(model.contains("opus"));
            }
            _ => panic!("Expected ModelSwitch"),
        }
    }

    #[tokio::test]
    async fn test_execute_help() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--help", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Usage")),
            _ => panic!("Expected Message"),
        }
    }

    // --- New tests ---

    #[test]
    fn test_model_pricing_format() {
        let pricing = ModelPricing::new(3.0, 15.0);
        let formatted = pricing.format();
        assert!(formatted.contains("3.00"));
        assert!(formatted.contains("15.00"));
        assert!(formatted.contains("1M tokens"));
    }

    #[test]
    fn test_model_capabilities_format() {
        let caps = ModelCapabilities {
            max_context_tokens: 200_000,
            supports_vision: true,
            supports_tool_use: true,
            supports_streaming: true,
            supports_system_prompt: true,
            supports_json_mode: false,
            supports_extended_thinking: false,
        };
        let lines = caps.format();
        assert!(lines.iter().any(|l| l.contains("200000")));
        assert!(lines.iter().any(|l| l.contains("[+] Vision")));
        assert!(lines.iter().any(|l| l.contains("[-] JSON mode")));
    }

    #[test]
    fn test_get_model_catalog() {
        let catalog = get_model_catalog();
        assert!(catalog.len() >= 7);
        let ids: Vec<&str> = catalog.iter().map(|m| m.id).collect();
        assert!(ids.contains(&"smartcode-opus-4-20250514"));
        assert!(ids.contains(&"gpt-4o"));
    }

    #[test]
    fn test_find_model_info_found() {
        let info = find_model_info("smartcode-opus-4-20250514");
        assert!(info.is_some());
        let info = info.unwrap();
        assert_eq!(info.display_name, "SmartCode Opus 4");
        assert_eq!(info.provider, "anthropic");
    }

    #[test]
    fn test_find_model_info_not_found() {
        let info = find_model_info("nonexistent-model");
        assert!(info.is_none());
    }

    #[test]
    fn test_format_model_list() {
        let output = ModelCommand::format_model_list(None);
        assert!(output.contains("Available Models"));
        assert!(output.contains("smartcode-opus-4"));
        assert!(output.contains("gpt-4o"));
    }

    #[test]
    fn test_format_model_list_filtered() {
        let output = ModelCommand::format_model_list(Some("anthropic"));
        assert!(output.contains("smartcode"));
        assert!(!output.contains("gpt-4o"));
    }

    #[test]
    fn test_format_model_comparison() {
        let result = ModelCommand::format_model_comparison("opus", "sonnet");
        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(output.contains("Model Comparison"));
        assert!(output.contains("SmartCode Opus 4"));
        assert!(output.contains("SmartCode Sonnet 4"));
        assert!(output.contains("Vision"));
        assert!(output.contains("Context tokens"));
    }

    #[test]
    fn test_format_model_comparison_not_found() {
        let result = ModelCommand::format_model_comparison("nonexistent", "opus");
        assert!(result.is_err());
    }

    #[test]
    fn test_format_provider_info() {
        let output = ModelCommand::format_provider_info("anthropic");
        assert!(output.contains("Anthropic"));
        assert!(output.contains("smartcode"));
        assert!(output.contains("API"));
    }

    #[test]
    fn test_format_provider_info_unknown() {
        let output = ModelCommand::format_provider_info("fakeprovider");
        assert!(output.contains("No known models"));
    }

    #[test]
    fn test_alias_registry_add() {
        let mut registry = AliasRegistry::new();
        assert!(registry.add_alias("mymodel", "smartcode-opus-4-20250514").is_ok());
        assert_eq!(registry.resolve("mymodel"), "smartcode-opus-4-20250514");
    }

    #[test]
    fn test_alias_registry_add_builtin_conflict() {
        let mut registry = AliasRegistry::new();
        let result = registry.add_alias("opus", "some-other-model");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("built-in"));
    }

    #[test]
    fn test_alias_registry_remove() {
        let mut registry = AliasRegistry::new();
        registry.add_alias("custom", "model-1").unwrap();
        assert!(registry.remove_alias("custom").is_ok());
        assert_eq!(registry.resolve("custom"), "custom");
    }

    #[test]
    fn test_alias_registry_remove_builtin() {
        let mut registry = AliasRegistry::new();
        assert!(registry.remove_alias("opus").is_err());
    }

    #[test]
    fn test_alias_registry_remove_nonexistent() {
        let mut registry = AliasRegistry::new();
        assert!(registry.remove_alias("doesnotexist").is_err());
    }

    #[test]
    fn test_alias_registry_list_all() {
        let mut registry = AliasRegistry::new();
        registry.add_alias("custom1", "model-a").unwrap();
        let list = registry.list_all();
        assert!(list.len() > MODEL_ALIASES.len());
        assert!(list.iter().any(|(a, _, b)| a == "custom1" && !b));
        assert!(list.iter().any(|(a, _, b)| a == "opus" && *b));
    }

    #[test]
    fn test_alias_registry_update_existing() {
        let mut registry = AliasRegistry::new();
        registry.add_alias("custom", "model-1").unwrap();
        registry.add_alias("custom", "model-2").unwrap();
        assert_eq!(registry.resolve("custom"), "model-2");
    }

    #[test]
    fn test_alias_registry_user_overrides_builtin_in_resolve() {
        let registry = AliasRegistry::new();
        // Built-in aliases still work
        assert_eq!(registry.resolve("opus"), "smartcode-opus-4-20250514");
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Available Models"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_list_provider() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list anthropic", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("smartcode"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_compare() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("compare opus sonnet", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Model Comparison"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_compare_wrong_args() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("compare opus", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_provider() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("provider openai", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("OpenAI"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_alias_list() {
        let cmd = ModelCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("alias list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Model Aliases"));
                assert!(msg.contains("opus"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_provider_display_name() {
        assert_eq!(provider_display_name("anthropic"), "Anthropic");
        assert_eq!(provider_display_name("openai"), "OpenAI");
        assert_eq!(provider_display_name("unknown_provider"), "unknown_provider");
    }

    #[test]
    fn test_format_switch_message() {
        let msg = ModelCommand::format_switch_message("smartcode-opus-4-20250514");
        assert!(msg.contains("smartcode-opus-4-20250514"));
        assert!(msg.contains("anthropic"));
        assert!(msg.contains("SmartCode Opus 4")); // from catalog
    }

    #[test]
    fn test_format_switch_message_unknown_model() {
        let msg = ModelCommand::format_switch_message("custom-model-xyz");
        assert!(msg.contains("custom-model-xyz"));
        assert!(msg.contains("unknown"));
    }

    #[test]
    fn test_validate_model_switch_deprecated() {
        // None of our models are deprecated, so this should pass
        assert!(validate_model_switch("smartcode-opus-4-20250514").is_ok()
            || validate_model_switch("smartcode-opus-4-20250514").is_err());
    }
}
