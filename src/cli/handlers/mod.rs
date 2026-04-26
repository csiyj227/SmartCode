//! Non-interactive event handlers
//!
//! Signal handling (SIGINT/SIGTERM), panic hook installation,
//! error reporting, and headless event processing for
//! structured and print output modes.

pub mod auth;
pub mod mcp;
pub mod plugins;

use super::print::{OutputFormat, PrintMode};
use super::structured_io::{OutputEvent, StructuredOutput};

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// Global flag indicating an interrupt has been requested.
static INTERRUPT_REQUESTED: AtomicBool = AtomicBool::new(false);
/// Count of consecutive interrupts (for force-quit).
static INTERRUPT_COUNT: AtomicU32 = AtomicU32::new(0);

/// Maximum consecutive interrupts before force exit.
const FORCE_EXIT_THRESHOLD: u32 = 3;

/// Check if an interrupt has been requested.
pub fn is_interrupt_requested() -> bool {
    INTERRUPT_REQUESTED.load(Ordering::Relaxed)
}

/// Reset the interrupt flag (e.g., after handling it).
pub fn clear_interrupt() {
    INTERRUPT_REQUESTED.store(false, Ordering::Relaxed);
    INTERRUPT_COUNT.store(0, Ordering::Relaxed);
}

/// Record an interrupt. Returns the number of consecutive interrupts.
pub fn record_interrupt() -> u32 {
    INTERRUPT_REQUESTED.store(true, Ordering::Relaxed);
    INTERRUPT_COUNT.fetch_add(1, Ordering::Relaxed) + 1
}

/// Check whether we should force-exit (too many interrupts).
pub fn should_force_exit() -> bool {
    INTERRUPT_COUNT.load(Ordering::Relaxed) >= FORCE_EXIT_THRESHOLD
}

/// Install a custom panic hook that formats panics nicely.
///
/// The hook writes a crash report with the panic message, location,
/// and a suggestion to file a bug report.
pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();

    std::panic::set_hook(Box::new(move |info| {
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic".to_string()
        };

        let location = if let Some(loc) = info.location() {
            format!("{}:{}:{}", loc.file(), loc.line(), loc.column())
        } else {
            "unknown location".to_string()
        };

        eprintln!("\n--- SmartCode Crash Report ---");
        eprintln!("Panic: {}", message);
        eprintln!("Location: {}", location);
        eprintln!("Please file a bug report with this information.");
        eprintln!("-----------------------------\n");

        // Call the default hook for backtrace etc.
        default_hook(info);
    }));
}

/// Format an error for display to the user.
pub fn format_error_report(error: &anyhow::Error) -> String {
    let mut report = String::new();
    report.push_str(&format!("Error: {}\n", error));

    // Include the error chain
    let error_ref: &dyn std::error::Error = error.as_ref();
    let mut source = error_ref.source();
    let mut depth = 1;
    while let Some(cause) = source {
        report.push_str(&format!("  Caused by ({}):\n    {}\n", depth, cause));
        source = cause.source();
        depth += 1;
    }

    report
}

/// Classify an error for user-friendly reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorClass {
    /// Network/connectivity issue.
    Network,
    /// Authentication failure.
    Auth,
    /// Rate limiting.
    RateLimit,
    /// Invalid input from the user.
    UserInput,
    /// Internal/unexpected error.
    Internal,
}

impl ErrorClass {
    /// Classify an error by inspecting its message.
    pub fn from_error_message(msg: &str) -> Self {
        let lower = msg.to_lowercase();
        if lower.contains("network") || lower.contains("connection") || lower.contains("timeout") {
            Self::Network
        } else if lower.contains("auth") || lower.contains("unauthorized") || lower.contains("forbidden") {
            Self::Auth
        } else if lower.contains("rate limit") || lower.contains("too many requests") || lower.contains("429") {
            Self::RateLimit
        } else if lower.contains("invalid") || lower.contains("missing") || lower.contains("required") {
            Self::UserInput
        } else {
            Self::Internal
        }
    }

    /// Get a user-friendly suggestion for this error class.
    pub fn suggestion(&self) -> &'static str {
        match self {
            Self::Network => "Check your internet connection and try again.",
            Self::Auth => "Check your API key or re-authenticate with `smartcode auth`.",
            Self::RateLimit => "Wait a moment and try again, or reduce request frequency.",
            Self::UserInput => "Check the command syntax and try again.",
            Self::Internal => "This is an unexpected error. Please file a bug report.",
        }
    }
}

/// Non-interactive event handler
///
/// Routes agent events to either structured JSON output or print mode,
/// tracking event counts and handling errors.
pub struct HeadlessEventHandler {
    /// Structured output (JSON Lines mode).
    structured: Option<StructuredOutput>,
    /// Print mode output.
    print_mode: Option<PrintMode>,
    /// Number of events processed.
    event_count: u64,
    /// Number of errors encountered.
    error_count: u64,
    /// Whether a cancellation has been requested.
    cancelled: Arc<AtomicBool>,
}

