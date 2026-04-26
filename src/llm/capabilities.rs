use std::collections::HashMap;

/// Describes the capabilities and pricing of a model.
#[derive(Debug, Clone)]
pub struct ModelCapabilities {
    pub max_input_tokens: usize,
    pub max_output_tokens: usize,
    pub supports_vision: bool,
    pub supports_tool_use: bool,
    pub supports_extended_thinking: bool,
    pub supports_computer_use: bool,
    /// Cost per million input tokens in USD.
    pub cost_per_million_input: f64,
    /// Cost per million output tokens in USD.
    pub cost_per_million_output: f64,
}

/// Look up capabilities for a known model.
pub fn get_capabilities(model: &str) -> Option<ModelCapabilities> {
    let mut caps = HashMap::new();

    caps.insert(
        "smartcode-opus-4-6",
        ModelCapabilities {
            max_input_tokens: 200_000,
            max_output_tokens: 32_000,
            supports_vision: true,
            supports_tool_use: true,
            supports_extended_thinking: true,
            supports_computer_use: true,
            cost_per_million_input: 15.0,
            cost_per_million_output: 75.0,
        },
    );

    caps.insert(
        "smartcode-sonnet-4-6",
        ModelCapabilities {
            max_input_tokens: 200_000,
            max_output_tokens: 16_000,
            supports_vision: true,
            supports_tool_use: true,
            supports_extended_thinking: true,
            supports_computer_use: true,
            cost_per_million_input: 3.0,
            cost_per_million_output: 15.0,
        },
    );

    caps.insert(
        "smartcode-haiku-4-5",
        ModelCapabilities {
            max_input_tokens: 200_000,
            max_output_tokens: 8_192,
            supports_vision: true,
            supports_tool_use: true,
            supports_extended_thinking: false,
            supports_computer_use: false,
            cost_per_million_input: 0.80,
            cost_per_million_output: 4.0,
        },
    );

    caps.get(model).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opus_capabilities() {
        let caps = get_capabilities("smartcode-opus-4-6").unwrap();
        assert_eq!(caps.max_input_tokens, 200_000);
        assert_eq!(caps.max_output_tokens, 32_000);
        assert!(caps.supports_vision);
        assert!(caps.supports_extended_thinking);
        assert!(caps.supports_computer_use);
    }

    #[test]
    fn test_sonnet_capabilities() {
        let caps = get_capabilities("smartcode-sonnet-4-6").unwrap();
        assert_eq!(caps.max_output_tokens, 16_000);
        assert!(caps.supports_tool_use);
    }

    #[test]
    fn test_haiku_capabilities() {
        let caps = get_capabilities("smartcode-haiku-4-5").unwrap();
        assert_eq!(caps.max_output_tokens, 8_192);
        assert!(!caps.supports_extended_thinking);
        assert!(!caps.supports_computer_use);
    }

    #[test]
    fn test_unknown_model() {
        assert!(get_capabilities("unknown-model").is_none());
    }
}
