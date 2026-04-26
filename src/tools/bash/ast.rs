/// Simple AST for analyzing bash commands.
#[derive(Debug, Clone)]
pub enum BashNode {
    Simple {
        command: String,
        args: Vec<String>,
    },
    Pipeline(Vec<BashNode>),
    And(Box<BashNode>, Box<BashNode>),
    Or(Box<BashNode>, Box<BashNode>),
    Sequence(Vec<BashNode>),
    Subshell(Box<BashNode>),
    Redirect {
        node: Box<BashNode>,
        target: String,
        mode: RedirectMode,
    },
}

#[derive(Debug, Clone)]
pub enum RedirectMode {
    Stdout,
    Stderr,
    Append,
    Input,
}

/// Parse a bash command string into an AST.
pub fn parse_bash_command(cmd: &str) -> BashNode {
    let trimmed = cmd.trim();

    // Check for && chains
    if let Some((left, right)) = split_on_operator(trimmed, "&&") {
        return BashNode::And(
            Box::new(parse_bash_command(left)),
            Box::new(parse_bash_command(right)),
        );
    }

    // Check for || chains
    if let Some((left, right)) = split_on_operator(trimmed, "||") {
        return BashNode::Or(
            Box::new(parse_bash_command(left)),
            Box::new(parse_bash_command(right)),
        );
    }

    // Check for semicolons
    if let Some((left, right)) = split_on_operator(trimmed, ";") {
        let mut nodes = vec![parse_bash_command(left)];
        // Flatten sequential nodes
        match parse_bash_command(right) {
            BashNode::Sequence(mut inner) => nodes.append(&mut inner),
            other => nodes.push(other),
        }
        return BashNode::Sequence(nodes);
    }

    // Check for pipe (must come after && and || to avoid matching those)
    if let Some((left, right)) = split_on_operator(trimmed, "|") {
        let mut nodes = vec![parse_bash_command(left)];
        match parse_bash_command(right) {
            BashNode::Pipeline(mut inner) => nodes.append(&mut inner),
            other => nodes.push(other),
        }
        return BashNode::Pipeline(nodes);
    }

    // Simple command
    let parts = shell_split(trimmed);
    if parts.is_empty() {
        BashNode::Simple {
            command: String::new(),
            args: vec![],
        }
    } else {
        BashNode::Simple {
            command: parts[0].clone(),
            args: parts[1..].to_vec(),
        }
    }
}

fn split_on_operator<'a>(input: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;
    let op_bytes = op.as_bytes();
    let input_bytes = input.as_bytes();

    if input_bytes.len() < op_bytes.len() {
        return None;
    }

    let mut i = 0;
    while i <= input_bytes.len() - op_bytes.len() {
        if escape_next {
            escape_next = false;
            i += 1;
            continue;
        }

        let ch = input_bytes[i] as char;
        match ch {
            '\\' if !in_single_quote => {
                escape_next = true;
                i += 1;
                continue;
            }
            '\'' if !in_double_quote => {
                in_single_quote = !in_single_quote;
                i += 1;
                continue;
            }
            '"' if !in_single_quote => {
                in_double_quote = !in_double_quote;
                i += 1;
                continue;
            }
            _ => {}
        }

        if !in_single_quote && !in_double_quote && &input_bytes[i..i + op_bytes.len()] == op_bytes {
            // For "|", make sure we're not matching "||"
            if op == "|" {
                if i + 1 < input_bytes.len() && input_bytes[i + 1] == b'|' {
                    i += 1;
                    continue;
                }
                // Also check we're not part of "||" (looking back)
                if i > 0 && input_bytes[i - 1] == b'|' {
                    i += 1;
                    continue;
                }
            }
            let left = &input[..i];
            let right = &input[i + op_bytes.len()..];
            if !left.trim().is_empty() && !right.trim().is_empty() {
                return Some((left.trim(), right.trim()));
            }
        }

        i += 1;
    }
    None
}

