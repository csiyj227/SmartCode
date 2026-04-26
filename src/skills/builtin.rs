use super::definition::{SkillDefinition, SkillMode};

/// Built-in skill definitions
///
/// These skills are available without any filesystem access, matching
/// the core skill set of SmartCode.
pub struct BuiltinSkills;

impl BuiltinSkills {
    /// Return all built-in skills
    pub fn all() -> Vec<SkillDefinition> {
        vec![
            Self::commit(),
            Self::review_pr(),
            Self::simplify(),
            Self::loop_skill(),
            Self::explain(),
            Self::test(),
            Self::remember(),
            Self::update_config(),
            Self::verify(),
            Self::batch(),
            Self::stuck(),
        ]
    }

    /// Find a built-in skill by name
    pub fn find(name: &str) -> Option<SkillDefinition> {
        Self::all().into_iter().find(|s| s.name == name)
    }

    /// Get a list of all built-in skill names
    pub fn names() -> Vec<&'static str> {
        vec!["commit", "review-pr", "simplify", "loop", "explain", "test",
             "remember", "update-config", "verify", "batch", "stuck"]
    }

    /// Check if a name is a built-in skill
    pub fn is_builtin(name: &str) -> bool {
        Self::names().contains(&name)
    }

    /// /commit -- analyze changes and generate a git commit
    fn commit() -> SkillDefinition {
        SkillDefinition {
            name: "commit".to_string(),
            description: "Analyze code changes and generate a structured git commit".to_string(),
            mode: SkillMode::Inline,
            prompt_template: COMMIT_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Bash".to_string(),
                "Read".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /review-pr -- review PR changes
    fn review_pr() -> SkillDefinition {
        SkillDefinition {
            name: "review-pr".to_string(),
            description: "Review Pull Request code changes".to_string(),
            mode: SkillMode::Fork,
            prompt_template: REVIEW_PR_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Bash".to_string(),
                "Read".to_string(),
                "Grep".to_string(),
                "Glob".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /simplify -- simplify code
    fn simplify() -> SkillDefinition {
        SkillDefinition {
            name: "simplify".to_string(),
            description: "Simplify and optimize selected code".to_string(),
            mode: SkillMode::Inline,
            prompt_template: SIMPLIFY_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Read".to_string(),
                "Edit".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /loop -- loop until condition is met
    fn loop_skill() -> SkillDefinition {
        SkillDefinition {
            name: "loop".to_string(),
            description: "Loop a command until a condition is met".to_string(),
            mode: SkillMode::Inline,
            prompt_template: LOOP_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Bash".to_string(),
                "Read".to_string(),
                "Edit".to_string(),
                "Grep".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /explain -- explain code in detail
    fn explain() -> SkillDefinition {
        SkillDefinition {
            name: "explain".to_string(),
            description: "Explain code structure, logic, and design decisions".to_string(),
            mode: SkillMode::Inline,
            prompt_template: EXPLAIN_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Read".to_string(),
                "Grep".to_string(),
                "Glob".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /test -- generate tests for code
    fn test() -> SkillDefinition {
        SkillDefinition {
            name: "test".to_string(),
            description: "Generate comprehensive tests for the specified code".to_string(),
            mode: SkillMode::Inline,
            prompt_template: TEST_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Read".to_string(),
                "Edit".to_string(),
                "Bash".to_string(),
                "Grep".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /remember -- review and organize auto-memory entries
    fn remember() -> SkillDefinition {
        SkillDefinition {
            name: "remember".to_string(),
            description: "Review and organize auto-memory entries across SMARTCODE.md layers".to_string(),
            mode: SkillMode::Inline,
            prompt_template: REMEMBER_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Read".to_string(),
                "Glob".to_string(),
                "Grep".to_string(),
                "Edit".to_string(),
                "Write".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /update-config -- configure SmartCode settings
    fn update_config() -> SkillDefinition {
        SkillDefinition {
            name: "update-config".to_string(),
            description: "Configure SmartCode settings, hooks, and environment".to_string(),
            mode: SkillMode::Inline,
            prompt_template: UPDATE_CONFIG_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Read".to_string(),
                "Edit".to_string(),
                "Write".to_string(),
                "Bash".to_string(),
                "Glob".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /verify -- verify code changes
    fn verify() -> SkillDefinition {
        SkillDefinition {
            name: "verify".to_string(),
            description: "Run the application to verify code changes work correctly".to_string(),
            mode: SkillMode::Inline,
            prompt_template: VERIFY_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Bash".to_string(),
                "Read".to_string(),
                "Glob".to_string(),
                "Grep".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /batch -- apply transformation to multiple files
    fn batch() -> SkillDefinition {
        SkillDefinition {
            name: "batch".to_string(),
            description: "Apply a transformation to multiple files matching a pattern".to_string(),
            mode: SkillMode::Inline,
            prompt_template: BATCH_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Glob".to_string(),
                "Read".to_string(),
                "Edit".to_string(),
                "Grep".to_string(),
                "Bash".to_string(),
            ]),
            source_path: None,
        }
    }

    /// /stuck -- help diagnose and fix issues
    fn stuck() -> SkillDefinition {
        SkillDefinition {
            name: "stuck".to_string(),
            description: "Help diagnose and fix issues when you're stuck".to_string(),
            mode: SkillMode::Inline,
            prompt_template: STUCK_PROMPT.to_string(),
            allowed_tools: Some(vec![
                "Bash".to_string(),
                "Read".to_string(),
                "Glob".to_string(),
                "Grep".to_string(),
            ]),
            source_path: None,
        }
    }
}

// -- Prompt templates ---------------------------------------------------

const COMMIT_PROMPT: &str = r#"Please help me create a git commit. Follow these steps:

1. Run `git status` to see the current change status
2. Run `git diff --staged` and `git diff` to see specific changes
3. Run `git log --oneline -10` to reference recent commit style

After analyzing all changes:
- Determine the change type (feat/fix/refactor/docs/test/build etc.)
- Check for sensitive files (.env, credentials etc.), warn if found
- Generate a concise commit message focusing on "why" not "what"
- If there are unstaged changes, add relevant files with `git add` (never use `git add -A`)
- Execute `git commit`, appending to the message:

Co-Authored-By: SmartCode <noreply@smartcode.dev>

{{args}}"#;

const REVIEW_PR_PROMPT: &str = r#"Please review the following Pull Request's code changes. {{args}}

Follow these steps:

1. Get the PR change information:
   - Run `git diff main...HEAD` or `gh pr diff` to see the full diff
   - Run `git log main..HEAD --oneline` to see all commits

2. Review focus areas:
   - Correctness: logic errors, edge cases, null pointers
   - Security: injection vulnerabilities, hardcoded credentials, unsafe API usage
   - Performance: unnecessary loops, missing indexes, memory leaks
   - Readability: naming, comments, code structure
   - Test coverage: are critical paths tested?

3. Output format:
   ## Summary
   Brief description of what the PR does and overall assessment.

   ## Issues
   Sorted by severity (must fix > suggested > optional).

   ## Highlights
   Things done well in the code."#;

const SIMPLIFY_PROMPT: &str = r#"Please simplify the following code. {{args}}

Principles:
- Remove unnecessary abstraction layers
- Delete dead code and redundant logic
- Replace hand-written implementations with simpler standard library methods
- Keep functionality exactly the same
- Do not change public APIs
- Do not add extra features or comments

Read the relevant files first, analyze what can be simplified, then edit directly. Explain each simplification."#;

const LOOP_PROMPT: &str = r#"Please loop the following task until complete: {{args}}

Rules:
1. Run the specified command/check each iteration
2. Analyze the output to determine if the completion condition is met
3. If not complete, make necessary changes then re-check
4. Maximum 20 iterations; report current status if exceeded
5. Briefly report progress each iteration

Completion condition: command exits successfully (exit code 0) and output matches expectations."#;

const EXPLAIN_PROMPT: &str = r#"Please explain the following code in detail. {{args}}

Follow these steps:

1. Read the specified file(s) or code section
2. Identify the overall purpose and architecture
3. Explain key components:
   - Data structures and their relationships
   - Core algorithms and logic flow
   - Error handling strategy
   - Design patterns used
4. Note any dependencies or integration points
5. Highlight potential issues or areas for improvement

Output format:
## Overview
One-paragraph summary of what the code does.

## Architecture
How the pieces fit together.

## Key Components
Detailed explanation of important functions/structures.

## Design Decisions
Why certain approaches were chosen (if discernible).

## Notes
Edge cases, potential issues, or improvement suggestions."#;

const TEST_PROMPT: &str = r#"Please generate comprehensive tests for the specified code. {{args}}

Follow these steps:

1. Read the target code to understand its public API and behavior
2. Identify testable functions, methods, and edge cases
3. Generate tests covering:
   - Happy path (normal operation)
   - Edge cases (empty input, boundary values, overflow)
   - Error cases (invalid input, missing data)
   - Integration scenarios (if applicable)

Guidelines:
- Use the project's existing test framework and conventions
- Each test should have a clear, descriptive name
- Include at least 5 test cases per function/method
- Add brief comments explaining what each test verifies
- Do NOT mock unless absolutely necessary
- Run the tests after writing them to verify they pass

Place tests in the appropriate location:
- Rust: `#[cfg(test)] mod tests` in the same file
- Python: `test_*.py` file in tests/ directory
- JavaScript/TypeScript: `*.test.ts` file adjacent to source

{{args}}"#;

const REMEMBER_PROMPT: &str = r#"Review the user's memory system and help organize it.

## Steps:
1. **Gather**: Read SMARTCODE.md, SMARTCODE.local.md, and auto-memory directory (~/.smartcode/memory/ or .smartcode/memory/)
2. **Classify**: For each auto-memory entry, determine the best destination:
   - SMARTCODE.md: Team conventions, architecture, coding standards
   - SMARTCODE.local.md: Personal preferences, local paths, personal role
   - Keep in auto-memory: Working notes, uncertain patterns
3. **Clean up**: Identify duplicates, outdated entries, conflicts between layers
4. **Propose**: Present organized proposals grouped by action (promote, clean up, keep)

Ask for user approval before making any changes.
{{args}}"#;

const UPDATE_CONFIG_PROMPT: &str = r#"Help the user configure SmartCode.

## Settings locations (load order: global -> project -> local):
- ~/.smartcode/settings.json (global, user-level)
- .smartcode/settings.json (project, team-shared)
- .smartcode/settings.local.json (project, personal overrides)

## For simple settings (theme, model, language, permissions.defaultMode):
Use the Config tool directly.

## For complex settings (hooks, env vars, plugins, MCP servers):
1. Read the target settings file
2. Check for existing configuration (avoid duplicates)
3. Construct the proper JSON structure
4. Write to the appropriate file
5. Validate the result

## Hook verification flow:
1. Write hook config to settings
2. Test the command works (dry run with synthetic input)
3. Validate JSON output if applicable
4. Confirm hook fires for its event type

User request: {{args}}"#;

const VERIFY_PROMPT: &str = r#"Verify that recent code changes work correctly.

## Steps:
1. Identify what changed: run `git diff HEAD` or check recent modifications
2. Determine how to verify:
   - If tests exist: run the test suite
   - If it's a CLI tool: run it with sample inputs
   - If it's a server: start it and test endpoints
   - If it's a library: run example code or tests
3. Execute verification commands
4. Report results: PASS/FAIL with details

## Guidelines:
- Don't just run tests - actually try the feature
- Check for regressions in related functionality
- Verify both happy path and error cases
- If the change is UI-related, describe what you'd expect to see

{{args}}"#;

const BATCH_PROMPT: &str = r#"Apply a batch transformation across multiple files.

## Steps:
1. Parse the user's request to understand:
   - Which files to target (glob pattern)
   - What transformation to apply
2. Find matching files using Glob
3. For each file:
   - Read current content
   - Apply the transformation
   - Edit the file
4. Report summary: files changed, files skipped, any errors

## Safety:
- Preview changes before applying (show first 3 files)
- Ask for confirmation before bulk operations
- Skip binary files
- Respect .gitignore

User request: {{args}}"#;

const STUCK_PROMPT: &str = r#"Help the user get unstuck with their current task.

## Diagnostic steps:
1. **Understand the problem**: Ask what they were trying to do and what went wrong
2. **Check recent context**: Look at recent git changes, error logs, terminal output
3. **Common issues to check**:
   - Build errors: Run the build command, parse error messages
   - Test failures: Run tests, identify failing tests
   - Runtime errors: Check logs, environment variables
   - Dependency issues: Check lock files, versions
   - Configuration: Check settings files for issues
4. **Suggest solutions**: Provide 2-3 concrete next steps

## Tone:
- Be encouraging, not condescending
- Start with the simplest fix
- If stuck on multiple things, prioritize

{{args}}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_skills_count() {
        let skills = BuiltinSkills::all();
        assert_eq!(skills.len(), 11);
    }

    #[test]
    fn test_builtin_skill_names() {
        let skills = BuiltinSkills::all();
        let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"commit"));
        assert!(names.contains(&"review-pr"));
        assert!(names.contains(&"simplify"));
        assert!(names.contains(&"loop"));
        assert!(names.contains(&"explain"));
        assert!(names.contains(&"test"));
        assert!(names.contains(&"remember"));
        assert!(names.contains(&"update-config"));
        assert!(names.contains(&"verify"));
        assert!(names.contains(&"batch"));
        assert!(names.contains(&"stuck"));
    }

    #[test]
    fn test_find_commit() {
        let skill = BuiltinSkills::find("commit");
        assert!(skill.is_some());
        let skill = skill.unwrap();
        assert_eq!(skill.mode, SkillMode::Inline);
        assert!(skill.prompt_template.contains("git commit"));
    }

    #[test]
    fn test_find_review_pr() {
        let skill = BuiltinSkills::find("review-pr");
        assert!(skill.is_some());
        assert_eq!(skill.unwrap().mode, SkillMode::Fork);
    }

    #[test]
    fn test_find_nonexistent() {
        assert!(BuiltinSkills::find("nonexistent").is_none());
    }

    #[test]
    fn test_commit_has_allowed_tools() {
        let skill = BuiltinSkills::find("commit").unwrap();
        let tools = skill.allowed_tools.unwrap();
        assert!(tools.contains(&"Bash".to_string()));
        assert!(tools.contains(&"Read".to_string()));
    }

    #[test]
    fn test_all_have_descriptions() {
        for skill in BuiltinSkills::all() {
            assert!(!skill.description.is_empty(), "Skill {} has empty description", skill.name);
            assert!(!skill.prompt_template.is_empty(), "Skill {} has empty template", skill.name);
        }
    }

    #[test]
    fn test_templates_have_args_placeholder() {
        for skill in BuiltinSkills::all() {
            assert!(
                skill.prompt_template.contains("{{args}}"),
                "Skill {} missing {{{{args}}}} placeholder", skill.name
            );
        }
    }

    #[test]
    fn test_explain_skill() {
        let skill = BuiltinSkills::find("explain");
        assert!(skill.is_some());
        let skill = skill.unwrap();
        assert_eq!(skill.mode, SkillMode::Inline);
        assert!(skill.prompt_template.contains("explain"));
        let tools = skill.allowed_tools.unwrap();
        assert!(tools.contains(&"Read".to_string()));
        assert!(tools.contains(&"Grep".to_string()));
    }

    #[test]
    fn test_test_skill() {
        let skill = BuiltinSkills::find("test");
        assert!(skill.is_some());
        let skill = skill.unwrap();
        assert_eq!(skill.mode, SkillMode::Inline);
        assert!(skill.prompt_template.contains("test"));
        let tools = skill.allowed_tools.unwrap();
        assert!(tools.contains(&"Bash".to_string()));
        assert!(tools.contains(&"Edit".to_string()));
    }

    #[test]
    fn test_names_list() {
        let names = BuiltinSkills::names();
        assert_eq!(names.len(), 11);
        assert!(names.contains(&"commit"));
        assert!(names.contains(&"explain"));
        assert!(names.contains(&"test"));
        assert!(names.contains(&"remember"));
        assert!(names.contains(&"update-config"));
        assert!(names.contains(&"verify"));
        assert!(names.contains(&"batch"));
        assert!(names.contains(&"stuck"));
    }

    #[test]
    fn test_is_builtin() {
        assert!(BuiltinSkills::is_builtin("commit"));
        assert!(BuiltinSkills::is_builtin("review-pr"));
        assert!(BuiltinSkills::is_builtin("explain"));
        assert!(BuiltinSkills::is_builtin("test"));
        assert!(BuiltinSkills::is_builtin("remember"));
        assert!(BuiltinSkills::is_builtin("update-config"));
        assert!(BuiltinSkills::is_builtin("verify"));
        assert!(BuiltinSkills::is_builtin("batch"));
        assert!(BuiltinSkills::is_builtin("stuck"));
        assert!(!BuiltinSkills::is_builtin("nonexistent"));
        assert!(!BuiltinSkills::is_builtin(""));
    }

    #[test]
    fn test_all_skills_have_source_path_none() {
        for skill in BuiltinSkills::all() {
            assert!(skill.source_path.is_none(), "Built-in skill {} should have no source_path", skill.name);
        }
    }

    #[test]
    fn test_review_pr_has_grep_tool() {
        let skill = BuiltinSkills::find("review-pr").unwrap();
        let tools = skill.allowed_tools.unwrap();
        assert!(tools.contains(&"Grep".to_string()));
        assert!(tools.contains(&"Glob".to_string()));
    }
}
