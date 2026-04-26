use crate::llm::types::Usage;

/// Global session state shared across the agent loop.
#[derive(Debug, Clone)]
pub struct SessionState {
    pub session_id: String,
    pub total_usage: Usage,
    pub total_cost_usd: f64,
    pub turn_count: u32,
    pub is_headless: bool,
}

impl SessionState {
    pub fn new(session_id: String) -> Self {
        Self {
            session_id,
            total_usage: Usage {
                input_tokens: 0,
                output_tokens: 0,
                cache_creation_input_tokens: 0,
                cache_read_input_tokens: 0,
            },
            total_cost_usd: 0.0,
            turn_count: 0,
            is_headless: false,
        }
    }
}
