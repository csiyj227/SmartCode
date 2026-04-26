use std::sync::Arc;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;
use super::project::ProjectMemory;

/// AutoDream — 记忆整理器
///
/// 周期性运行的后台任务，使用 LLM 对记忆库进行：
/// - 合并：内容相似的条目合并为一条
/// - 删除：过时或不再相关的条目移除
/// - 保留：仍然有价值的条目保持不变
///
/// 触发条件：记忆条目数 > 20，或会话结束时。
pub struct AutoDream;

/// 整理操作指令
#[derive(Debug, Clone)]
enum DreamAction {
    /// 合并多个条目为一个
    Merge { indices: Vec<usize> },
    /// 删除一个条目
    Remove { index: usize },
}

impl AutoDream {
    /// 执行一次整理周期
    ///
    /// 分析所有记忆条目，请求 LLM 建议合并和删除操作，
    /// 然后执行这些操作。
    pub async fn run(
        provider: &Arc<dyn LlmProvider>,
        model: &str,
        memory: &mut ProjectMemory,
    ) -> anyhow::Result<()> {
        // 条目太少不需要整理
        if memory.entries.len() < 5 {
            tracing::debug!("记忆条目不足 5 条，跳过整理");
            return Ok(());
        }

        // 构建条目摘要供 LLM 分析
        let entries_text = memory.entries.iter().enumerate()
            .map(|(i, e)| format!(
                "[{}] ({}) {}: {}",
                i, e.memory_type.as_str(), e.name,
                if e.content.len() > 200 {
                    format!("{}...", &e.content[..200])
                } else {
                    e.content.clone()
                }
            ))
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            "以下是一组记忆条目，请分析并建议整理操作。\n\n\
             {}\n\n\
             请返回 JSON 对象：\n\
             {{\n\
               \"merge\": [[索引1, 索引2, ...], ...],  // 应合并的条目组\n\
               \"remove\": [索引, ...],  // 应删除的条目（过时/无用）\n\
               \"keep\": [索引, ...]  // 应保留的条目\n\
             }}\n\n\
             合并规则：内容高度相似或互补的条目合并。\n\
             删除规则：信息过时、太模糊无用、或已被其他条目覆盖。\n\
             只返回 JSON，不要解释。",
            entries_text
        );

