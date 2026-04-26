use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use async_trait::async_trait;

use super::types::{BridgeEvent, BridgeMessage};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// A handler that can process a single kind of `BridgeMessage`.
#[async_trait]
pub trait MessageHandler: Send + Sync {
    async fn handle(&self, msg: &BridgeMessage) -> anyhow::Result<BridgeEvent>;
}

// ---------------------------------------------------------------------------
// Rate limiter
// ---------------------------------------------------------------------------

/// Per-client rate limiter using a sliding window counter approach.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    /// Maximum requests per window
    max_requests: u32,
    /// Window duration in seconds
    window_secs: u64,
    /// Per-client request timestamps
    clients: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl RateLimiter {
    /// Create a new rate limiter
    pub fn new(max_requests: u32, window_secs: u64) -> Self {
        Self {
            max_requests,
            window_secs,
            clients: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Check whether a client is allowed to make a request.
    /// Returns `true` if allowed, `false` if rate-limited.
    pub fn check_and_record(&self, client_id: &str) -> bool {
        let now = Instant::now();
        let window = std::time::Duration::from_secs(self.window_secs);
        let mut clients = self.clients.lock().expect("lock poisoned");

        let timestamps = clients.entry(client_id.to_string()).or_default();
        // Evict expired entries
        timestamps.retain(|ts| now.duration_since(*ts) < window);

        if timestamps.len() as u32 >= self.max_requests {
            return false;
        }

        timestamps.push(now);
        true
    }

    /// Check without recording (peek)
    pub fn would_allow(&self, client_id: &str) -> bool {
        let now = Instant::now();
        let window = std::time::Duration::from_secs(self.window_secs);
        let clients = self.clients.lock().expect("lock poisoned");

        match clients.get(client_id) {
            Some(timestamps) => {
                let active = timestamps.iter().filter(|ts| now.duration_since(**ts) < window).count();
                (active as u32) < self.max_requests
            }
            None => true,
        }
    }

    /// Remove tracking data for a client (e.g. on disconnect)
    pub fn remove_client(&self, client_id: &str) {
        self.clients.lock().expect("lock poisoned").remove(client_id);
    }

    /// Return the number of requests a client has made in the current window
    pub fn current_count(&self, client_id: &str) -> u32 {
        let now = Instant::now();
        let window = std::time::Duration::from_secs(self.window_secs);
        let clients = self.clients.lock().expect("lock poisoned");
        match clients.get(client_id) {
            Some(timestamps) => timestamps
                .iter()
                .filter(|ts| now.duration_since(**ts) < window)
                .count() as u32,
            None => 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Subscription manager
// ---------------------------------------------------------------------------

/// Manages event subscriptions per client.
///
/// Clients can subscribe to specific event types and receive only the
/// events they are interested in.
#[derive(Debug, Clone)]
pub struct SubscriptionManager {
    /// Maps client_id -> set of subscribed event type names
    subscriptions: Arc<Mutex<HashMap<String, HashSet<String>>>>,
}

impl SubscriptionManager {
    pub fn new() -> Self {
        Self {
            subscriptions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Subscribe a client to a specific event type
    pub fn subscribe(&self, client_id: &str, event_type: &str) {
        let mut subs = self.subscriptions.lock().expect("lock poisoned");
        subs.entry(client_id.to_string())
            .or_default()
            .insert(event_type.to_string());
    }

    /// Unsubscribe a client from a specific event type
    pub fn unsubscribe(&self, client_id: &str, event_type: &str) {
        let mut subs = self.subscriptions.lock().expect("lock poisoned");
        if let Some(set) = subs.get_mut(client_id) {
            set.remove(event_type);
        }
    }

    /// Remove all subscriptions for a client
    pub fn remove_client(&self, client_id: &str) {
        self.subscriptions.lock().expect("lock poisoned").remove(client_id);
    }

    /// Check if a client is subscribed to an event type.
    /// If the client has no subscriptions at all, they receive everything
    /// (default pass-through behavior).
    pub fn is_subscribed(&self, client_id: &str, event_type: &str) -> bool {
        let subs = self.subscriptions.lock().expect("lock poisoned");
        match subs.get(client_id) {
            Some(set) if !set.is_empty() => set.contains(event_type) || set.contains("*"),
            _ => true, // no explicit subscriptions = receive all
        }
    }

    /// Get all subscriptions for a client
    pub fn client_subscriptions(&self, client_id: &str) -> Vec<String> {
        let subs = self.subscriptions.lock().expect("lock poisoned");
        match subs.get(client_id) {
            Some(set) => set.iter().cloned().collect(),
            None => Vec::new(),
        }
    }

    /// Get all client IDs subscribed to a specific event type
    pub fn subscribers_for(&self, event_type: &str) -> Vec<String> {
        let subs = self.subscriptions.lock().expect("lock poisoned");
        subs.iter()
            .filter(|(_, set)| set.is_empty() || set.contains(event_type) || set.contains("*"))
            .map(|(id, _)| id.clone())
            .collect()
    }
}

impl Default for SubscriptionManager {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Error response formatting
// ---------------------------------------------------------------------------

/// Format a standard error BridgeEvent from an error and optional request id
pub fn format_error_response(
    id: Option<String>,
    code: u32,
    message: impl Into<String>,
) -> BridgeEvent {
    BridgeEvent::Error {
        id,
        code,
        message: message.into(),
    }
}

/// Format a rate-limit error response
pub fn format_rate_limit_error(id: Option<String>) -> BridgeEvent {
    format_error_response(id, 429, "rate limit exceeded — please slow down")
}

/// Format an unauthorized error response
pub fn format_unauthorized_error(id: Option<String>) -> BridgeEvent {
    format_error_response(id, 401, "authentication required")
}

/// Format a forbidden error response (authenticated but missing permission)
pub fn format_forbidden_error(id: Option<String>, permission: &str) -> BridgeEvent {
    format_error_response(
        id,
        403,
        format!("missing required permission: '{}'", permission),
    )
}

/// Format an internal error from an anyhow::Error
pub fn format_internal_error(id: Option<String>, err: &anyhow::Error) -> BridgeEvent {
    format_error_response(id, 500, format!("internal error: {}", err))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

/// Routes incoming messages to the appropriate `MessageHandler` based on
/// the message type string.  Supports rate limiting, subscription
/// filtering, and typed dispatch.
pub struct MessageRouter {
    handlers: HashMap<String, Box<dyn MessageHandler>>,
    rate_limiter: Option<RateLimiter>,
    subscriptions: SubscriptionManager,
}

impl MessageRouter {
    /// Create an empty router.
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
            rate_limiter: None,
            subscriptions: SubscriptionManager::new(),
        }
    }

    /// Create a router with rate limiting enabled
    pub fn with_rate_limiter(mut self, limiter: RateLimiter) -> Self {
        self.rate_limiter = Some(limiter);
        self
    }

    /// Register a handler for a given message type.
    pub fn register(&mut self, message_type: &str, handler: Box<dyn MessageHandler>) {
        self.handlers.insert(message_type.to_string(), handler);
    }

    /// Dispatch a message to the matching handler.
    ///
    /// Returns an `Error` event if no handler is registered for the message
    /// type.  Applies rate limiting if configured.
    pub async fn route(&self, msg: &BridgeMessage) -> anyhow::Result<BridgeEvent> {
        self.route_for_client(msg, "anonymous").await
    }

    /// Dispatch a message with client-specific rate limiting
    pub async fn route_for_client(
        &self,
        msg: &BridgeMessage,
        client_id: &str,
    ) -> anyhow::Result<BridgeEvent> {
        // Rate limit check
        if let Some(ref limiter) = self.rate_limiter {
            if !limiter.check_and_record(client_id) {
                return Ok(format_rate_limit_error(msg.message_id().map(|s| s.to_string())));
            }
        }

        let msg_type = Self::message_type(msg);
        if let Some(handler) = self.handlers.get(msg_type) {
            match handler.handle(msg).await {
                Ok(event) => Ok(event),
                Err(e) => Ok(format_internal_error(
                    msg.message_id().map(|s| s.to_string()),
                    &e,
                )),
            }
        } else {
            Ok(BridgeEvent::Error {
                id: msg.message_id().map(|s| s.to_string()),
                code: 404,
                message: format!("no handler registered for message type '{msg_type}'"),
            })
        }
    }

    /// Get the subscription manager for this router
    pub fn subscriptions(&self) -> &SubscriptionManager {
        &self.subscriptions
    }

    /// Get the rate limiter (if any)
    pub fn rate_limiter(&self) -> Option<&RateLimiter> {
        self.rate_limiter.as_ref()
    }

    /// Derive a static type string from a `BridgeMessage` variant.
    pub fn message_type(msg: &BridgeMessage) -> &'static str {
        match msg {
            BridgeMessage::Query { .. } => "query",
            BridgeMessage::ToolCall { .. } => "tool_call",
            BridgeMessage::Cancel { .. } => "cancel",
            BridgeMessage::Ping => "ping",
            BridgeMessage::StatusRequest => "status_request",
        }
    }

    /// Return how many handlers are currently registered.
    pub fn handler_count(&self) -> usize {
        self.handlers.len()
    }

    /// Check whether a handler is registered for a given message type
    pub fn has_handler(&self, message_type: &str) -> bool {
        self.handlers.contains_key(message_type)
    }
}

impl Default for MessageRouter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Built-in handlers
// ---------------------------------------------------------------------------

/// Responds to `Ping` messages with `Pong`.
pub struct PingHandler;

#[async_trait]
impl MessageHandler for PingHandler {
    async fn handle(&self, _msg: &BridgeMessage) -> anyhow::Result<BridgeEvent> {
        Ok(BridgeEvent::Pong)
    }
}

/// Responds to `StatusRequest` with dummy status information.
pub struct StatusHandler {
    pub model: String,
}

impl StatusHandler {
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
        }
    }
}

impl Default for StatusHandler {
    fn default() -> Self {
        Self::new("smartcode-3-opus")
    }
}

#[async_trait]
impl MessageHandler for StatusHandler {
    async fn handle(&self, _msg: &BridgeMessage) -> anyhow::Result<BridgeEvent> {
        Ok(BridgeEvent::Status {
            model: self.model.clone(),
            cost: 0.0,
            tokens: 0,
            active_tools: vec!["bash".to_string(), "read".to_string()],
        })
    }
}

/// Responds to `Cancel` messages with an acknowledgement error event
pub struct CancelHandler;

#[async_trait]
impl MessageHandler for CancelHandler {
    async fn handle(&self, msg: &BridgeMessage) -> anyhow::Result<BridgeEvent> {
        let id = msg.message_id().map(|s| s.to_string());
        Ok(BridgeEvent::Error {
            id,
            code: 200,
            message: "operation cancelled".to_string(),
        })
    }
}

// ---------------------------------------------------------------------------
// Convenience constructor
// ---------------------------------------------------------------------------

/// Build a `MessageRouter` pre-loaded with the built-in handlers.
pub fn default_router() -> MessageRouter {
    let mut router = MessageRouter::new();
    router.register("ping", Box::new(PingHandler));
    router.register("status_request", Box::new(StatusHandler::default()));
    router.register("cancel", Box::new(CancelHandler));
    router
}

/// Build a `MessageRouter` with rate limiting and built-in handlers.
pub fn default_router_with_rate_limit(max_requests: u32, window_secs: u64) -> MessageRouter {
    let mut router = MessageRouter::new()
        .with_rate_limiter(RateLimiter::new(max_requests, window_secs));
    router.register("ping", Box::new(PingHandler));
    router.register("status_request", Box::new(StatusHandler::default()));
    router.register("cancel", Box::new(CancelHandler));
    router
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_ping_handler() {
        let handler = PingHandler;
        let msg = BridgeMessage::Ping;
        let evt = handler.handle(&msg).await.unwrap();
        assert!(matches!(evt, BridgeEvent::Pong));
    }

    #[tokio::test]
    async fn test_status_handler() {
        let handler = StatusHandler::default();
        let msg = BridgeMessage::StatusRequest;
        let evt = handler.handle(&msg).await.unwrap();
        match evt {
            BridgeEvent::Status { model, .. } => assert_eq!(model, "smartcode-3-opus"),
            other => panic!("expected Status, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn test_router_dispatches_ping() {
        let router = default_router();
        let msg = BridgeMessage::Ping;
        let evt = router.route(&msg).await.unwrap();
        assert!(matches!(evt, BridgeEvent::Pong));
    }

    #[tokio::test]
    async fn test_router_dispatches_status() {
        let router = default_router();
        let msg = BridgeMessage::StatusRequest;
        let evt = router.route(&msg).await.unwrap();
        assert!(matches!(evt, BridgeEvent::Status { .. }));
    }

    #[tokio::test]
    async fn test_router_unknown_handler_returns_error() {
        let router = MessageRouter::new(); // empty — no handlers
        let msg = BridgeMessage::Ping;
        let evt = router.route(&msg).await.unwrap();
        match evt {
            BridgeEvent::Error { code, message, .. } => {
                assert_eq!(code, 404);
                assert!(message.contains("ping"));
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }

    #[test]
    fn test_message_type_strings() {
        assert_eq!(
            MessageRouter::message_type(&BridgeMessage::Ping),
            "ping"
        );
        assert_eq!(
            MessageRouter::message_type(&BridgeMessage::StatusRequest),
            "status_request"
        );
        assert_eq!(
            MessageRouter::message_type(&BridgeMessage::Cancel { id: "x".into() }),
            "cancel"
        );
        assert_eq!(
            MessageRouter::message_type(&BridgeMessage::Query {
                id: "q".into(),
                text: "hi".into(),
                context: None
            }),
            "query"
        );
        assert_eq!(
            MessageRouter::message_type(&BridgeMessage::ToolCall {
                id: "t".into(),
                tool_name: "bash".into(),
                params: serde_json::Value::Null
            }),
            "tool_call"
        );
    }

    #[tokio::test]
    async fn test_default_router_has_handlers() {
        let router = default_router();
        assert_eq!(router.handler_count(), 3); // ping + status + cancel
    }

    // ── New tests ──

    #[test]
    fn test_rate_limiter_allows_within_limit() {
        let limiter = RateLimiter::new(3, 60);
        assert!(limiter.check_and_record("client1"));
        assert!(limiter.check_and_record("client1"));
        assert!(limiter.check_and_record("client1"));
        // 4th should be denied
        assert!(!limiter.check_and_record("client1"));
    }

    #[test]
    fn test_rate_limiter_separate_clients() {
        let limiter = RateLimiter::new(2, 60);
        assert!(limiter.check_and_record("c1"));
        assert!(limiter.check_and_record("c1"));
        assert!(!limiter.check_and_record("c1"));
        // c2 is separate
        assert!(limiter.check_and_record("c2"));
    }

    #[test]
    fn test_rate_limiter_would_allow() {
        let limiter = RateLimiter::new(1, 60);
        assert!(limiter.would_allow("c1"));
        limiter.check_and_record("c1");
        assert!(!limiter.would_allow("c1"));
    }

    #[test]
    fn test_rate_limiter_current_count() {
        let limiter = RateLimiter::new(10, 60);
        assert_eq!(limiter.current_count("c1"), 0);
        limiter.check_and_record("c1");
        limiter.check_and_record("c1");
        assert_eq!(limiter.current_count("c1"), 2);
    }

    #[test]
    fn test_rate_limiter_remove_client() {
        let limiter = RateLimiter::new(1, 60);
        limiter.check_and_record("c1");
        assert!(!limiter.check_and_record("c1"));
        limiter.remove_client("c1");
        // After removal, client starts fresh
        assert!(limiter.check_and_record("c1"));
    }

    #[test]
    fn test_subscription_manager_default_pass_through() {
        let mgr = SubscriptionManager::new();
        // No subscriptions = receive everything
        assert!(mgr.is_subscribed("c1", "response"));
        assert!(mgr.is_subscribed("c1", "status"));
    }

    #[test]
    fn test_subscription_manager_specific_subscriptions() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "response");
        assert!(mgr.is_subscribed("c1", "response"));
        assert!(!mgr.is_subscribed("c1", "status"));
    }

    #[test]
    fn test_subscription_manager_wildcard() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "*");
        assert!(mgr.is_subscribed("c1", "anything"));
    }

    #[test]
    fn test_subscription_manager_unsubscribe() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "response");
        mgr.subscribe("c1", "status");
        mgr.unsubscribe("c1", "response");
        assert!(!mgr.is_subscribed("c1", "response"));
        assert!(mgr.is_subscribed("c1", "status"));
    }

    #[test]
    fn test_subscription_manager_remove_client() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "response");
        mgr.remove_client("c1");
        // Back to default pass-through
        assert!(mgr.is_subscribed("c1", "anything"));
    }

    #[test]
    fn test_subscription_manager_client_subscriptions() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "response");
        mgr.subscribe("c1", "status");
        let subs = mgr.client_subscriptions("c1");
        assert_eq!(subs.len(), 2);
        assert!(subs.contains(&"response".to_string()));
    }

    #[test]
    fn test_subscription_manager_subscribers_for() {
        let mgr = SubscriptionManager::new();
        mgr.subscribe("c1", "response");
        mgr.subscribe("c2", "status");
        mgr.subscribe("c3", "response");

        let resp_subs = mgr.subscribers_for("response");
        assert!(resp_subs.contains(&"c1".to_string()));
        assert!(resp_subs.contains(&"c3".to_string()));
        assert!(!resp_subs.contains(&"c2".to_string()));
    }

    #[test]
    fn test_format_error_response() {
        let evt = format_error_response(Some("req1".into()), 400, "bad request");
        match evt {
            BridgeEvent::Error { id, code, message } => {
                assert_eq!(id.as_deref(), Some("req1"));
                assert_eq!(code, 400);
                assert_eq!(message, "bad request");
            }
            _ => panic!("expected Error event"),
        }
    }

    #[test]
    fn test_format_rate_limit_error() {
        let evt = format_rate_limit_error(None);
        match evt {
            BridgeEvent::Error { code, .. } => assert_eq!(code, 429),
            _ => panic!("expected Error"),
        }
    }

    #[test]
    fn test_format_unauthorized_error() {
        let evt = format_unauthorized_error(Some("x".into()));
        match evt {
            BridgeEvent::Error { code, message, .. } => {
                assert_eq!(code, 401);
                assert!(message.contains("authentication"));
            }
            _ => panic!("expected Error"),
        }
    }

    #[test]
    fn test_format_forbidden_error() {
        let evt = format_forbidden_error(None, "admin");
        match evt {
            BridgeEvent::Error { code, message, .. } => {
                assert_eq!(code, 403);
                assert!(message.contains("admin"));
            }
            _ => panic!("expected Error"),
        }
    }

    #[tokio::test]
    async fn test_route_with_rate_limit() {
        let router = default_router_with_rate_limit(2, 60);
        let msg = BridgeMessage::Ping;

        // First two should succeed
        let evt1 = router.route_for_client(&msg, "c1").await.unwrap();
        assert!(matches!(evt1, BridgeEvent::Pong));
        let evt2 = router.route_for_client(&msg, "c1").await.unwrap();
        assert!(matches!(evt2, BridgeEvent::Pong));

        // Third should be rate-limited
        let evt3 = router.route_for_client(&msg, "c1").await.unwrap();
        match evt3 {
            BridgeEvent::Error { code, .. } => assert_eq!(code, 429),
            other => panic!("expected 429 error, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_cancel_handler() {
        let handler = CancelHandler;
        let msg = BridgeMessage::Cancel { id: "op1".into() };
        let evt = handler.handle(&msg).await.unwrap();
        match evt {
            BridgeEvent::Error { id, code, message } => {
                assert_eq!(id.as_deref(), Some("op1"));
                assert_eq!(code, 200);
                assert!(message.contains("cancelled"));
            }
            _ => panic!("expected Error event"),
        }
    }

    #[test]
    fn test_router_has_handler() {
        let router = default_router();
        assert!(router.has_handler("ping"));
        assert!(router.has_handler("cancel"));
        assert!(!router.has_handler("nonexistent"));
    }

    #[tokio::test]
    async fn test_route_handler_error_becomes_500() {
        // Create a handler that always errors
        struct FailHandler;
        #[async_trait]
        impl MessageHandler for FailHandler {
            async fn handle(&self, _msg: &BridgeMessage) -> anyhow::Result<BridgeEvent> {
                Err(anyhow::anyhow!("something broke"))
            }
        }

        let mut router = MessageRouter::new();
        router.register("ping", Box::new(FailHandler));
        let msg = BridgeMessage::Ping;
        let evt = router.route_for_client(&msg, "c1").await.unwrap();
        match evt {
            BridgeEvent::Error { code, message, .. } => {
                assert_eq!(code, 500);
                assert!(message.contains("something broke"));
            }
            _ => panic!("expected 500 error"),
        }
    }
}
