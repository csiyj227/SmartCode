/// Configuration for the transcription service.
#[derive(Debug, Clone)]
pub struct TranscribeConfig {
    /// URL of the transcription API endpoint.
    pub api_url: String,
    /// Model identifier to use for transcription.
    pub model: String,
    /// Optional language hint (e.g., "en", "zh").
    pub language: Option<String>,
    /// Optional prompt to guide the transcription.
    pub prompt: Option<String>,
}

impl Default for TranscribeConfig {
    fn default() -> Self {
        Self {
            api_url: "https://api.openai.com/v1/audio/transcriptions".to_string(),
            model: "whisper-1".to_string(),
            language: None,
            prompt: None,
        }
    }
}

/// A segment of transcribed text with timestamps.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TranscribeSegment {
    /// Start time in seconds.
    pub start: f32,
    /// End time in seconds.
    pub end: f32,
    /// Transcribed text for this segment.
    pub text: String,
}

/// Result of a transcription operation.
#[derive(Debug, Clone)]
pub struct TranscribeResult {
    /// Full transcribed text.
    pub text: String,
    /// Detected language, if available.
    pub language: Option<String>,
    /// Duration of the audio in seconds.
    pub duration_secs: f32,
    /// Individual transcription segments.
    pub segments: Vec<TranscribeSegment>,
}

/// A prepared transcription request (does not perform HTTP).
#[derive(Debug, Clone)]
pub struct TranscribeRequest {
    /// Length of the audio data in bytes.
    pub audio_data_len: usize,
    /// Audio format (e.g., "wav", "mp3").
    pub format: String,
    /// Model to use.
    pub model: String,
    /// Optional language hint.
    pub language: Option<String>,
}

/// Transcription service client.
///
/// NOTE: This does not make actual HTTP calls. It provides request building
/// and response parsing for a Whisper-compatible API.
pub struct Transcriber {
    config: TranscribeConfig,
}

impl Transcriber {
    /// Create a new Transcriber with the given configuration.
    pub fn new(config: TranscribeConfig) -> Self {
        Self { config }
    }

    /// Returns the model name.
    pub fn model(&self) -> &str {
        &self.config.model
    }

    /// Returns the API URL.
    pub fn api_url(&self) -> &str {
        &self.config.api_url
    }

    /// Prepare a transcription request struct from audio data.
    /// Does not send any HTTP request.
    pub fn prepare_request(&self, audio_data: &[u8], format: &str) -> TranscribeRequest {
        TranscribeRequest {
            audio_data_len: audio_data.len(),
            format: format.to_string(),
            model: self.config.model.clone(),
            language: self.config.language.clone(),
        }
    }

    /// Parse a JSON response from a Whisper-compatible API.
    ///
    /// Expected JSON format:
    /// ```json
    /// {
    ///   "text": "transcribed text",
    ///   "language": "en",
    ///   "duration": 3.5,
    ///   "segments": [
    ///     { "start": 0.0, "end": 1.5, "text": "hello" },
    ///     { "start": 1.5, "end": 3.5, "text": "world" }
    ///   ]
    /// }
    /// ```
    pub fn parse_response(&self, json: &str) -> anyhow::Result<TranscribeResult> {
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| anyhow::anyhow!("Failed to parse transcription response: {}", e))?;

        let text = value
            .get("text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing 'text' field in response"))?
            .to_string();

        let language = value
            .get("language")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let duration_secs = value
            .get("duration")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;

        let segments = if let Some(segs) = value.get("segments").and_then(|v| v.as_array()) {
            segs.iter()
                .filter_map(|seg| {
                    let start = seg.get("start")?.as_f64()? as f32;
                    let end = seg.get("end")?.as_f64()? as f32;
                    let seg_text = seg.get("text")?.as_str()?.to_string();
                    Some(TranscribeSegment {
                        start,
                        end,
                        text: seg_text,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        Ok(TranscribeResult {
            text,
            language,
            duration_secs,
            segments,
        })
    }

    /// Returns a reference to the config.
    pub fn config(&self) -> &TranscribeConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = TranscribeConfig::default();
        assert_eq!(config.model, "whisper-1");
        assert!(config.api_url.contains("transcriptions"));
        assert!(config.language.is_none());
        assert!(config.prompt.is_none());
    }

    #[test]
    fn test_transcriber_accessors() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        assert_eq!(transcriber.model(), "whisper-1");
        assert!(transcriber.api_url().starts_with("https://"));
    }

    #[test]
    fn test_prepare_request() {
        let transcriber = Transcriber::new(TranscribeConfig {
            language: Some("en".to_string()),
            ..TranscribeConfig::default()
        });
        let audio = vec![0u8; 1024];
        let req = transcriber.prepare_request(&audio, "wav");
        assert_eq!(req.audio_data_len, 1024);
        assert_eq!(req.format, "wav");
        assert_eq!(req.model, "whisper-1");
        assert_eq!(req.language, Some("en".to_string()));
    }

    #[test]
    fn test_parse_response_full() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        let json = r#"{
            "text": "Hello, world!",
            "language": "en",
            "duration": 2.5,
            "segments": [
                { "start": 0.0, "end": 1.2, "text": "Hello," },
                { "start": 1.2, "end": 2.5, "text": " world!" }
            ]
        }"#;
        let result = transcriber.parse_response(json).unwrap();
        assert_eq!(result.text, "Hello, world!");
        assert_eq!(result.language, Some("en".to_string()));
        assert!((result.duration_secs - 2.5).abs() < 0.01);
        assert_eq!(result.segments.len(), 2);
        assert_eq!(result.segments[0].text, "Hello,");
        assert!((result.segments[1].start - 1.2).abs() < 0.01);
    }

    #[test]
    fn test_parse_response_minimal() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        let json = r#"{ "text": "just text" }"#;
        let result = transcriber.parse_response(json).unwrap();
        assert_eq!(result.text, "just text");
        assert!(result.language.is_none());
        assert_eq!(result.segments.len(), 0);
    }

    #[test]
    fn test_parse_response_invalid_json() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        let result = transcriber.parse_response("not json");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_response_missing_text() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        let json = r#"{ "language": "en" }"#;
        let result = transcriber.parse_response(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_prepare_request_no_language() {
        let transcriber = Transcriber::new(TranscribeConfig::default());
        let req = transcriber.prepare_request(&[1, 2, 3], "mp3");
        assert_eq!(req.audio_data_len, 3);
        assert_eq!(req.format, "mp3");
        assert!(req.language.is_none());
    }
}
