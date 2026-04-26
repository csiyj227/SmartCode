//! 保留快捷键定义

use super::types::KeySequence;

/// 保留的快捷键（不可被用户覆盖）
pub fn reserved_keys() -> Vec<KeySequence> {
    vec![
        // Ctrl+C — 始终用于取消/中断
        KeySequence::ctrl('c'),
        // Ctrl+D — 始终用于退出
        KeySequence::ctrl('d'),
        // Ctrl+Z — 挂起（系统信号）
        KeySequence::ctrl('z'),
    ]
}

/// 检查键序列是否为保留快捷键
pub fn is_reserved(seq: &KeySequence) -> bool {
    reserved_keys().contains(seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;

    #[test]
    fn test_ctrl_c_is_reserved() {
        assert!(is_reserved(&KeySequence::ctrl('c')));
    }

    #[test]
    fn test_ctrl_d_is_reserved() {
        assert!(is_reserved(&KeySequence::ctrl('d')));
    }

    #[test]
    fn test_normal_key_not_reserved() {
        assert!(!is_reserved(&KeySequence::simple(KeyCode::Char('a'))));
    }
}
