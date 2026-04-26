//! `/commit` command -- analyze changes and create a git commit
//!
//! Builds a prompt that instructs the LLM to inspect git status/diff,
//! draft a commit message, and create a commit with proper attribution.

use async_trait::async_trait;
use super::types::*;

/// Git commit command
pub struct CommitCommand;

impl CommitCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "commit",
            aliases: &["ci"],
            description: "Analyze changes and create a git commit",
            usage: "/commit [message hint]",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Build the prompt for commit generation.
    fn build_prompt(cwd: &str, hint: &str) -> String {
        let mut prompt = format!(
            "Create a git commit for the project at `{cwd}`.\n\n\
             ## Steps\n\n\
             1. Run `git status` in `{cwd}` to see all changed files (do NOT use the -uall flag).\n\
             2. Run `git diff` to see unstaged changes and `git diff --staged` to see staged changes.\n\
             3. Run `git log --oneline -10` to see recent commit message style.\n\
             4. Analyze all changes (both staged and unstaged) and draft a concise commit message:\n\
                - Summarize the nature of changes (new feature, bug fix, refactoring, docs, etc.)\n\
                - Focus on the \"why\" not the \"what\"\n\
                - Follow the style of recent commits in the repository\n\
                - Keep the summary line under 72 characters\n\
             5. Stage relevant files (prefer `git add <specific files>` over `git add -A`)\n\
                - Do NOT stage files that may contain secrets (.env, credentials.json, etc.)\n\
             6. Create the commit using a HEREDOC for safe formatting:\n\
                ```\n\
                git commit -m \"$(cat <<'EOF'\n\
                Your commit message here.\n\
                \n\
                Co-Authored-By: SmartCode <noreply@smartcode.dev>\n\
                EOF\n\
                )\"\n\
                ```\n\
             7. Run `git status` after committing to verify success.\n\n\
             ## Rules\n\n\
             - NEVER amend an existing commit unless the user explicitly asks for it\n\
             - NEVER use `git add -A` or `git add .` — always add specific files\n\
             - NEVER commit files that likely contain secrets\n\
             - If there are no changes to commit, report that and do nothing\n\
             - Always append `Co-Authored-By: SmartCode <noreply@smartcode.dev>` to the commit message\n\
             - Only use Bash with git commands\n"
        );

        if !hint.is_empty() {
            prompt.push_str(&format!(
                "\n## User hint\n\nThe user provided this guidance for the commit message: {}\n",
                hint
            ));
        }

        prompt
    }
}

#[async_trait]
impl CommandHandler for CommitCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let hint = args.trim();
        let prompt = Self::build_prompt(&ctx.cwd, hint);
        Ok(CommandResult::Prompt(prompt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = CommitCommand::meta();
        assert_eq!(meta.name, "commit");
        assert_eq!(meta.aliases, &["ci"]);
        assert_eq!(meta.command_type, CommandType::Prompt);
    }

    #[test]
    fn test_build_prompt_basic() {
        let prompt = CommitCommand::build_prompt("/tmp/project", "");
        assert!(prompt.contains("git status"));
        assert!(prompt.contains("git diff"));
        assert!(prompt.contains("git log --oneline"));
        assert!(prompt.contains("Co-Authored-By: SmartCode"));
        assert!(prompt.contains("HEREDOC"));
        assert!(prompt.contains("NEVER amend"));
        assert!(!prompt.contains("User hint"));
    }

    #[test]
    fn test_build_prompt_with_hint() {
        let prompt = CommitCommand::build_prompt("/tmp/project", "fix login bug");
        assert!(prompt.contains("User hint"));
        assert!(prompt.contains("fix login bug"));
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = CommitCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("git commit"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }

    #[tokio::test]
    async fn test_execute_with_args() {
        let cmd = CommitCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("add new feature", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("add new feature"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
