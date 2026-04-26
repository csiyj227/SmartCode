use serde::{Deserialize, Serialize};

/// Permission mode — the trust dial from strictest to most permissive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionMode {
    /// Every tool call requires user confirmation.
    Default,
    /// Plan mode: read-only tools auto-approved, writes need confirmation.
    Plan,
    /// Auto-accept file edits, ask for shell commands.
    AcceptEdits,
    /// AI classifier decides whether to ask.
    Auto,
    /// Skip all permission checks.
    Bypass,
    /// Convert all ASK to DENY (headless/background mode).
    DontAsk,
}

impl PermissionMode {
    /// SmartCode 的 Shift+Tab 循环: Default → AcceptEdits → Plan → Default
    pub fn next_cycle(&self) -> Self {
        match self {
            Self::Default => Self::AcceptEdits,
            Self::AcceptEdits => Self::Plan,
            Self::Plan => Self::Default,
            _ => *self, // Auto/Bypass/DontAsk 不参与循环
        }
    }

    /// 显示名称（用于状态栏）
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Plan => "Plan",
            Self::AcceptEdits => "Auto-edit",
            Self::Auto => "Auto",
            Self::Bypass => "Bypass",
            Self::DontAsk => "Don't ask",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "default" => Some(Self::Default),
            "plan" => Some(Self::Plan),
            "acceptedits" | "accept-edits" => Some(Self::AcceptEdits),
            "auto" => Some(Self::Auto),
            "bypass" => Some(Self::Bypass),
            "dontask" | "dont-ask" => Some(Self::DontAsk),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_str_valid() {
        assert_eq!(PermissionMode::from_str("default"), Some(PermissionMode::Default));
        assert_eq!(PermissionMode::from_str("plan"), Some(PermissionMode::Plan));
        assert_eq!(PermissionMode::from_str("acceptedits"), Some(PermissionMode::AcceptEdits));
        assert_eq!(PermissionMode::from_str("accept-edits"), Some(PermissionMode::AcceptEdits));
        assert_eq!(PermissionMode::from_str("auto"), Some(PermissionMode::Auto));
        assert_eq!(PermissionMode::from_str("bypass"), Some(PermissionMode::Bypass));
        assert_eq!(PermissionMode::from_str("dontask"), Some(PermissionMode::DontAsk));
        assert_eq!(PermissionMode::from_str("dont-ask"), Some(PermissionMode::DontAsk));
    }

    #[test]
    fn test_from_str_case_insensitive() {
        assert_eq!(PermissionMode::from_str("DEFAULT"), Some(PermissionMode::Default));
        assert_eq!(PermissionMode::from_str("Bypass"), Some(PermissionMode::Bypass));
        assert_eq!(PermissionMode::from_str("PLAN"), Some(PermissionMode::Plan));
    }

    #[test]
    fn test_from_str_invalid() {
        assert_eq!(PermissionMode::from_str("unknown"), None);
        assert_eq!(PermissionMode::from_str(""), None);
        assert_eq!(PermissionMode::from_str("trust"), None);
    }

    #[test]
    fn test_next_cycle() {
        assert_eq!(PermissionMode::Default.next_cycle(), PermissionMode::AcceptEdits);
        assert_eq!(PermissionMode::AcceptEdits.next_cycle(), PermissionMode::Plan);
        assert_eq!(PermissionMode::Plan.next_cycle(), PermissionMode::Default);
        // Non-cycling modes stay the same
        assert_eq!(PermissionMode::Auto.next_cycle(), PermissionMode::Auto);
        assert_eq!(PermissionMode::Bypass.next_cycle(), PermissionMode::Bypass);
        assert_eq!(PermissionMode::DontAsk.next_cycle(), PermissionMode::DontAsk);
    }

    #[test]
    fn test_display_name() {
        assert_eq!(PermissionMode::Default.display_name(), "Default");
        assert_eq!(PermissionMode::Plan.display_name(), "Plan");
        assert_eq!(PermissionMode::AcceptEdits.display_name(), "Auto-edit");
        assert_eq!(PermissionMode::Auto.display_name(), "Auto");
        assert_eq!(PermissionMode::Bypass.display_name(), "Bypass");
        assert_eq!(PermissionMode::DontAsk.display_name(), "Don't ask");
    }
}
