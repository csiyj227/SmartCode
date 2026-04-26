//! Computer Use 类型定义
//!
//! 对标 CC: `utils/computerUse/executor.ts` types

use serde::{Deserialize, Serialize};

/// 支持的操作类型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// 截屏
    Screenshot,
    /// 区域放大截屏
    Zoom,
    /// 鼠标点击
    Click,
    /// 鼠标移动
    MoveMouse,
    /// 鼠标拖拽
    Drag,
    /// 鼠标滚动
    Scroll,
    /// 输入文本
    Type,
    /// 按键组合（xdotool 风格：如 "ctrl+shift+a"）
    Key,
    /// 读取剪贴板
    ClipboardRead,
    /// 写入剪贴板
    ClipboardWrite,
    /// 获取前台应用
    GetFrontmostApp,
    /// 获取显示器尺寸
    GetDisplaySize,
}

/// 鼠标按键
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl Default for MouseButton {
    fn default() -> Self {
        MouseButton::Left
    }
}

/// 屏幕坐标
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Coordinate {
    pub x: i32,
    pub y: i32,
}

/// 显示器尺寸
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplaySize {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
}

/// 前台应用信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrontmostApp {
    pub name: String,
    pub bundle_id: Option<String>,
    pub pid: Option<u32>,
}

/// 截屏结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotResult {
    /// base64 编码的图片数据
    pub data: String,
    /// MIME 类型（如 "image/png"）
    pub mime_type: String,
    /// 图片宽度
    pub width: u32,
    /// 图片高度
    pub height: u32,
}

/// Computer Use 操作输入
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerUseInput {
    /// 操作类型
    pub action: Action,
    /// 坐标（click/move/drag/scroll 使用）
    pub coordinate: Option<Coordinate>,
    /// 拖拽终点坐标
    pub end_coordinate: Option<Coordinate>,
    /// 文本（type/clipboard_write 使用）
    pub text: Option<String>,
    /// 按键序列（key 使用，xdotool 风格）
    pub key_sequence: Option<String>,
    /// 鼠标按键
    #[serde(default)]
    pub button: Option<MouseButton>,
    /// 点击次数（1=单击，2=双击）
    #[serde(default = "default_click_count")]
    pub click_count: u32,
    /// 滚动 dx/dy
    pub scroll_dx: Option<i32>,
    pub scroll_dy: Option<i32>,
    /// 显示器 ID（多显示器支持）
    pub display_id: Option<u32>,
}

fn default_click_count() -> u32 {
    1
}

/// Computer Use 操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerUseOutput {
    /// 是否成功
    pub success: bool,
    /// 文本结果
    pub text: Option<String>,
    /// 截屏结果（screenshot/zoom 操作时返回）
    pub screenshot: Option<ScreenshotResult>,
    /// 错误信息
    pub error: Option<String>,
}

impl ComputerUseOutput {
    pub fn ok(text: &str) -> Self {
        Self {
            success: true,
            text: Some(text.to_string()),
            screenshot: None,
            error: None,
        }
    }

    pub fn with_screenshot(screenshot: ScreenshotResult) -> Self {
        Self {
            success: true,
            text: None,
            screenshot: Some(screenshot),
            error: None,
        }
    }

    pub fn err(msg: &str) -> Self {
        Self {
            success: false,
            text: None,
            screenshot: None,
            error: Some(msg.to_string()),
        }
    }
}

/// 平台类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOS,
    Linux,
    Unsupported,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOS
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Unsupported
        }
    }
}

/// Computer Use 锁状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// 空闲
    Free,
    /// 本会话持有
    HeldBySelf,
    /// 被其他会话持有
    Blocked { by: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_action_serialization() {
        let json = serde_json::to_string(&Action::Screenshot).unwrap();
        assert_eq!(json, "\"screenshot\"");

        let action: Action = serde_json::from_str("\"click\"").unwrap();
        assert_eq!(action, Action::Click);
    }

    #[test]
    fn test_coordinate() {
        let coord = Coordinate { x: 100, y: 200 };
        let json = serde_json::to_string(&coord).unwrap();
        assert!(json.contains("100"));
    }

    #[test]
    fn test_output_constructors() {
        let ok = ComputerUseOutput::ok("done");
        assert!(ok.success);
        assert_eq!(ok.text, Some("done".to_string()));

        let err = ComputerUseOutput::err("fail");
        assert!(!err.success);
        assert_eq!(err.error, Some("fail".to_string()));
    }

    #[test]
    fn test_platform() {
        let p = Platform::current();
        // Should be one of the known platforms
        assert!(matches!(p, Platform::MacOS | Platform::Linux | Platform::Unsupported));
    }

    #[test]
    fn test_input_deserialization() {
        let json = r#"{
            "action": "click",
            "coordinate": {"x": 50, "y": 100},
            "button": "left",
            "click_count": 2
        }"#;
        let input: ComputerUseInput = serde_json::from_str(json).unwrap();
        assert_eq!(input.action, Action::Click);
        assert_eq!(input.coordinate.unwrap().x, 50);
        assert_eq!(input.click_count, 2);
    }
}
