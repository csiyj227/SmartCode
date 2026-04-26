use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 用户提问工具 — 在执行过程中向用户提问以获取输入
///
/// 支持单选/多选选项、选项预览（代码片段/UI mockup/配置对比）、
/// 问题注解等完整的交互功能。
pub struct AskUserQuestionTool;

#[async_trait]
impl Tool for AskUserQuestionTool {
    fn name(&self) -> &str { "AskUserQuestion" }

    fn description(&self) -> &str {
        "在执行过程中向用户提问。支持单选/多选选项，选项预览（代码对比、UI mockup），用于收集偏好、澄清需求或确认方案。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool when you need to ask the user questions during execution. This allows you to:
1. Gather user preferences or requirements
2. Clarify ambiguous instructions
3. Get decisions on implementation choices as you work
4. Offer choices to the user about what direction to take

Usage notes:
- Users will always be able to select "Other" to provide custom text input
- Use multiSelect: true to allow multiple answers to be selected for a question
- If you recommend a specific option, make that the first option in the list and add "(Recommended)" at the end of the label
- Use the optional `preview` field on options when presenting concrete artifacts that users need to visually compare (ASCII mockups, code snippets, diagram variations, configuration examples)"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "description": "要问的问题列表（1-4 个）",
                    "minItems": 1,
                    "maxItems": 4,
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": {
                                "type": "string",
                                "description": "完整的问题文本，应清晰具体并以问号结尾"
                            },
                            "header": {
                                "type": "string",
                                "description": "显示为标签的简短标题（最多12个字符）"
                            },
                            "options": {
                                "type": "array",
                                "description": "可选项列表（2-4 个）",
                                "minItems": 2,
                                "maxItems": 4,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {
                                            "type": "string",
                                            "description": "选项显示文本（1-5 词）"
                                        },
                                        "description": {
                                            "type": "string",
                                            "description": "选项说明，解释选择的含义或影响"
                                        },
                                        "preview": {
                                            "type": "string",
                                            "description": "可选的预览内容（markdown 渲染），用于展示代码片段、UI 布局、配置示例等可视化对比"
                                        }
                                    },
                                    "required": ["label", "description"]
                                }
                            },
                            "multiSelect": {
                                "type": "boolean",
                                "default": false,
                                "description": "设为 true 允许多选。多选时不支持预览"
                            }
                        },
                        "required": ["question", "header", "options", "multiSelect"]
                    }
                },
                "annotations": {
                    "type": "object",
                    "description": "可选的按问题注解（用户选择的备注）",
                    "additionalProperties": {
                        "type": "object",
                        "properties": {
                            "notes": {
                                "type": "string",
                                "description": "用户添加的备注文本"
                            },
                            "preview": {
                                "type": "string",
                                "description": "选中选项的预览内容"
                            }
                        }
                    }
                },
                "metadata": {
                    "type": "object",
                    "description": "可选的元数据，用于跟踪和分析",
                    "properties": {
                        "source": {
                            "type": "string",
                            "description": "问题来源标识"
                        }
                    }
                }
            },
            "required": ["questions"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let questions = input["questions"].as_array()
            .ok_or_else(|| anyhow::anyhow!("缺少 'questions' 数组"))?;

        if questions.is_empty() || questions.len() > 4 {
            return Ok(ToolResult::error("questions 数量必须在 1-4 之间"));
        }

        // 验证每个问题的选项数量
        for (i, q) in questions.iter().enumerate() {
            if let Some(options) = q["options"].as_array() {
                if options.len() < 2 || options.len() > 4 {
                    return Ok(ToolResult::error(format!(
                        "问题 {} 的选项数量必须在 2-4 之间，当前 {}",
                        i + 1, options.len()
                    )));
                }
            } else {
                return Ok(ToolResult::error(format!("问题 {} 缺少 options 数组", i + 1)));
            }
        }

        let mut display = String::new();
        let mut has_previews = false;

        for (i, q) in questions.iter().enumerate() {
            let question_text = q["question"].as_str().unwrap_or("?");
            let header = q["header"].as_str().unwrap_or("");
            let multi = q["multiSelect"].as_bool().unwrap_or(false);

            display.push_str(&format!("\n[{}] {}\n", header, question_text));
            if multi {
                display.push_str("  (多选，用逗号分隔序号)\n");
            }

            if let Some(options) = q["options"].as_array() {
                for (j, opt) in options.iter().enumerate() {
                    let label = opt["label"].as_str().unwrap_or("");
                    let desc = opt["description"].as_str().unwrap_or("");
                    let has_preview = opt["preview"].as_str().is_some();

                    if has_preview {
                        has_previews = true;
                        display.push_str(&format!("  {}. {} — {} [preview]\n", j + 1, label, desc));
                    } else {
                        display.push_str(&format!("  {}. {} — {}\n", j + 1, label, desc));
                    }
                }
                display.push_str(&format!("  {}. 其他 (自定义输入)\n", options.len() + 1));
            }

            // 如果有预览，显示第一个选项的预览作为默认
            if !multi {
                if let Some(options) = q["options"].as_array() {
                    if let Some(first_preview) = options.first()
                        .and_then(|o| o["preview"].as_str())
                    {
                        display.push_str(&format!("\n  --- 预览 ---\n{}\n  ---\n", first_preview));
                    }
                }
            }

            if i < questions.len() - 1 {
                display.push('\n');
            }
        }

        // 构建结果 JSON
        let mut result_json = json!({
            "type": "ask_user_question",
            "questions": input["questions"],
            "display": display,
        });

        // 附加注解
        if let Some(annotations) = input.get("annotations") {
            result_json["annotations"] = annotations.clone();
        }

        // 附加元数据
        if let Some(metadata) = input.get("metadata") {
            result_json["source_metadata"] = metadata.clone();
        }

        // 标记是否有预览（前端可用于切换布局模式）
        if has_previews {
            result_json["has_previews"] = json!(true);
        }

        Ok(ToolResult {
            output: crate::tools::result::ToolOutput::Json(result_json),
            is_error: false,
            metadata: Some(json!({"requires_user_input": true})),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = AskUserQuestionTool;
        assert_eq!(tool.name(), "AskUserQuestion");
        assert!(tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_input_schema_structure() {
        let tool = AskUserQuestionTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "questions"));

        // Check questions items have preview field in options
        let option_props = &schema["properties"]["questions"]["items"]["properties"]["options"]["items"]["properties"];
        assert!(option_props["preview"].is_object(), "Options should have preview field");
    }

    #[test]
    fn test_schema_has_annotations() {
        let tool = AskUserQuestionTool;
        let schema = tool.input_schema();
        assert!(schema["properties"]["annotations"].is_object());
    }

    #[test]
    fn test_schema_has_metadata() {
        let tool = AskUserQuestionTool;
        let schema = tool.input_schema();
        assert!(schema["properties"]["metadata"].is_object());
    }

    #[tokio::test]
    async fn test_call_basic_question() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [{
                "question": "Which library?",
                "header": "Library",
                "options": [
                    {"label": "Tokio", "description": "Async runtime"},
                    {"label": "async-std", "description": "Alternative async"}
                ],
                "multiSelect": false
            }]
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(!result.is_error);

        let output = result.output.as_json().unwrap();
        assert_eq!(output["type"], "ask_user_question");
        let display = output["display"].as_str().unwrap();
        assert!(display.contains("Which library?"));
        assert!(display.contains("Tokio"));
        assert!(display.contains("async-std"));
        assert!(display.contains("其他"));
    }

    #[tokio::test]
    async fn test_call_with_preview() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [{
                "question": "Which layout?",
                "header": "Layout",
                "options": [
                    {
                        "label": "Horizontal",
                        "description": "Side by side",
                        "preview": "┌────┐┌────┐\n│Left││Right│\n└────┘└────┘"
                    },
                    {
                        "label": "Vertical",
                        "description": "Stacked",
                        "preview": "┌─────────┐\n│  Top    │\n├─────────┤\n│ Bottom  │\n└─────────┘"
                    }
                ],
                "multiSelect": false
            }]
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(!result.is_error);

        let output = result.output.as_json().unwrap();
        assert_eq!(output["has_previews"], true);
        let display = output["display"].as_str().unwrap();
        assert!(display.contains("[preview]"));
        assert!(display.contains("预览"));
    }

    #[tokio::test]
    async fn test_call_multiselect() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [{
                "question": "Which features?",
                "header": "Features",
                "options": [
                    {"label": "Auth", "description": "Authentication"},
                    {"label": "API", "description": "REST API"},
                    {"label": "UI", "description": "Frontend"}
                ],
                "multiSelect": true
            }]
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(!result.is_error);

        let display = result.output.as_json().unwrap()["display"].as_str().unwrap().to_string();
        assert!(display.contains("多选"));
    }

    #[tokio::test]
    async fn test_call_validation_too_few_options() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [{
                "question": "Pick one?",
                "header": "Test",
                "options": [{"label": "Only", "description": "One option"}],
                "multiSelect": false
            }]
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(result.is_error);
    }

    #[tokio::test]
    async fn test_call_validation_too_many_questions() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [
                {"question": "Q1?", "header": "A", "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}], "multiSelect": false},
                {"question": "Q2?", "header": "B", "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}], "multiSelect": false},
                {"question": "Q3?", "header": "C", "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}], "multiSelect": false},
                {"question": "Q4?", "header": "D", "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}], "multiSelect": false},
                {"question": "Q5?", "header": "E", "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}], "multiSelect": false},
            ]
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(result.is_error);
    }

    #[tokio::test]
    async fn test_call_with_annotations() {
        let tool = AskUserQuestionTool;
        let input = json!({
            "questions": [{
                "question": "Which one?",
                "header": "Test",
                "options": [
                    {"label": "A", "description": "Option A"},
                    {"label": "B", "description": "Option B"}
                ],
                "multiSelect": false
            }],
            "annotations": {
                "Which one?": {"notes": "I prefer A because..."}
            },
            "metadata": {
                "source": "remember"
            }
        });

        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(input, &ctx).await.unwrap();
        assert!(!result.is_error);

        let output = result.output.as_json().unwrap();
        assert!(output["annotations"].is_object());
        assert!(output["source_metadata"]["source"].as_str() == Some("remember"));
    }
}
