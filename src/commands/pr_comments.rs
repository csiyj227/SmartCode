//! `/pr-comments` command -- fetch and display GitHub PR comments
//!
//! Builds a prompt that instructs the LLM to use the GitHub CLI to fetch
//! PR review comments and issue comments, then summarize the discussion.

use async_trait::async_trait;
use super::types::*;

/// PR comments command
pub struct PrCommentsCommand;

impl PrCommentsCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "pr-comments",
            aliases: &[],
            description: "Fetch and display GitHub PR comments",
            usage: "/pr-comments <pr-number>",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Build the prompt for fetching and summarizing PR comments.
    fn build_prompt(cwd: &str, pr_number: &str) -> String {
        format!(
            "Fetch and summarize the comments on GitHub PR #{pr_number} for the project at `{cwd}`.\n\n\
             ## Steps\n\n\
             1. First, determine the repository owner and name by running:\n\
                ```\n\
                gh repo view --json owner,name\n\
                ```\n\
                in `{cwd}`.\n\n\
             2. Fetch the PR metadata:\n\
                ```\n\
                gh pr view {pr_number} --json title,body,author,state,createdAt,updatedAt\n\
                ```\n\n\
             3. Fetch PR review comments (inline code comments):\n\
                ```\n\
                gh api repos/{{owner}}/{{repo}}/pulls/{pr_number}/comments\n\
                ```\n\n\
             4. Fetch issue-level comments (general discussion):\n\
                ```\n\
                gh api repos/{{owner}}/{{repo}}/issues/{pr_number}/comments\n\
                ```\n\n\
             5. Fetch PR reviews (approve/request changes/comment):\n\
                ```\n\
                gh api repos/{{owner}}/{{repo}}/pulls/{pr_number}/reviews\n\
                ```\n\n\
             ## Output format\n\n\
             Display the information in this structure:\n\n\
             ### PR Overview\n\
             - Title, author, state, created/updated dates\n\
             - PR description (abbreviated if very long)\n\n\
             ### Review Status\n\
             - List of reviewers and their verdict (approved, changes requested, commented)\n\n\
             ### Comments\n\
             For each comment, show:\n\
             - **Author** -- date\n\
             - File and line (for inline comments)\n\
             - Comment body\n\n\
             Group inline comments by file for readability.\n\n\
             ### Summary\n\
             - Key discussion points and themes\n\
             - Unresolved concerns or open questions\n\
             - Action items mentioned in comments\n\n\
             ## Tools\n\n\
             You may use: Bash, Read, Grep, Glob tools.\n"
        )
    }
}

#[async_trait]
impl CommandHandler for PrCommentsCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let pr_number = args.trim();
        if pr_number.is_empty() || !pr_number.chars().all(|c| c.is_ascii_digit()) {
            return Err("Usage: /pr-comments <pr-number>. Please provide a valid PR number.".to_string());
        }
        let prompt = Self::build_prompt(&ctx.cwd, pr_number);
        Ok(CommandResult::Prompt(prompt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = PrCommentsCommand::meta();
        assert_eq!(meta.name, "pr-comments");
        assert!(meta.aliases.is_empty());
        assert_eq!(meta.command_type, CommandType::Prompt);
    }

    #[test]
    fn test_build_prompt() {
        let prompt = PrCommentsCommand::build_prompt("/tmp/project", "42");
        assert!(prompt.contains("PR #42"));
        assert!(prompt.contains("gh pr view 42"));
        assert!(prompt.contains("pulls/42/comments"));
        assert!(prompt.contains("issues/42/comments"));
        assert!(prompt.contains("pulls/42/reviews"));
        assert!(prompt.contains("gh repo view"));
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = PrCommentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("42", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("PR #42"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }

    #[tokio::test]
    async fn test_execute_missing_arg() {
        let cmd = PrCommentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Usage"));
    }

    #[tokio::test]
    async fn test_execute_invalid_arg() {
        let cmd = PrCommentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("not-a-number", &mut ctx).await;
        assert!(result.is_err());
    }
}
