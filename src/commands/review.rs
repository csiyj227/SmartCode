//! `/review` command -- review code changes (local diff or PR)
//!
//! Builds a prompt that instructs the LLM to analyze code changes for
//! correctness, security, performance, readability, and test coverage.

use async_trait::async_trait;
use super::types::*;

/// Code review command
pub struct ReviewCommand;

impl ReviewCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "review",
            aliases: &["cr"],
            description: "Review code changes (local diff or PR)",
            usage: "/review [pr-number|branch]",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Build the review prompt based on the argument type.
    fn build_prompt(cwd: &str, args: &str) -> String {
        let diff_instructions = if args.is_empty() || args == "local" {
            format!(
                "## Obtaining the diff\n\n\
                 1. Run `git diff HEAD` in `{cwd}` to get uncommitted changes.\n\
                 2. If the diff is empty (no uncommitted changes), run `git diff HEAD~1` to review the last commit.\n\
                 3. Also run `git status` to see which files are affected.\n"
            )
        } else if args.chars().all(|c| c.is_ascii_digit()) {
            format!(
                "## Obtaining the diff\n\n\
                 1. Run `gh pr view {args} --json title,body,baseRefName,headRefName` in `{cwd}` to get PR metadata.\n\
                 2. Run `gh pr diff {args}` to get the full diff.\n\
                 3. Display the PR title and description before your analysis.\n"
            )
        } else {
            format!(
                "## Obtaining the diff\n\n\
                 1. Run `git diff {args}...HEAD` in `{cwd}` to get the diff between branch `{args}` and HEAD.\n\
                 2. Also run `git log --oneline {args}...HEAD` to see the commits being reviewed.\n"
            )
        };

        format!(
            "Review the code changes for the project at `{cwd}`.\n\n\
             {diff_instructions}\n\
             ## Analysis\n\n\
             After obtaining the diff, analyze the changes for the following criteria:\n\n\
             1. **Correctness** -- Are there logic errors, off-by-one mistakes, null/None dereferences, \
                or incorrect assumptions?\n\
             2. **Security** -- Are there injection risks, authentication/authorization gaps, \
                sensitive data exposure, or unsafe operations?\n\
             3. **Performance** -- Are there unnecessary allocations, O(n^2) loops, missing indexes, \
                or blocking calls in async code?\n\
             4. **Readability** -- Is the code clear and well-structured? Are names meaningful? \
                Are complex sections documented?\n\
             5. **Test coverage** -- Are new code paths tested? Are edge cases covered? \
                Are existing tests still valid?\n\n\
             ## Tools\n\n\
             You may use: Bash, Read, Grep, Glob tools to explore the codebase for additional context \
             when needed (e.g., understanding interfaces, checking test files, reading related code).\n\n\
             ## Output format\n\n\
             For each finding, use this format:\n\n\
             ```\n\
             [SEVERITY] Category -- File:Line\n\
             Description of the issue.\n\
             Suggestion: How to fix it.\n\
             ```\n\n\
             Severity levels:\n\
             - **Critical** -- Must fix before merge. Bugs, security vulnerabilities, data loss risks.\n\
             - **Warning** -- Should fix. Performance issues, error handling gaps, potential edge cases.\n\
             - **Suggestion** -- Nice to have. Style improvements, refactoring opportunities.\n\
             - **Note** -- Informational. Observations, questions, or praise for good patterns.\n\n\
             ## Focus areas\n\n\
             Pay special attention to:\n\
             - Bug potential (race conditions, error handling, boundary conditions)\n\
             - Security risks (input validation, authentication, data exposure)\n\
             - Performance issues (unnecessary work, poor algorithmic choices)\n\
             - Code style (consistency with the rest of the codebase)\n\
             - Missing tests (new logic without corresponding tests)\n\n\
             ## Summary\n\n\
             End with a summary section that includes:\n\
             - Overall assessment (approve, request changes, or needs discussion)\n\
             - Count of findings by severity\n\
             - Key risks or blockers\n"
        )
    }
}

#[async_trait]
impl CommandHandler for ReviewCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        let prompt = Self::build_prompt(&ctx.cwd, args);
        Ok(CommandResult::Prompt(prompt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ReviewCommand::meta();
        assert_eq!(meta.name, "review");
        assert_eq!(meta.aliases, &["cr"]);
        assert_eq!(meta.command_type, CommandType::Prompt);
    }

    #[test]
    fn test_build_prompt_local() {
        let prompt = ReviewCommand::build_prompt("/tmp/project", "");
        assert!(prompt.contains("git diff HEAD"));
        assert!(prompt.contains("git diff HEAD~1"));
        assert!(prompt.contains("Correctness"));
        assert!(prompt.contains("Security"));
        assert!(prompt.contains("Critical"));
    }

    #[test]
    fn test_build_prompt_local_explicit() {
        let prompt = ReviewCommand::build_prompt("/tmp/project", "local");
        assert!(prompt.contains("git diff HEAD"));
    }

    #[test]
    fn test_build_prompt_pr_number() {
        let prompt = ReviewCommand::build_prompt("/tmp/project", "42");
        assert!(prompt.contains("gh pr view 42"));
        assert!(prompt.contains("gh pr diff 42"));
    }

    #[test]
    fn test_build_prompt_branch() {
        let prompt = ReviewCommand::build_prompt("/tmp/project", "main");
        assert!(prompt.contains("git diff main...HEAD"));
        assert!(prompt.contains("git log --oneline main...HEAD"));
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = ReviewCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("git diff HEAD"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }

    #[tokio::test]
    async fn test_execute_with_pr_arg() {
        let cmd = ReviewCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("123", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("gh pr diff 123"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
