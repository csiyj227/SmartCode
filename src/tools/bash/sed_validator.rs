/// Result of validating a sed command for safety.
#[derive(Debug, Clone, PartialEq)]
pub enum SedSafetyResult {
    Safe,
    NotSed,
    NeedsApproval(String),
    Dangerous(String),
}

/// Validate sed commands for safety.
pub struct SedValidator;

impl SedValidator {
    /// Check if a sed command is safe to execute.
    pub fn is_safe(command: &str) -> SedSafetyResult {
        let parts: Vec<&str> = command.split_whitespace().collect();
        if parts.is_empty() || parts[0] != "sed" {
            return SedSafetyResult::NotSed;
        }

        let mut has_in_place = false;
        let mut expressions = Vec::new();

        let mut i = 1;
        while i < parts.len() {
            let part = parts[i];
            if part == "-i" || part.starts_with("-i") {
                has_in_place = true;
            }
            if part == "-e" {
                if let Some(expr) = parts.get(i + 1) {
                    expressions.push(*expr);
                    i += 1;
                }
            } else if !part.starts_with('-') && i > 0 {
                // Could be the expression itself (sed 's/foo/bar/' file)
                expressions.push(part);
            }
            i += 1;
        }

        // Check for dangerous patterns in expressions
        for expr in &expressions {
            // sed with 'e' flag executes the pattern space as a command
            if Self::has_execute_flag(expr) {
                return SedSafetyResult::Dangerous(
                    "sed 'e' flag executes commands".to_string(),
                );
            }
            // 'w' flag writes to a file
            if Self::has_write_flag(expr) {
                return SedSafetyResult::NeedsApproval(
                    "sed 'w' flag writes to file".to_string(),
                );
            }
        }

        if has_in_place {
            SedSafetyResult::NeedsApproval("In-place file modification".to_string())
        } else {
            SedSafetyResult::Safe
        }
    }

    /// Check if a sed expression contains the 'e' flag (execute).
    fn has_execute_flag(expr: &str) -> bool {
        // Common pattern: s/pattern/replacement/e
        if let Some(rest) = expr.strip_prefix('s') {
            if let Some(delimiter) = rest.chars().next() {
                let parts: Vec<&str> = rest.split(delimiter).collect();
                // s/pat/rep/flags -> 4 parts (empty, pat, rep, flags)
                if parts.len() >= 4 {
                    let flags = parts[3];
                    return flags.contains('e');
                }
            }
        }
        false
    }

    /// Check if a sed expression contains the 'w' flag.
    fn has_write_flag(expr: &str) -> bool {
        if let Some(rest) = expr.strip_prefix('s') {
            if let Some(delimiter) = rest.chars().next() {
                let parts: Vec<&str> = rest.split(delimiter).collect();
                if parts.len() >= 4 {
                    let flags = parts[3];
                    return flags.contains('w');
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_not_sed() {
        assert_eq!(SedValidator::is_safe("echo hello"), SedSafetyResult::NotSed);
        assert_eq!(SedValidator::is_safe(""), SedSafetyResult::NotSed);
    }

    #[test]
    fn test_safe_sed() {
        assert_eq!(
            SedValidator::is_safe("sed s/foo/bar/ file.txt"),
            SedSafetyResult::Safe
        );
    }

    #[test]
    fn test_in_place_needs_approval() {
        match SedValidator::is_safe("sed -i s/foo/bar/ file.txt") {
            SedSafetyResult::NeedsApproval(msg) => {
                assert!(msg.contains("In-place"));
            }
            other => panic!("Expected NeedsApproval, got {:?}", other),
        }
    }

    #[test]
    fn test_execute_flag_dangerous() {
        match SedValidator::is_safe("sed -e s/foo/bar/e file.txt") {
            SedSafetyResult::Dangerous(msg) => {
                assert!(msg.contains("executes commands"));
            }
            other => panic!("Expected Dangerous, got {:?}", other),
        }
    }
}
