//! Linux 平台适配器
//!
//! 使用 scrot/grim（截屏）、xdotool（输入）、xclip（剪贴板）等工具实现 Computer Use。
//! 支持 X11（xdotool + scrot）和 Wayland（wtype + grim）。
//!
//! 对标 CC: `utils/computerUse/linuxAdapter.ts`

use async_trait::async_trait;
use std::path::PathBuf;
use tokio::process::Command;

use super::executor::{file_to_base64, HostAdapter};
use super::types::*;

/// 显示服务器类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayServer {
    X11,
    Wayland,
    Unknown,
}

/// Linux 适配器
pub struct LinuxAdapter {
    tmp_dir: PathBuf,
    display_server: DisplayServer,
}

impl LinuxAdapter {
    pub fn new() -> Self {
        let tmp_dir = std::env::temp_dir().join("smartcode-screenshots");
        let display_server = Self::detect_display_server();
        Self {
            tmp_dir,
            display_server,
        }
    }

    fn detect_display_server() -> DisplayServer {
        if let Ok(session) = std::env::var("XDG_SESSION_TYPE") {
            match session.to_lowercase().as_str() {
                "wayland" => return DisplayServer::Wayland,
                "x11" => return DisplayServer::X11,
                _ => {}
            }
        }
        if std::env::var("WAYLAND_DISPLAY").is_ok() {
            DisplayServer::Wayland
        } else if std::env::var("DISPLAY").is_ok() {
            DisplayServer::X11
        } else {
            DisplayServer::Unknown
        }
    }

    async fn ensure_tmp_dir(&self) -> Result<(), String> {
        tokio::fs::create_dir_all(&self.tmp_dir)
            .await
            .map_err(|e| format!("Failed to create tmp dir: {}", e))
    }

    fn screenshot_path(&self) -> PathBuf {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        self.tmp_dir.join(format!("screenshot-{}.png", ts))
    }