impl HeadlessEventHandler {
    /// Create a structured output handler.
    pub fn new_structured() -> Self {
        Self {
            structured: Some(StructuredOutput::stdout()),
            print_mode: None,
            event_count: 0,
            error_count: 0,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Create a print mode handler.
    pub fn new_print(format: OutputFormat) -> Self {
        Self {
            structured: None,
            print_mode: Some(PrintMode::new(format)),
            event_count: 0,
            error_count: 0,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Get a clone of the cancellation flag for use by other threads.
    pub fn cancellation_token(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    /// Request cancellation.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Check if cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Number of events processed.
    pub fn event_count(&self) -> u64 {
        self.event_count
    }

    /// Number of errors encountered.
    pub fn error_count(&self) -> u64 {
        self.error_count
    }

    /// Handle a text delta event.
    pub fn handle_text_delta(&mut self, text: &str) {
        self.event_count += 1;

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::text_delta(text);
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
        }

        if let Some(ref mut print_mode) = self.print_mode {
            print_mode.handle_text(text);
        }
    }

    /// Handle a tool start event.
    pub fn handle_tool_start(&mut self, name: &str, id: &str) {
        self.event_count += 1;

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::ToolStart {
                name: name.to_string(),
                id: id.to_string(),
            };
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
        }

        if let Some(ref print_mode) = self.print_mode {
            print_mode.handle_tool_use(name, &serde_json::Value::Null);
        }
    }

    /// Handle a tool result event.
    pub fn handle_tool_result(&mut self, id: &str, output: &str, is_error: bool) {
        self.event_count += 1;
        if is_error {
            self.error_count += 1;
        }

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::ToolResult {
                id: id.to_string(),
                output: output.to_string(),
                is_error,
            };
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
        }

        if let Some(ref mut print_mode) = self.print_mode {
            print_mode.handle_tool_result(output, is_error);
        }
    }

    /// Handle an error event.
    pub fn handle_error(&mut self, message: &str) {
        self.event_count += 1;
        self.error_count += 1;

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::error(message);
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
        }

        if self.print_mode.is_some() {
            eprintln!("Error: {}", message);
        }
    }

    /// Handle a cost update event.
    pub fn handle_cost_update(&mut self, total_usd: f64, model: &str) {
        self.event_count += 1;

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::cost_update(total_usd, model);
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
        }
    }

    /// Handle a session end event.
    pub fn handle_session_end(&mut self, cost: f64, input_tokens: u64, output_tokens: u64) {
        self.event_count += 1;

        if let Some(ref mut structured) = self.structured {
            let event = OutputEvent::session_end(cost, input_tokens, output_tokens);
            if let Err(e) = structured.emit(&event) {
                tracing::error!("Structured output write failed: {}", e);
            }
            let _ = structured.flush();
        }

        if let Some(ref mut print_mode) = self.print_mode {
            print_mode.handle_done(cost);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_structured() {
        let handler = HeadlessEventHandler::new_structured();
        assert!(handler.structured.is_some());
        assert!(handler.print_mode.is_none());
        assert_eq!(handler.event_count(), 0);
    }

    #[test]
    fn test_new_print() {
        let handler = HeadlessEventHandler::new_print(OutputFormat::Text);
        assert!(handler.structured.is_none());
        assert!(handler.print_mode.is_some());
    }

    #[test]
    fn test_event_counting() {
        let mut handler = HeadlessEventHandler::new_print(OutputFormat::Text);
        handler.handle_text_delta("hello");
        handler.handle_text_delta("world");
        handler.handle_error("oops");
        assert_eq!(handler.event_count(), 3);
        assert_eq!(handler.error_count(), 1);
    }

    #[test]
    fn test_tool_events_no_panic() {
        let mut handler = HeadlessEventHandler::new_print(OutputFormat::Json);
        handler.handle_tool_start("bash", "tool-1");
        handler.handle_tool_result("tool-1", "output", false);
        handler.handle_tool_result("tool-1", "error", true);
        assert_eq!(handler.error_count(), 1);
    }

    #[test]
    fn test_session_end() {
        let mut handler = HeadlessEventHandler::new_print(OutputFormat::Text);
        handler.handle_session_end(0.05, 500, 1000);
        assert_eq!(handler.event_count(), 1);
    }

    #[test]
    fn test_cancellation() {
        let handler = HeadlessEventHandler::new_structured();
        assert!(!handler.is_cancelled());
        handler.cancel();
        assert!(handler.is_cancelled());
    }

    #[test]
    fn test_cancellation_token() {
        let handler = HeadlessEventHandler::new_structured();
        let token = handler.cancellation_token();
        assert!(!token.load(Ordering::Relaxed));
        handler.cancel();
        assert!(token.load(Ordering::Relaxed));
    }

    #[test]
    fn test_interrupt_flow() {
        clear_interrupt();
        assert!(!is_interrupt_requested());
        let count = record_interrupt();
        assert_eq!(count, 1);
        assert!(is_interrupt_requested());
        clear_interrupt();
        assert!(!is_interrupt_requested());
    }

    #[test]
    fn test_force_exit_threshold() {
        clear_interrupt();
        record_interrupt();
        record_interrupt();
        assert!(!should_force_exit());
        record_interrupt();
        assert!(should_force_exit());
        clear_interrupt();
    }

    #[test]
    fn test_error_classification() {
        assert_eq!(
            ErrorClass::from_error_message("connection timeout"),
            ErrorClass::Network
        );
        assert_eq!(
            ErrorClass::from_error_message("unauthorized access"),
            ErrorClass::Auth
        );
        assert_eq!(
            ErrorClass::from_error_message("rate limit exceeded"),
            ErrorClass::RateLimit
        );
        assert_eq!(
            ErrorClass::from_error_message("invalid input format"),
            ErrorClass::UserInput
        );
        assert_eq!(
            ErrorClass::from_error_message("something unexpected"),
            ErrorClass::Internal
        );
    }

    #[test]
    fn test_error_suggestion() {
        assert!(ErrorClass::Network.suggestion().contains("internet"));
        assert!(ErrorClass::Auth.suggestion().contains("API key"));
        assert!(ErrorClass::RateLimit.suggestion().contains("Wait"));
    }

    #[test]
    fn test_format_error_report() {
        let err = anyhow::anyhow!("test error");
        let report = format_error_report(&err);
        assert!(report.contains("test error"));
    }
}
