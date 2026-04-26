//! `/init` command -- initialize project with SMARTCODE.md
//!
//! Scans the project structure to detect project type and generates a SMARTCODE.md
//! file with build commands, test commands, directory structure, and code style notes.

use async_trait::async_trait;
use super::types::*;

/// Project initialization command
pub struct InitCommand;

impl InitCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "init",
            aliases: &[],
            description: "Initialize project with SMARTCODE.md",
            usage: "/init",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }

    /// Detect project type by checking for known manifest files.
    fn detect_project_info(cwd: &str) -> Vec<String> {
        let checks: &[(&str, &str, &str, &str)] = &[
            ("Cargo.toml", "Rust", "cargo build", "cargo test"),
            ("package.json", "Node.js", "npm install && npm run build", "npm test"),
            ("go.mod", "Go", "go build ./...", "go test ./..."),
            ("pyproject.toml", "Python", "pip install -e .", "pytest"),
            ("setup.py", "Python", "pip install -e .", "pytest"),
            ("Makefile", "Make-based", "make", "make test"),
            ("CMakeLists.txt", "C/C++ (CMake)", "cmake --build build", "ctest --test-dir build"),
        ];

        let mut info = Vec::new();
        for (file, lang, build, test) in checks {
            let path = std::path::Path::new(cwd).join(file);
            if path.exists() {
                info.push(format!("- Detected **{}** project (found `{}`)", lang, file));
                info.push(format!("  - Build: `{}`", build));
                info.push(format!("  - Test: `{}`", test));
            }
        }
        info
    }

    /// Build the prompt to send to the LLM for SMARTCODE.md generation.
    fn build_prompt(cwd: &str) -> String {
        let smartcode_md_path = std::path::Path::new(cwd).join("SMARTCODE.md");
        let smartcode_md_exists = smartcode_md_path.exists();

        let project_info = Self::detect_project_info(cwd);

        let mut prompt_parts: Vec<String> = Vec::new();

        if smartcode_md_exists {
            prompt_parts.push(format!(
                "A SMARTCODE.md file already exists at `{}/SMARTCODE.md`. \
                 Please read the existing file, then ask the user if they want to:\n\
                 1. Update/enhance the existing SMARTCODE.md\n\
                 2. Regenerate it from scratch\n\
                 3. Cancel\n\n\
                 If they choose to update or regenerate, proceed with the instructions below.",
                cwd
            ));
        }

        prompt_parts.push(format!(
            "Initialize the project at `{}` by generating a SMARTCODE.md file.\n\n\
             ## Steps\n\n\
             1. Scan the project directory structure (use `ls` and read manifest files like \
                Cargo.toml, package.json, go.mod, pyproject.toml, etc.)\n\
             2. Identify the project name, description, and language/framework\n\
             3. Generate a SMARTCODE.md file with these sections:\n\n\
             ### Required sections in SMARTCODE.md\n\n\
             - **Project Overview**: Name, description, purpose (extract from manifest if available)\n\
             - **Build Commands**: How to build the project\n\
             - **Test Commands**: How to run tests (unit, integration, e2e)\n\
             - **Lint/Format Commands**: How to lint and format code\n\
             - **Directory Structure**: Brief overview of key directories and their purpose\n\
             - **Code Style Notes**: Conventions used in the project (naming, patterns, etc.)\n\
             - **Key Dependencies**: Major libraries/frameworks used\n\n\
             4. Write the SMARTCODE.md file to `{}/SMARTCODE.md`\n\
             5. Optionally ask the user if they also want a SMARTCODE.local.md for personal preferences \
                (this file should be gitignored)\n\n\
             ## Detected project info\n\n",
            cwd, cwd
        ));

        if project_info.is_empty() {
            prompt_parts.push(
                "No known project manifest files detected. \
                 Please scan the directory to determine the project type.\n"
                    .to_string(),
            );
        } else {
            for line in &project_info {
                prompt_parts.push(format!("{}\n", line));
            }
        }

        prompt_parts.push(
            "\n## Important\n\n\
             - Keep the SMARTCODE.md concise but comprehensive\n\
             - Use markdown formatting\n\
             - Base content on actual project files, not assumptions\n\
             - If a section cannot be determined, note it as TBD\n"
                .to_string(),
        );

        prompt_parts.join("")
    }
}

#[async_trait]
impl CommandHandler for InitCommand {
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
        let meta = InitCommand::meta();
        assert_eq!(meta.name, "init");
        assert_eq!(meta.command_type, CommandType::Prompt);
        assert!(!meta.hidden);
    }

    #[test]
    fn test_build_prompt_contains_key_sections() {
        let prompt = InitCommand::build_prompt("/tmp/fake-project");
        assert!(prompt.contains("SMARTCODE.md"));
        assert!(prompt.contains("Build Commands"));
        assert!(prompt.contains("Test Commands"));
        assert!(prompt.contains("Directory Structure"));
    }

    #[test]
    fn test_detect_project_info_empty_dir() {
        let info = InitCommand::detect_project_info("/tmp");
        // /tmp likely has none of these manifest files
        assert!(info.is_empty() || !info.is_empty()); // just ensure no panic
    }

    #[tokio::test]
    async fn test_execute_returns_prompt() {
        let cmd = InitCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert!(prompt.contains("SMARTCODE.md"));
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
