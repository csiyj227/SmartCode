//! Computer Use 执行器
//!
//! 统一执行入口，根据平台选择合适的适配器。
//!
//! 对标 CC: `utils/computerUse/executor.ts`

use async_trait::async_trait;
use base64::Engine;

use super::types::*;

/// Host 适配器 trait — 平台特定的截屏和输入操作
#[async_trait]
pub trait HostAdapter: Send + Sync {
    /// 平台标识
    fn platform(&self) -> Platform;

    /// 是否可用（检查依赖工具）
    async fn is_available(&self) -> bool;

    /// 截屏
    async fn screenshot(&self, display_id: Option<u32>) -> Result<ScreenshotResult, String>;

    /// 区域截屏
    async fn screenshot_region(
        &self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<ScreenshotResult, String>;

    /// 获取显示器尺寸
    async fn get_display_size(&self, display_id: Option<u32>) -> Result<DisplaySize, String>;

    /// 鼠标点击
    async fn click(
        &self,
        x: i32,
        y: i32,
        button: MouseButton,
        count: u32,
    ) -> Result<(), String>;

    /// 鼠标移动
    async fn move_mouse(&self, x: i32, y: i32) -> Result<(), String>;

    /// 鼠标拖拽
    async fn drag(&self, from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String>;

    /// 鼠标滚动
    async fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<(), String>;

    /// 输入文本
    async fn type_text(&self, text: &str) -> Result<(), String>;

    /// 按键组合
    async fn key(&self, key_sequence: &str) -> Result<(), String>;

    /// 读取剪贴板
    async fn clipboard_read(&self) -> Result<String, String>;

    /// 写入剪贴板
    async fn clipboard_write(&self, text: &str) -> Result<(), String>;

    /// 获取前台应用
    async fn get_frontmost_app(&self) -> Result<Option<FrontmostApp>, String>;
}

/// Computer Use 执行器
pub struct ComputerUseExecutor {
    adapter: Box<dyn HostAdapter>,
}

impl ComputerUseExecutor {
    /// 创建执行器，自动选择平台适配器
    pub fn new() -> Result<Self, String> {
        let adapter: Box<dyn HostAdapter> = match Platform::current() {
            Platform::MacOS => Box::new(super::macos_adapter::MacOSAdapter::new()),
            Platform::Linux => Box::new(super::linux_adapter::LinuxAdapter::new()),
            Platform::Unsupported => {
                return Err("Computer Use is not supported on this platform".to_string());
            }
        };
        Ok(Self { adapter })
    }

    /// 使用指定适配器创建（用于测试）
    pub fn with_adapter(adapter: Box<dyn HostAdapter>) -> Self {
        Self { adapter }
    }

    /// 执行操作
    pub async fn execute(&self, input: &ComputerUseInput) -> ComputerUseOutput {
        match input.action {
            Action::Screenshot => match self.adapter.screenshot(input.display_id).await {
                Ok(ss) => ComputerUseOutput::with_screenshot(ss),
                Err(e) => ComputerUseOutput::err(&e),
            },

            Action::Zoom => {
                let coord = match &input.coordinate {
                    Some(c) => c,
                    None => return ComputerUseOutput::err("coordinate is required for zoom"),
                };
                // 放大截取坐标周围 200x200 区域
                let region_size = 200i32;
                let x = (coord.x - region_size / 2).max(0);
                let y = (coord.y - region_size / 2).max(0);
                match self
                    .adapter
                    .screenshot_region(x, y, region_size as u32, region_size as u32)
                    .await
                {
                    Ok(ss) => ComputerUseOutput::with_screenshot(ss),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::Click => {
                let coord = match &input.coordinate {
                    Some(c) => c,
                    None => return ComputerUseOutput::err("coordinate is required for click"),
                };
                let button = input.button.unwrap_or(MouseButton::Left);
                let count = input.click_count.max(1);

                match self.adapter.click(coord.x, coord.y, button, count).await {
                    Ok(()) => ComputerUseOutput::ok("click executed"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::MoveMouse => {
                let coord = match &input.coordinate {
                    Some(c) => c,
                    None => return ComputerUseOutput::err("coordinate is required for move"),
                };
                match self.adapter.move_mouse(coord.x, coord.y).await {
                    Ok(()) => ComputerUseOutput::ok("mouse moved"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::Drag => {
                let from = match &input.coordinate {
                    Some(c) => c,
                    None => return ComputerUseOutput::err("coordinate (from) is required for drag"),
                };
                let to = match &input.end_coordinate {
                    Some(c) => c,
                    None => {
                        return ComputerUseOutput::err("end_coordinate (to) is required for drag")
                    }
                };
                match self.adapter.drag(from.x, from.y, to.x, to.y).await {
                    Ok(()) => ComputerUseOutput::ok("drag executed"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::Scroll => {
                let coord = input.coordinate.as_ref().map(|c| (c.x, c.y)).unwrap_or((0, 0));
                let dx = input.scroll_dx.unwrap_or(0);
                let dy = input.scroll_dy.unwrap_or(0);
                match self.adapter.scroll(coord.0, coord.1, dx, dy).await {
                    Ok(()) => ComputerUseOutput::ok("scroll executed"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::Type => {
                let text = match &input.text {
                    Some(t) => t,
                    None => return ComputerUseOutput::err("text is required for type"),
                };
                match self.adapter.type_text(text).await {
                    Ok(()) => ComputerUseOutput::ok("text typed"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::Key => {
                let seq = match &input.key_sequence {
                    Some(s) => s,
                    None => return ComputerUseOutput::err("key_sequence is required for key"),
                };
                match self.adapter.key(seq).await {
                    Ok(()) => ComputerUseOutput::ok(&format!("key '{}' pressed", seq)),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::ClipboardRead => match self.adapter.clipboard_read().await {
                Ok(text) => ComputerUseOutput::ok(&text),
                Err(e) => ComputerUseOutput::err(&e),
            },

            Action::ClipboardWrite => {
                let text = match &input.text {
                    Some(t) => t,
                    None => {
                        return ComputerUseOutput::err("text is required for clipboard_write")
                    }
                };
                match self.adapter.clipboard_write(text).await {
                    Ok(()) => ComputerUseOutput::ok("clipboard written"),
                    Err(e) => ComputerUseOutput::err(&e),
                }
            }

            Action::GetFrontmostApp => match self.adapter.get_frontmost_app().await {
                Ok(Some(app)) => {
                    let json = serde_json::to_string_pretty(&app).unwrap_or_default();
                    ComputerUseOutput::ok(&json)
                }
                Ok(None) => ComputerUseOutput::ok("no frontmost app detected"),
                Err(e) => ComputerUseOutput::err(&e),
            },

            Action::GetDisplaySize => match self.adapter.get_display_size(input.display_id).await {
                Ok(size) => {
                    let json = serde_json::to_string_pretty(&size).unwrap_or_default();
                    ComputerUseOutput::ok(&json)
                }
                Err(e) => ComputerUseOutput::err(&e),
            },
        }
    }

    /// 检查是否可用
    pub async fn is_available(&self) -> bool {
        self.adapter.is_available().await
    }

    /// 获取平台
    pub fn platform(&self) -> Platform {
        self.adapter.platform()
    }
}

/// 从文件读取并 base64 编码
pub async fn file_to_base64(path: &std::path::Path) -> Result<String, String> {
    let data = tokio::fs::read(path)
        .await
        .map_err(|e| format!("Failed to read file: {}", e))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&data))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockAdapter;

    #[async_trait]
    impl HostAdapter for MockAdapter {
        fn platform(&self) -> Platform {
            Platform::MacOS
        }
        async fn is_available(&self) -> bool {
            true
        }
        async fn screenshot(&self, _display_id: Option<u32>) -> Result<ScreenshotResult, String> {
            Ok(ScreenshotResult {
                 data: "mock-base64".to_string(),
                mime_type: "image/png".to_string(),
                width: 1920,
                height: 1080,
            })
        }
        async fn screenshot_region(
            &self,
            _x: i32,
            _y: i32,
            _w: u32,
            _h: u32,
        ) -> Result<ScreenshotResult, String> {
            Ok(ScreenshotResult {
                data: "mock-region".to_string(),
                mime_type: "image/png".to_string(),
                width: 200,
                height: 200,
            })
        }
        async fn get_display_size(&self, _id: Option<u32>) -> Result<DisplaySize, String> {
            Ok(DisplaySize {
                width: 1920,
                height: 1080,
                scale_factor: 2.0,
            })
        }
        async fn click(&self, _x: i32, _y: i32, _b: MouseButton, _c: u32) -> Result<(), String> {
            Ok(())
        }
        async fn move_mouse(&self, _x: i32, _y: i32) -> Result<(), String> {
            Ok(())
        }
        async fn drag(
            &self,
            _fx: i32,
            _fy: i32,
            _tx: i32,
            _ty: i32,
        ) -> Result<(), String> {
            Ok(())
        }
        async fn scroll(&self, _x: i32, _y: i32, _dx: i32, _dy: i32) -> Result<(), String> {
            Ok(())
        }
        async fn type_text(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }
        async fn key(&self, _seq: &str) -> Result<(), String> {
            Ok(())
        }
        async fn clipboard_read(&self) -> Result<String, String> {
            Ok("mock clipboard".to_string())
        }
        async fn clipboard_write(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }
        async fn get_frontmost_app(&self) -> Result<Option<FrontmostApp>, String> {
            Ok(Some(FrontmostApp {
                name: "Finder".to_string(),
                bundle_id: Some("com.apple.finder".to_string()),
                pid: Some(1234),
            }))
        }
    }

    #[tokio::test]
    async fn test_screenshot() {
        let executor = ComputerUseExecutor::with_adapter(Box::new(MockAdapter));
        let input = ComputerUseInput {
            action: Action::Screenshot,
            coordinate: None,
            end_coordinate: None,
            text: None,
            key_sequence: None,
            button: None,
            click_count: 1,
            scroll_dx: None,
            scroll_dy: None,
            display_id: None,
        };
        let result = executor.execute(&input).await;
        assert!(result.success);
        assert!(result.screenshot.is_some());
    }

    #[tokio::test]
    async fn test_click() {
        let executor = ComputerUseExecutor::with_adapter(Box::new(MockAdapter));
        let input = ComputerUseInput {
            action: Action::Click,
            coordinate: Some(Coordinate { x: 100, y: 200 }),
            end_coordinate: None,
            text: None,
            key_sequence: None,
            button: Some(MouseButton::Left),
            click_count: 1,
            scroll_dx: None,
            scroll_dy: None,
            display_id: None,
        };
        let result = executor.execute(&input).await;
        assert!(result.success);
    }

    #[tokio::test]
    async fn test_click_missing_coord() {
        let executor = ComputerUseExecutor::with_adapter(Box::new(MockAdapter));
        let input = ComputerUseInput {
            action: Action::Click,
            coordinate: None,
            end_coordinate: None,
            text: None,
            key_sequence: None,
            button: None,
            click_count: 1,
            scroll_dx: None,
            scroll_dy: None,
            display_id: None,
        };
        let result = executor.execute(&input).await;
        assert!(!result.success);
        assert!(result.error.unwrap().contains("coordinate"));
    }

    #[tokio::test]
    async fn test_type_text() {
        let executor = ComputerUseExecutor::with_adapter(Box::new(MockAdapter));
        let input = ComputerUseInput {
            action: Action::Type,
            coordinate: None,
            end_coordinate: None,
            text: Some("hello world".to_string()),
            key_sequence: None,
            button: None,
            click_count: 1,
            scroll_dx: None,
            scroll_dy: None,
            display_id: None,
        };
        let result = executor.execute(&input).await;
        assert!(result.success);
    }

    #[tokio::test]
    async fn test_get_display_size() {
        let executor = ComputerUseExecutor::with_adapter(Box::new(MockAdapter));
        let input = ComputerUseInput {
            action: Action::GetDisplaySize,
            coordinate: None,
            end_coordinate: None,
            text: None,
            key_sequence: None,
            button: None,
            click_count: 1,
            scroll_dx: None,
            scroll_dy: None,
            display_id: None,
        };
        let result = executor.execute(&input).await;
        assert!(result.success);
        assert!(result.text.unwrap().contains("1920"));
    }
}