/// Split a shell command into tokens, respecting quotes.
pub fn shell_split(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut escape_next = false;

    for ch in input.chars() {
        if escape_next {
            current.push(ch);
            escape_next = false;
            continue;
        }
        match ch {
            '\\' if !in_single_quote => escape_next = true,
            '\'' if !in_double_quote => in_single_quote = !in_single_quote,
            '"' if !in_single_quote => in_double_quote = !in_double_quote,
            ' ' | '\t' if !in_single_quote && !in_double_quote => {
                if !current.is_empty() {
                    tokens.push(current.clone());
                    current.clear();
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Extract the root command from a potentially complex command.
pub fn extract_root_command(cmd: &str) -> Option<String> {
    match parse_bash_command(cmd) {
        BashNode::Simple { command, .. } => {
            if command.is_empty() {
                None
            } else {
                Some(command)
            }
        }
        BashNode::Pipeline(nodes) => {
            if let Some(BashNode::Simple { command, .. }) = nodes.first() {
                Some(command.clone())
            } else {
                None
            }
        }
        BashNode::And(left, _) | BashNode::Or(left, _) => {
            if let BashNode::Simple { command, .. } = *left {
                Some(command)
            } else {
                None
            }
        }
        BashNode::Sequence(nodes) => {
            if let Some(BashNode::Simple { command, .. }) = nodes.first() {
                Some(command.clone())
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_command() {
        let node = parse_bash_command("ls -la");
        match node {
            BashNode::Simple { command, args } => {
                assert_eq!(command, "ls");
                assert_eq!(args, vec!["-la"]);
            }
            _ => panic!("Expected simple command"),
        }
    }

    #[test]
    fn test_pipeline() {
        let node = parse_bash_command("ls | grep foo");
        match node {
            BashNode::Pipeline(nodes) => {
                assert_eq!(nodes.len(), 2);
            }
            _ => panic!("Expected pipeline"),
        }
    }

    #[test]
    fn test_and_chain() {
        let node = parse_bash_command("cd /tmp && ls");
        match node {
            BashNode::And(left, right) => {
                if let BashNode::Simple { command, .. } = *left {
                    assert_eq!(command, "cd");
                } else {
                    panic!("Expected simple left");
                }
                if let BashNode::Simple { command, .. } = *right {
                    assert_eq!(command, "ls");
                } else {
                    panic!("Expected simple right");
                }
            }
            _ => panic!("Expected And node"),
        }
    }

    #[test]
    fn test_or_chain() {
        let node = parse_bash_command("test -f file || echo missing");
        match node {
            BashNode::Or(_, _) => {}
            _ => panic!("Expected Or node"),
        }
    }

    #[test]
    fn test_shell_split_quotes() {
        let tokens = shell_split(r#"echo "hello world" foo"#);
        assert_eq!(tokens, vec!["echo", "hello world", "foo"]);
    }

    #[test]
    fn test_shell_split_single_quotes() {
        let tokens = shell_split("echo 'hello world' bar");
        assert_eq!(tokens, vec!["echo", "hello world", "bar"]);
    }

    #[test]
    fn test_shell_split_escaped() {
        let tokens = shell_split(r"echo hello\ world");
        assert_eq!(tokens, vec!["echo", "hello world"]);
    }

    #[test]
    fn test_extract_root_simple() {
        assert_eq!(extract_root_command("ls -la"), Some("ls".to_string()));
    }

    #[test]
    fn test_extract_root_pipeline() {
        assert_eq!(
            extract_root_command("cat file | grep foo"),
            Some("cat".to_string())
        );
    }

    #[test]
    fn test_extract_root_and() {
        assert_eq!(
            extract_root_command("cd /tmp && ls"),
            Some("cd".to_string())
        );
    }

    #[test]
    fn test_extract_root_empty() {
        assert_eq!(extract_root_command(""), None);
    }
}