    async fn run_command(cmd: &str, args: &[&str]) -> Result<String, String> {
        let output = Command::new(cmd)
            .args(args)
            .output()
            .await
            .map_err(|e| format!("Failed to execute {}: {}", cmd, e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{} failed: {}", cmd, stderr));
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// 获取图片尺寸（使用 identify 或 file 命令）
    async fn get_image_size(path: &std::path::Path) -> Result<(u32, u32), String> {
        let path_str = path.to_string_lossy();

        // 尝试 ImageMagick identify
        if let Ok(output) = Self::run_command("identify", &["-format", "%w %h", &path_str]).await {
            let parts: Vec<&str> = output.trim().split_whitespace().collect();
            if parts.len() >= 2 {
                let w: u32 = parts[0].parse().unwrap_or(0);
                let h: u32 = parts[1].parse().unwrap_or(0);
                if w > 0 && h > 0 {
                    return Ok((w, h));
                }
            }
        }

        // 降级：使用 file 命令
        let output = Self::run_command("file", &[&path_str]).await?;
        // 典型输出: "screenshot.png: PNG image data, 1920 x 1080, ..."
        if let Some(start) = output.find("PNG image data, ") {
            let rest = &output[start + 16..];
            let parts: Vec<&str> = rest.split(',').next().unwrap_or("").split(" x ").collect();
            if parts.len() == 2 {
                let w: u32 = parts[0].trim().parse().unwrap_or(1920);
                let h: u32 = parts[1].trim().parse().unwrap_or(1080);
                return Ok((w, h));
            }
        }

        // 最终降级
        Ok((1920, 1080))
    }

    /// 使用 convert（ImageMagick）缩放图片
    async fn resize_image(
        path: &std::path::Path,
        max_width: u32,
        max_height: u32,
    ) -> Result<(), String> {
        let (w, h) = Self::get_image_size(path).await?;
        if w <= max_width && h <= max_height {
            return Ok(());
        }

        let path_str = path.to_string_lossy();
        let geometry = format!("{}x{}", max_width, max_height);
        Self::run_command("convert", &[&path_str, "-resize", &geometry, &path_str]).await?;
        Ok(())
    }

    fn is_wayland(&self) -> bool {
        self.display_server == DisplayServer::Wayland
    }
}

#[async_trait]
impl HostAdapter for LinuxAdapter {
    fn platform(&self) -> Platform {
        Platform::Linux
    }

    async fn is_available(&self) -> bool {
        if self.is_wayland() {
            // Wayland 需要 grim + wtype
            let grim = Command::new("which")
                .arg("grim")
                .output()
                .await
                .map(|o| o.status.success())
                .unwrap_or(false);
            let wtype = Command::new("which")
                .arg("wtype")
                .output()
                .await
                .map(|o| o.status.success())
                .unwrap_or(false);
            grim && wtype
        } else {
            // X11 需要 xdotool + scrot
            let xdotool = Command::new("which")
                .arg("xdotool")
                .output()
                .await
                .map(|o| o.status.success())
                .unwrap_or(false);
            let scrot = Command::new("which")
                .arg("scrot")
                .output()
                .await
                .map(|o| o.status.success())
                .unwrap_or(false);
            xdotool && scrot
        }
    }

    async fn screenshot(&self, _display_id: Option<u32>) -> Result<ScreenshotResult, String> {
        self.ensure_tmp_dir().await?;
        let path = self.screenshot_path();
        let path_str = path.to_string_lossy().to_string();

        if self.is_wayland() {
            Self::run_command("grim", &[&path_str]).await?;
        } else {
            Self::run_command("scrot", &["-o", &path_str]).await?;
        }

        // 缩放
        Self::resize_image(&path, 1280, 800).await.ok();

        let (width, height) = Self::get_image_size(&path).await?;
        let data = file_to_base64(&path).await?;
        let _ = tokio::fs::remove_file(&path).await;

        Ok(ScreenshotResult {
            data,
            mime_type: "image/png".to_string(),
            width,
            height,
        })
    }

    async fn screenshot_region(
        &self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<ScreenshotResult, String> {
        self.ensure_tmp_dir().await?;
        let path = self.screenshot_path();
        let path_str = path.to_string_lossy().to_string();

        if self.is_wayland() {
            let geometry = format!("{},{} {}x{}", x, y, width, height);
            Self::run_command("grim", &["-g", &geometry, &path_str]).await?;
        } else {
            // scrot 不支持直接区域截图，使用 import（ImageMagick）
            let geometry = format!("{}x{}+{}+{}", width, height, x, y);
            Self::run_command("import", &["-window", "root", "-crop", &geometry, &path_str])
                .await?;
        }

        let (w, h) = Self::get_image_size(&path).await?;
        let data = file_to_base64(&path).await?;
        let _ = tokio::fs::remove_file(&path).await;

        Ok(ScreenshotResult {
            data,
            mime_type: "image/png".to_string(),
            width: w,
            height: h,
        })
    }

    async fn get_display_size(&self, _display_id: Option<u32>) -> Result<DisplaySize, String> {
        if self.is_wayland() {
            // Wayland: 使用 wlr-randr 或 swaymsg
            if let Ok(output) = Self::run_command("swaymsg", &["-t", "get_outputs"]).await {
                // 解析 JSON 输出
                if let Ok(outputs) = serde_json::from_str::<serde_json::Value>(&output) {
                    if let Some(arr) = outputs.as_array() {
                        for out in arr {
                            if out.get("focused").and_then(|v| v.as_bool()).unwrap_or(false) {
                                let rect = out.get("rect").unwrap_or(out);
                                let w = rect
                                    .get("width")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(1920) as u32;
                                let h = rect
                                    .get("height")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(1080) as u32;
                                let scale = out
                                    .get("scale")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(1.0);
                                return Ok(DisplaySize {
                                    width: w,
                                    height: h,
                                    scale_factor: scale,
                                });
                            }
                        }
                    }
                }
            }
        }

        // X11 或降级
        let output = Self::run_command("xdpyinfo", &[]).await.unwrap_or_default();
        for line in output.lines() {
            let line = line.trim();
            if line.starts_with("dimensions:") {
                // "dimensions:    1920x1080 pixels"
                if let Some(dim) = line.split_whitespace().nth(1) {
                    let parts: Vec<&str> = dim.split('x').collect();
                    if parts.len() == 2 {
                        let w: u32 = parts[0].parse().unwrap_or(1920);
                        let h: u32 = parts[1].parse().unwrap_or(1080);
                        return Ok(DisplaySize {
                            width: w,
                            height: h,
                            scale_factor: 1.0,
                        });
                    }
                }
            }
        }

        Ok(DisplaySize {
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
        })
    }

    async fn click(
        &self,
        x: i32,
        y: i32,
        button: MouseButton,
        count: u32,
    ) -> Result<(), String> {
        let btn = match button {
            MouseButton::Left => "1",
            MouseButton::Middle => "2",
            MouseButton::Right => "3",
        };

        if self.is_wayland() {
            // wtype 不支持鼠标，使用 ydotool
            Self::run_command("ydotool", &["mousemove", "--absolute", &x.to_string(), &y.to_string()])
                .await?;
            let repeat = count.max(1).to_string();
            Self::run_command("ydotool", &["click", "--repeat", &repeat, btn]).await?;
        } else {
            Self::run_command(
                "xdotool",
                &["mousemove", &x.to_string(), &y.to_string()],
            )
            .await?;
            let repeat = count.max(1).to_string();
            Self::run_command(
                "xdotool",
                &["click", "--repeat", &repeat, btn],
            )
            .await?;
        }
        Ok(())
    }

    async fn move_mouse(&self, x: i32, y: i32) -> Result<(), String> {
        if self.is_wayland() {
            Self::run_command("ydotool", &["mousemove", "--absolute", &x.to_string(), &y.to_string()])
                .await?;
        } else {
            Self::run_command(
                "xdotool",
                &["mousemove", &x.to_string(), &y.to_string()],
            )
            .await?;
        }
        Ok(())
    }

    async fn drag(&self, from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
        if self.is_wayland() {
            Self::run_command("ydotool", &["mousemove", "--absolute", &from_x.to_string(), &from_y.to_string()])
                .await?;
            Self::run_command("ydotool", &["mousedown", "1"]).await?;
            Self::run_command("ydotool", &["mousemove", "--absolute", &to_x.to_string(), &to_y.to_string()])
                .await?;
            Self::run_command("ydotool", &["mouseup", "1"]).await?;
        } else {
            Self::run_command(
                "xdotool",
                &[
                    "mousemove",
                    &from_x.to_string(),
                    &from_y.to_string(),
                    "mousedown",
                    "1",
                    "mousemove",
                    &to_x.to_string(),
                    &to_y.to_string(),
                    "mouseup",
                    "1",
                ],
            )
            .await?;
        }
        Ok(())
    }

    async fn scroll(&self, x: i32, y: i32, _dx: i32, dy: i32) -> Result<(), String> {
        if self.is_wayland() {
            Self::run_command("ydotool", &["mousemove", "--absolute", &x.to_string(), &y.to_string()])
                .await?;
            // ydotool scroll: positive = down, negative = up
            let scroll_amount = (-dy).to_string();
            Self::run_command("ydotool", &["mousemove", "--wheel", &scroll_amount]).await?;
        } else {
            // xdotool: button 4 = scroll up, 5 = scroll down
            let button = if dy > 0 { "4" } else { "5" };
            let count = dy.unsigned_abs();
            Self::run_command(
                "xdotool",
                &["mousemove", &x.to_string(), &y.to_string()],
            )
            .await?;
            for _ in 0..count {
                Self::run_command("xdotool", &["click", button]).await?;
            }
        }
        Ok(())
    }

    async fn type_text(&self, text: &str) -> Result<(), String> {
        if self.is_wayland() {
            Self::run_command("wtype", &[text]).await?;
        } else {
            Self::run_command("xdotool", &["type", "--clearmodifiers", text]).await?;
        }
        Ok(())
    }

    async fn key(&self, key_sequence: &str) -> Result<(), String> {
        if self.is_wayland() {
            // wtype 使用 -M/-m 修饰符
            let parts: Vec<&str> = key_sequence.split('+').collect();
            let mut args: Vec<String> = Vec::new();

            for (i, part) in parts.iter().enumerate() {
                if i < parts.len() - 1 {
                    // 修饰键
                    args.push("-M".to_string());
                    args.push(part.to_lowercase());
                } else {
                    // 最终按键
                    args.push("-k".to_string());
                    args.push(part.to_lowercase());
                }
            }

            let str_args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            Self::run_command("wtype", &str_args).await?;
        } else {
            // xdotool key 直接接受 "ctrl+shift+a" 格式
            Self::run_command("xdotool", &["key", "--clearmodifiers", key_sequence]).await?;
        }
        Ok(())
    }

    async fn clipboard_read(&self) -> Result<String, String> {
        if self.is_wayland() {
            Self::run_command("wl-paste", &[]).await
        } else {
            Self::run_command("xclip", &["-selection", "clipboard", "-o"]).await
        }
    }

    async fn clipboard_write(&self, text: &str) -> Result<(), String> {
        use tokio::io::AsyncWriteExt;

        let (cmd, args): (&str, Vec<&str>) = if self.is_wayland() {
            ("wl-copy", vec![])
        } else {
            ("xclip", vec!["-selection", "clipboard"])
        };

        let mut child = Command::new(cmd)
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {}", cmd, e))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|e| format!("Failed to write to {}: {}", cmd, e))?;
        }

        let status = child
            .wait()
            .await
            .map_err(|e| format!("{} failed: {}", cmd, e))?;
        if !status.success() {
            return Err(format!("{} failed", cmd));
        }
        Ok(())
    }

    async fn get_frontmost_app(&self) -> Result<Option<FrontmostApp>, String> {
        if self.is_wayland() {
            // Wayland: 使用 swaymsg 获取焦点窗口
            if let Ok(output) = Self::run_command("swaymsg", &["-t", "get_tree"]).await {
                if let Ok(tree) = serde_json::from_str::<serde_json::Value>(&output) {
                    if let Some(name) = find_focused_window_name(&tree) {
                        return Ok(Some(FrontmostApp {
                            name,
                            bundle_id: None,
                            pid: find_focused_window_pid(&tree),
                        }));
                    }
                }
            }
            Ok(None)
        } else {
            // X11: 使用 xdotool
            let wid = Self::run_command("xdotool", &["getactivewindow"]).await?;
            let wid = wid.trim();
            let name =
                Self::run_command("xdotool", &["getactivewindow", "getwindowname"]).await?;
            let pid = Self::run_command("xdotool", &["getactivewindow", "getwindowpid"])
                .await
                .ok();

            Ok(Some(FrontmostApp {
                name: name.trim().to_string(),
                bundle_id: Some(format!("xid:{}", wid)),
                pid: pid.and_then(|p| p.trim().parse().ok()),
            }))
        }
    }
}

/// 在 sway tree 中递归查找焦点窗口名
fn find_focused_window_name(node: &serde_json::Value) -> Option<String> {
    if node.get("focused").and_then(|v| v.as_bool()).unwrap_or(false) {
        return node.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
    }
    if let Some(nodes) = node.get("nodes").and_then(|v| v.as_array()) {
        for n in nodes {
            if let Some(name) = find_focused_window_name(n) {
                return Some(name);
            }
        }
    }
    if let Some(nodes) = node.get("floating_nodes").and_then(|v| v.as_array()) {
        for n in nodes {
            if let Some(name) = find_focused_window_name(n) {
                return Some(name);
            }
        }
    }
    None
}

/// 在 sway tree 中递归查找焦点窗口 PID
fn find_focused_window_pid(node: &serde_json::Value) -> Option<u32> {
    if node.get("focused").and_then(|v| v.as_bool()).unwrap_or(false) {
        return node.get("pid").and_then(|v| v.as_u64()).map(|p| p as u32);
    }
    if let Some(nodes) = node.get("nodes").and_then(|v| v.as_array()) {
        for n in nodes {
            if let Some(pid) = find_focused_window_pid(n) {
                return Some(pid);
            }
        }
    }
    if let Some(nodes) = node.get("floating_nodes").and_then(|v| v.as_array()) {
        for n in nodes {
            if let Some(pid) = find_focused_window_pid(n) {
                return Some(pid);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_adapter_creation() {
        let adapter = LinuxAdapter::new();
        assert_eq!(adapter.platform(), Platform::Linux);
    }

    #[test]
    fn test_display_server_detection() {
        // 在 CI 环境中可能是 Unknown，这没关系
        let ds = LinuxAdapter::detect_display_server();
        assert!(matches!(
            ds,
            DisplayServer::X11 | DisplayServer::Wayland | DisplayServer::Unknown
        ));
    }

    #[test]
    fn test_screenshot_path() {
        let adapter = LinuxAdapter::new();
        let path = adapter.screenshot_path();
        assert!(path.to_string_lossy().contains("screenshot-"));
        assert!(path.to_string_lossy().ends_with(".png"));
    }

    #[test]
    fn test_find_focused_window_name() {
        let tree = serde_json::json!({
            "name": "root",
            "focused": false,
            "nodes": [{
                "name": "terminal",
                "focused": true,
                "pid": 1234
            }]
        });
        assert_eq!(find_focused_window_name(&tree), Some("terminal".to_string()));
        assert_eq!(find_focused_window_pid(&tree), Some(1234));
    }
}
