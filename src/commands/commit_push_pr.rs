//! `/commit-push-pr` command -- commit, push, and create a pull request
//!
//! Builds a prompt that instructs the LLM to commit changes, push the branch,
//! and create a GitHub pull request in one workflow.

use async_trait::async_trait;
use super::types::*;

/// Commit, push, and create PR command
pub struct CommitPushPrCommand;

impl CommitPushPrCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "commit-push-pr",
            aliases: &["cpp", "pr"],
            description: "Commit, push, and create a pull request",
            usage: "/commit-push-pr [PR title hint]",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Build the prompt for the full commit-push-PR workflow.
    fn build_prompt(cwd: &str, hint: &str) -> String {
        let mut prompt = format!(
            "Perform a full commit, push, and pull request workflow for the project at `{cwd}`.\n\n\
             ## Steps\n\n\
             ### 1. Check branch state\n\n\
             - Run `git branch --show-current` to get the current branch.\n\
             - If on `main` or `master`, create a new descriptive branch:\n\
               - Analyze the changes to pick a meaningful branch name\n\
               - Run `git checkout -b <branch-name>`\n\
             - Detect the default branch: `git remote show origin | grep 'HEAD branch'`\n\n\
             ### 2. Commit changes\n\n\
             - Run `git status` (do NOT use -uall flag) to see changes.\n\
             - Run `git diff` and `git diff --staged` to review changes.\n\
             - Run `git log --oneline -10` for recent commit style.\n\
             - Stage specific files (`git add <files>`, never `git add -A` or `git add .`).\n\
             - Do NOT stage files that may contain secrets (.env, credentials, etc.).\n\
             - Create the commit with a HEREDOC:\n\
               ```\n\
               git commit -m \"$(cat <<'EOF'\n\
               Your commit message here.\n\
               \n\
               Co-Authored-By: SmartCode <noreply@smartcode.dev>\n\
               EOF\n\
               )\"\n\
               ```\n\
             - NEVER amend unless explicitly asked.\n\n\
             ### 3. Push to remote\n\n\
             - Push with upstream tracking: `git push -u origin <branch-name>`\n\n\
             ### 4. Create pull request\n\n\
             - Use `gh pr create` with a HEREDOC body:\n\
               ```\n\
               gh pr create --title \"<short title under 70 chars>\" --body \"$(cat <<'EOF'\n\
               ## Summary\n\
               - <1-3 bullet points describing the changes>\n\
               \n\
               ## Test plan\n\
               - [ ] <testing checklist items>\n\
               \n\
               Generated with SmartCode\n\
               EOF\n\
               )\"\n\
               ```\n\
             - Keep the PR title short (under 70 characters).\n\
             - Use the body for details, not the title.\n\
             - Return the PR URL when done.\n\n\
             ## Rules\n\n\
             - NEVER force push (`git push --force`)\n\
             - NEVER push to main/master directly\n\
             - NEVER skip pre-commit hooks (no `--no-verify`)\n\
             - NEVER amend unless explicitly asked\n\
             - Only use Bash with git and gh commands\n"
        );

        if !hint.is_empty() {
            prompt.push_str(&format!(
                "\n## User hint\n\nThe user provided this guidance: {}\n",
                hint
            ));
        }

        prompt
    }
}

#[async_trait]
impl CommandHandler for CommitPushPrCommand {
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
        let meta = CommitPushPrCommand::meta();
        assert_eq!(meta.name, "commit-push-pr");
        assert_eq!(meta.aliases, &["cpp", "pr"]);
        assert_eq!(meta.command_type, CommandType::Prompt);
    }

    #[test]
    fn test_build_prompt_basic() {
        let prompt = CommitPushPrCommand::build_prompt("/tmp/project", "");
        assert!(prompt.contains("git status"));
        assert!(prompt.contains("git push -u origin"));
        assert!(prompt.contains("gh pr create"));
        assert!(prompt.contains("Co-Authored-By: SmartCode"));
        assert!(prompt.contains("Summary"));
        assert!(prompt.contains("Test plan"));
        assert!(prompt.contains("NEVER force push"));
        assert!(!prompt.contains("User hint"));
    }

    #[test]
    fn test_build_prompt_with_hint() {
        let prompt = CommitPushPrCommand::build_prompt("/tmp/project", "add auth feature");
        assert!(prompt.contains("User hint"));
        assert!(prompt.contains("add auth feature"));
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = CommitPushPrCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("gh pr create"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }

    #[tokio::test]
    async fn test_execute_with_args() {
        let cmd = CommitPushPrCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("fix bug", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("fix bug"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
