//! `/security-review` command -- security-focused review of pending changes
//!
//! Builds a prompt that instructs the LLM to perform a 3-step security
//! verification: identify, filter false positives, and report findings.

use async_trait::async_trait;
use super::types::*;

/// Security review command
pub struct SecurityReviewCommand;

impl SecurityReviewCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "security-review",
            aliases: &["sec-review"],
            description: "Security-focused review of pending changes",
            usage: "/security-review",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Build the security review prompt.
    fn build_prompt(cwd: &str) -> String {
        format!(
            "Perform a security-focused review of the pending code changes in `{cwd}`.\n\n\
             ## Step 1: Obtain the diff\n\n\
             1. Run `git diff HEAD` in `{cwd}` to get uncommitted changes.\n\
             2. If the diff is empty, run `git diff HEAD~1` to review the last commit.\n\
             3. Run `git status` to see which files are affected.\n\n\
             ## Step 2: Identify potential vulnerabilities\n\n\
             Scan the changes for the following categories of security issues:\n\n\
             ### Input validation\n\
             - SQL injection (string concatenation in queries, unsanitized parameters)\n\
             - Command injection (shell commands built from user input)\n\
             - XSS (unescaped user content in HTML/templates)\n\
             - Path traversal (user-controlled file paths without validation)\n\n\
             ### Authentication & authorization\n\
             - Missing authentication checks on new endpoints\n\
             - Broken access control (privilege escalation, IDOR)\n\
             - Session management issues (token expiry, insecure storage)\n\n\
             ### Cryptography & secrets management\n\
             - Hardcoded secrets, API keys, or passwords\n\
             - Weak cryptographic algorithms (MD5, SHA1 for security)\n\
             - Insecure random number generation\n\
             - Missing TLS/certificate validation\n\n\
             ### Code injection & arbitrary execution\n\
             - eval() or equivalent dynamic code execution\n\
             - Deserialization of untrusted data\n\
             - Template injection\n\
             - Unsafe reflection or dynamic dispatch\n\n\
             ### Data exposure\n\
             - PII logged or returned in error messages\n\
             - Secrets in debug output or logs\n\
             - Overly broad API responses exposing internal data\n\
             - Missing data sanitization before storage\n\n\
             ## Step 3: Filter false positives\n\n\
             Remove findings that are clearly false positives:\n\
             - Code in test files (test/, tests/, *_test.*, *.test.*) that does not affect production\n\
             - Comments or documentation that mention security terms but are not executable\n\
             - Internal-only code with no external-facing attack surface\n\
             - Patterns that look suspicious but are safe in context (explain why)\n\n\
             ## Step 4: Report only high-confidence findings\n\n\
             For each remaining finding, use this format:\n\n\
             ```\n\
             [SEVERITY] Category -- File:Line\n\
             Description: What the vulnerability is and how it could be exploited.\n\
             Recommendation: Specific fix or mitigation.\n\
             ```\n\n\
             Severity levels:\n\
             - **Critical** -- Remotely exploitable, no authentication required, data breach risk.\n\
             - **High** -- Exploitable with some prerequisites, significant impact.\n\
             - **Medium** -- Limited exploitability or impact, defense-in-depth concern.\n\
             - **Low** -- Informational, best practice violation, unlikely to be exploited.\n\n\
             ## Exclusions\n\n\
             Do NOT report the following (they are handled by separate processes):\n\
             - Denial of Service (DoS) vulnerabilities\n\
             - Memory safety issues (Rust's type system and borrow checker handle this)\n\
             - Client-side permission checks (server-side is authoritative)\n\
             - Secrets stored on disk (handled by separate secrets management)\n\n\
             ## Tools\n\n\
             You may use: Bash, Read, Grep, Glob tools to explore the codebase for additional \
             context (e.g., checking if a function is only called from tests, verifying input \
             validation exists elsewhere, understanding data flow).\n\n\
             ## Summary\n\n\
             End with:\n\
             - Total findings by severity\n\
             - Top risks and recommended priority for fixes\n\
             - If no security issues found, state that clearly\n"
        )
    }
}

#[async_trait]
impl CommandHandler for SecurityReviewCommand {
    async fn execute(&self, _args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let prompt = Self::build_prompt(&ctx.cwd);
        Ok(CommandResult::Prompt(prompt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = SecurityReviewCommand::meta();
        assert_eq!(meta.name, "security-review");
        assert_eq!(meta.aliases, &["sec-review"]);
        assert_eq!(meta.command_type, CommandType::Prompt);
    }

    #[test]
    fn test_build_prompt() {
        let prompt = SecurityReviewCommand::build_prompt("/tmp/project");
        // Verify the 3-step structure
        assert!(prompt.contains("Step 1: Obtain the diff"));
        assert!(prompt.contains("Step 2: Identify potential vulnerabilities"));
        assert!(prompt.contains("Step 3: Filter false positives"));
        assert!(prompt.contains("Step 4: Report only high-confidence findings"));
        // Verify categories
        assert!(prompt.contains("Input validation"));
        assert!(prompt.contains("SQL injection"));
        assert!(prompt.contains("Command injection"));
        assert!(prompt.contains("XSS"));
        assert!(prompt.contains("Path traversal"));
        assert!(prompt.contains("Authentication & authorization"));
        assert!(prompt.contains("Cryptography & secrets management"));
        assert!(prompt.contains("Code injection & arbitrary execution"));
        assert!(prompt.contains("Data exposure"));
        // Verify exclusions
        assert!(prompt.contains("Denial of Service"));
        assert!(prompt.contains("Memory safety"));
        assert!(prompt.contains("Client-side permission checks"));
        assert!(prompt.contains("Secrets stored on disk"));
        // Verify severity levels
        assert!(prompt.contains("Critical"));
        assert!(prompt.contains("High"));
        assert!(prompt.contains("Medium"));
        assert!(prompt.contains("Low"));
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = SecurityReviewCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("security-focused review"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
