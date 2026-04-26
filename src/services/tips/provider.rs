//! 提示提供器
//!
//! 管理上下文提示的选择和展示逻辑。

use std::collections::HashSet;

/// 提示条目
pub struct Tip {
    /// 提示 ID
    pub id: usize,
    /// 提示文本
    pub text: String,
    /// 提示分类
    pub category: TipCategory,
    /// 最小使用次数（满足后才展示）
    pub min_usage_count: usize,
}

/// 提示分类
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TipCategory {
    /// 新手提示
    Beginner,
    /// 工作流提示
    Workflow,
    /// 快捷操作
    Shortcut,
    /// 高级技巧
    Advanced,
}

impl std::fmt::Display for TipCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TipCategory::Beginner => write!(f, "Beginner"),
            TipCategory::Workflow => write!(f, "Workflow"),
            TipCategory::Shortcut => write!(f, "Shortcut"),
            TipCategory::Advanced => write!(f, "Advanced"),
        }
    }
}

/// 上下文提示提供器
pub struct TipProvider {
    /// 所有可用提示
    tips: Vec<Tip>,
    /// 已展示的提示 ID 集合
    shown: HashSet<usize>,
}

impl TipProvider {
    /// 创建带内置提示的提供器
    pub fn new() -> Self {
        let tips = vec![
            Tip {
                id: 1,
                text: "使用 /compact 命令可以压缩对话历史，释放上下文空间。".into(),
                category: TipCategory::Beginner,
                min_usage_count: 0,
            },
            Tip {
                id: 2,
                text: "使用 Shift+Tab 可以在多行输入模式和单行模式之间切换。".into(),
                category: TipCategory::Shortcut,
                min_usage_count: 0,
            },
            Tip {
                id: 3,
                text: "使用 /model 命令可以在不同 LLM 之间切换。".into(),
                category: TipCategory::Beginner,
                min_usage_count: 2,
            },
            Tip {
                id: 4,
                text: "使用 /memory 命令保存重要信息，下次会话可自动加载。".into(),
                category: TipCategory::Workflow,
                min_usage_count: 3,
            },
            Tip {
                id: 5,
                text: "在提示词中使用 @filename 可以自动将文件内容加入上下文。".into(),
                category: TipCategory::Shortcut,
                min_usage_count: 1,
            },
            Tip {
                id: 6,
                text: "使用 /config 可以自定义工具权限和行为偏好。".into(),
                category: TipCategory::Workflow,
                min_usage_count: 5,
            },
            Tip {
                id: 7,
                text: "配置 MCP 服务器可以扩展工具能力，例如数据库查询、API 调用等。".into(),
                category: TipCategory::Advanced,
                min_usage_count: 10,
            },
            Tip {
                id: 8,
                text: "使用 SMARTCODE.md 文件定义项目级别的指令和约定。".into(),
                category: TipCategory::Workflow,
                min_usage_count: 3,
            },
            Tip {
                id: 9,
                text: "工具调用支持并行执行，多个只读操作会自动并行处理。".into(),
                category: TipCategory::Advanced,
                min_usage_count: 8,
            },
            Tip {
                id: 10,
                text: "使用 Escape 键可以中断正在进行的 AI 响应。".into(),
                category: TipCategory::Beginner,
                min_usage_count: 0,
            },
        ];

        Self {
            tips,
            shown: HashSet::new(),
        }
    }

    /// 获取适合当前使用次数的提示
    ///
    /// 返回一个尚未展示过的、满足最小使用次数要求的提示。
    pub fn get_tip(&mut self, usage_count: usize) -> Option<&Tip> {
        let shown = &self.shown;
        let tip_idx = self.tips.iter().position(|tip| {
            !shown.contains(&tip.id) && usage_count >= tip.min_usage_count
        });

        if let Some(idx) = tip_idx {
            let tip_id = self.tips[idx].id;
            self.shown.insert(tip_id);
            Some(&self.tips[idx])
        } else {
            None
        }
    }

    /// 手动标记提示为已展示
    pub fn mark_shown(&mut self, tip_id: usize) {
        self.shown.insert(tip_id);
    }

    /// 获取已展示的提示数
    pub fn shown_count(&self) -> usize {
        self.shown.len()
    }

    /// 获取总提示数
    pub fn total_count(&self) -> usize {
        self.tips.len()
    }

    /// 重置已展示状态
    pub fn reset(&mut self) {
        self.shown.clear();
    }
}

impl Default for TipProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_provider() {
        let provider = TipProvider::new();
        assert!(provider.total_count() >= 5);
        assert_eq!(provider.shown_count(), 0);
    }

    #[test]
    fn test_get_tip_beginner() {
        let mut provider = TipProvider::new();
        let tip = provider.get_tip(0);
        assert!(tip.is_some());
        // 使用次数为 0 时应该得到 min_usage_count=0 的提示
        assert_eq!(tip.unwrap().min_usage_count, 0);
    }

    #[test]
    fn test_get_tip_progressive() {
        let mut provider = TipProvider::new();
        // 获取多个提示，应该都是不同的
        let mut seen_ids = HashSet::new();
        for _ in 0..5 {
            if let Some(tip) = provider.get_tip(100) {
                assert!(seen_ids.insert(tip.id), "应该获取不同的提示");
            }
        }
    }

    #[test]
    fn test_get_tip_respects_min_usage() {
        let mut provider = TipProvider::new();
        // 使用次数为 0 时不应该获取需要高使用次数的提示
        let mut ids = Vec::new();
        while let Some(tip) = provider.get_tip(0) {
            assert_eq!(
                tip.min_usage_count, 0,
                "使用次数为0时只应获取初级提示"
            );
            ids.push(tip.id);
            if ids.len() > 20 {
                break;
            }
        }
    }

    #[test]
    fn test_mark_shown() {
        let mut provider = TipProvider::new();
        provider.mark_shown(1);
        provider.mark_shown(2);
        assert_eq!(provider.shown_count(), 2);

        // 已标记的提示不应再次返回
        let tip = provider.get_tip(0);
        if let Some(t) = tip {
            assert_ne!(t.id, 1);
            assert_ne!(t.id, 2);
        }
    }

    #[test]
    fn test_exhausted_tips() {
        let mut provider = TipProvider::new();
        let total = provider.total_count();
        // 标记所有提示为已展示
        for i in 1..=total {
            provider.mark_shown(i);
        }
        assert!(provider.get_tip(100).is_none());
    }

    #[test]
    fn test_reset() {
        let mut provider = TipProvider::new();
        provider.get_tip(0);
        provider.get_tip(0);
        assert!(provider.shown_count() > 0);
        provider.reset();
        assert_eq!(provider.shown_count(), 0);
    }

    #[test]
    fn test_category_display() {
        assert_eq!(TipCategory::Beginner.to_string(), "Beginner");
        assert_eq!(TipCategory::Advanced.to_string(), "Advanced");
    }
}
