/// HTTP method for route matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Delete,
}

impl std::fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpMethod::Get => write!(f, "GET"),
            HttpMethod::Post => write!(f, "POST"),
            HttpMethod::Put => write!(f, "PUT"),
            HttpMethod::Delete => write!(f, "DELETE"),
        }
    }
}

/// A single route definition.
#[derive(Debug, Clone)]
pub struct Route {
    /// The HTTP method this route responds to.
    pub method: HttpMethod,
    /// The URL path pattern (e.g., "/health", "/sessions/:id").
    pub path: String,
    /// A human-readable description of what this route does.
    pub description: String,
    /// Whether this route requires authentication.
    pub auth_required: bool,
}

impl Route {
    /// Creates a new route.
    pub fn new(method: HttpMethod, path: &str, description: &str, auth_required: bool) -> Self {
        Self {
            method,
            path: path.to_string(),
            description: description.to_string(),
            auth_required,
        }
    }
}

/// A registry of available routes for the HTTP daemon.
pub struct RouteRegistry {
    routes: Vec<Route>,
}

impl RouteRegistry {
    /// Creates an empty route registry.
    pub fn new() -> Self {
        Self { routes: Vec::new() }
    }

    /// Registers a route and returns `&mut Self` for chaining.
    pub fn register(&mut self, route: Route) -> &mut Self {
        self.routes.push(route);
        self
    }

    /// Finds a route matching the given method and path.
    ///
    /// Path matching supports a simple pattern where `:param` segments match
    /// any single path segment. For example, "/sessions/:id" matches
    /// "/sessions/abc123".
    pub fn find(&self, method: &HttpMethod, path: &str) -> Option<&Route> {
        self.routes.iter().find(|r| {
            if &r.method != method {
                return false;
            }
            paths_match(&r.path, path)
        })
    }

    /// Returns all registered routes.
    pub fn list(&self) -> &[Route] {
        &self.routes
    }

    /// Creates a route registry pre-populated with the standard daemon routes.
    pub fn default_routes() -> Self {
        let mut registry = Self::new();
        registry
            .register(Route::new(
                HttpMethod::Get,
                "/health",
                "Health check endpoint",
                false,
            ))
            .register(Route::new(
                HttpMethod::Get,
                "/status",
                "Daemon status and statistics",
                true,
            ))
            .register(Route::new(
                HttpMethod::Post,
                "/query",
                "Submit a query to the AI assistant",
                true,
            ))
            .register(Route::new(
                HttpMethod::Post,
                "/tool",
                "Execute a tool invocation",
                true,
            ))
            .register(Route::new(
                HttpMethod::Get,
                "/sessions",
                "List all active sessions",
                true,
            ))
            .register(Route::new(
                HttpMethod::Delete,
                "/sessions/:id",
                "Delete a specific session",
                true,
            ))
            .register(Route::new(
                HttpMethod::Get,
                "/cost",
                "Get cost tracking information",
                true,
            ));
        registry
    }
}

impl Default for RouteRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks whether a pattern path matches a concrete path.
/// Segments starting with ':' act as wildcards matching any single segment.
fn paths_match(pattern: &str, concrete: &str) -> bool {
    let pattern_parts: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let concrete_parts: Vec<&str> = concrete.trim_matches('/').split('/').collect();

    if pattern_parts.len() != concrete_parts.len() {
        return false;
    }

    pattern_parts
        .iter()
        .zip(concrete_parts.iter())
        .all(|(p, c)| p.starts_with(':') || p == c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_routes_count() {
        let registry = RouteRegistry::default_routes();
        assert_eq!(registry.list().len(), 7);
    }

    #[test]
    fn test_find_health_route() {
        let registry = RouteRegistry::default_routes();
        let route = registry.find(&HttpMethod::Get, "/health");
        assert!(route.is_some());
        let route = route.unwrap();
        assert_eq!(route.path, "/health");
        assert!(!route.auth_required);
    }

    #[test]
    fn test_find_route_with_param() {
        let registry = RouteRegistry::default_routes();
        let route = registry.find(&HttpMethod::Delete, "/sessions/abc123");
        assert!(route.is_some());
        assert_eq!(route.unwrap().path, "/sessions/:id");
    }

    #[test]
    fn test_find_nonexistent_route() {
        let registry = RouteRegistry::default_routes();
        let route = registry.find(&HttpMethod::Get, "/nonexistent");
        assert!(route.is_none());
    }

    #[test]
    fn test_find_wrong_method() {
        let registry = RouteRegistry::default_routes();
        // /health is GET only
        let route = registry.find(&HttpMethod::Post, "/health");
        assert!(route.is_none());
    }

    #[test]
    fn test_register_custom_route() {
        let mut registry = RouteRegistry::new();
        registry.register(Route::new(
            HttpMethod::Put,
            "/settings",
            "Update settings",
            true,
        ));
        assert_eq!(registry.list().len(), 1);
        let route = registry.find(&HttpMethod::Put, "/settings");
        assert!(route.is_some());
    }

    #[test]
    fn test_http_method_display() {
        assert_eq!(format!("{}", HttpMethod::Get), "GET");
        assert_eq!(format!("{}", HttpMethod::Post), "POST");
        assert_eq!(format!("{}", HttpMethod::Put), "PUT");
        assert_eq!(format!("{}", HttpMethod::Delete), "DELETE");
    }

    #[test]
    fn test_auth_required_routes() {
        let registry = RouteRegistry::default_routes();
        let public_routes: Vec<&Route> = registry.list().iter().filter(|r| !r.auth_required).collect();
        // Only /health should be public
        assert_eq!(public_routes.len(), 1);
        assert_eq!(public_routes[0].path, "/health");
    }
}
