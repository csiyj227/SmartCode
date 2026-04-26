use async_trait::async_trait;
use tokio_stream::Stream;
use std::pin::Pin;

use super::types::*;

/// Core LLM provider abstraction.
/// Implementations handle API communication for different backends
/// (SmartCode Compatible, OpenAI, local models, etc.)
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Send a completion request and get a full response.
    async fn complete(&self, request: CompletionRequest) -> anyhow::Result<CompletionResponse>;

    /// Send a completion request and get a streaming response.
    async fn stream(
        &self,
        request: CompletionRequest,
    ) -> anyhow::Result<Pin<Box<dyn Stream<Item = anyhow::Result<StreamEvent>> + Send>>>;

    /// Provider name for logging/config purposes.
    fn name(&self) -> &str;

    /// List available models for this provider.
    fn available_models(&self) -> Vec<String>;

    /// Default model for this provider.
    fn default_model(&self) -> &str;
}