        let request = CompletionRequest {
            model: model.to_string(),
            messages: vec![Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: prompt }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            }],
            system: Some("你是一个记忆整理助手。分析记忆条目并建议合并/删除操作。只返回 JSON。".to_string()),
            max_tokens: 1024,
            temperature: Some(0.0),
            tools: None,
            tool_choice: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
        };

        let response = provider.complete(request).await?;

        let text: String = response.content.iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        let actions = Self::parse_actions(&text, memory.entries.len());
        if actions.is_empty() {
            tracing::debug!("AutoDream: 无需整理操作");
            return Ok(());
        }

        // 执行操作（先删除，后合并，避免索引偏移问题）
        Self::execute_actions(memory, actions).await?;

        tracing::info!("AutoDream: 记忆整理完成，当前 {} 条", memory.entries.len());
        Ok(())
    }

    /// 解析 LLM 返回的操作指令
    fn parse_actions(text: &str, max_index: usize) -> Vec<DreamAction> {
        let trimmed = text.trim();

        // 提取 JSON
        let json_str = if let Some(start) = trimmed.find('{') {
            if let Some(end) = trimmed.rfind('}') {
                &trimmed[start..=end]
            } else {
                return Vec::new();
            }
        } else {
            return Vec::new();
        };

        let parsed: serde_json::Value = match serde_json::from_str(json_str) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let mut actions = Vec::new();

        // 解析删除指令
        if let Some(removes) = parsed.get("remove").and_then(|v| v.as_array()) {
            for idx_val in removes {
                if let Some(idx) = idx_val.as_u64() {
                    let idx = idx as usize;
                    if idx < max_index {
                        actions.push(DreamAction::Remove { index: idx });
                    }
                }
            }
        }

        // 解析合并指令
        if let Some(merges) = parsed.get("merge").and_then(|v| v.as_array()) {
            for group in merges {
                if let Some(indices) = group.as_array() {
                    let idx_list: Vec<usize> = indices.iter()
                        .filter_map(|v| v.as_u64().map(|i| i as usize))
                        .filter(|&i| i < max_index)
                        .collect();
                    if idx_list.len() >= 2 {
                        actions.push(DreamAction::Merge {
                            indices: idx_list,
                        });
                    }
                }
            }
        }

        actions
    }

    /// 执行整理操作
    async fn execute_actions(
        memory: &mut ProjectMemory,
        actions: Vec<DreamAction>,
    ) -> anyhow::Result<()> {
        // 收集要删除的索引（包括合并中被吸收的）
        let mut to_remove: Vec<usize> = Vec::new();

        // 先处理合并
        for action in &actions {
            if let DreamAction::Merge { indices } = action {
                if indices.len() < 2 { continue; }

                // 保留第一个，合并内容到第一个
                let first_idx = indices[0];
                let mut merged = memory.entries[first_idx].content.clone();
                for &idx in &indices[1..] {
                    if idx < memory.entries.len() {
                        merged.push_str("\n\n");
                        merged.push_str(&memory.entries[idx].content);
                        to_remove.push(idx);
                    }
                }
                if first_idx < memory.entries.len() {
                    memory.entries[first_idx].content = merged;
                }
            }
        }

        // 收集删除操作的索引
        for action in &actions {
            if let DreamAction::Remove { index } = action {
                if !to_remove.contains(index) {
                    to_remove.push(*index);
                }
            }
        }

        // 按索引降序删除（避免偏移）
        to_remove.sort_unstable();
        to_remove.dedup();
        for &idx in to_remove.iter().rev() {
            if idx < memory.entries.len() {
                let entry = &memory.entries[idx];
                if entry.file_path.exists() {
                    let _ = tokio::fs::remove_file(&entry.file_path).await;
                }
                memory.entries.remove(idx);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_actions_empty_text() {
        let actions = AutoDream::parse_actions("", 10);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_parse_actions_no_json() {
        let actions = AutoDream::parse_actions("no json here", 10);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_parse_actions_empty_json() {
        let actions = AutoDream::parse_actions("{}", 10);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_parse_actions_remove_only() {
        let text = r#"{"remove": [1, 3, 5], "keep": [0, 2, 4]}"#;
        let actions = AutoDream::parse_actions(text, 10);
        assert_eq!(actions.len(), 3);
        for action in &actions {
            assert!(matches!(action, DreamAction::Remove { .. }));
        }
    }

    #[test]
    fn test_parse_actions_merge_only() {
        let text = r#"{"merge": [[0, 1], [3, 4, 5]], "keep": [2]}"#;
        let actions = AutoDream::parse_actions(text, 10);
        assert_eq!(actions.len(), 2);
        match &actions[0] {
            DreamAction::Merge { indices } => assert_eq!(indices, &[0, 1]),
            _ => panic!("Expected Merge"),
        }
        match &actions[1] {
            DreamAction::Merge { indices } => assert_eq!(indices, &[3, 4, 5]),
            _ => panic!("Expected Merge"),
        }
    }

    #[test]
    fn test_parse_actions_out_of_bounds_filtered() {
        let text = r#"{"remove": [0, 5, 100], "merge": [[0, 1], [8, 9]]}"#;
        let actions = AutoDream::parse_actions(text, 6);
        // remove: 0 and 5 are valid, 100 is out of bounds
        let removes: Vec<_> = actions.iter().filter(|a| matches!(a, DreamAction::Remove { .. })).collect();
        assert_eq!(removes.len(), 2);
        // merge: [0,1] valid, [8,9] out of bounds
        let merges: Vec<_> = actions.iter().filter(|a| matches!(a, DreamAction::Merge { .. })).collect();
        assert_eq!(merges.len(), 1);
    }

    #[test]
    fn test_parse_actions_single_element_merge_filtered() {
        // A merge group with fewer than 2 elements should be ignored
        let text = r#"{"merge": [[0]]}"#;
        let actions = AutoDream::parse_actions(text, 10);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_parse_actions_json_with_surrounding_text() {
        let text = "Here are my suggestions:\n{\"remove\": [2]}\nEnd of response.";
        let actions = AutoDream::parse_actions(text, 10);
        assert_eq!(actions.len(), 1);
    }

    #[test]
    fn test_parse_actions_invalid_json() {
        let text = r#"{"remove": [1, }"#;
        let actions = AutoDream::parse_actions(text, 10);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_parse_actions_both_merge_and_remove() {
        let text = r#"{"merge": [[0, 1]], "remove": [3], "keep": [2]}"#;
        let actions = AutoDream::parse_actions(text, 10);
        // Should have 1 remove + 1 merge = 2 total
        assert_eq!(actions.len(), 2);
    }

    #[test]
    fn test_parse_actions_max_index_zero() {
        let text = r#"{"remove": [0, 1], "merge": [[0, 1]]}"#;
        let actions = AutoDream::parse_actions(text, 0);
        assert!(actions.is_empty());
    }

    #[test]
    fn test_dream_action_debug() {
        let remove = DreamAction::Remove { index: 5 };
        assert!(format!("{:?}", remove).contains("Remove"));
        let merge = DreamAction::Merge { indices: vec![1, 2] };
        assert!(format!("{:?}", merge).contains("Merge"));
    }
}
