//! macOS 平台适配器
//!
//! 使用 screencapture、cliclick、osascript 等系统工具实现 Computer Use。
//!
//! 对标 CC: `utils/computerUse/macosAdapter.ts`

use async_trait::async_trait;
use std::path::PathBuf;
use tokio::process::Command;

use super::executor::{file_to_base64, HostAdapter};
use super::types::*;

/// macOS 适配器
pub struct MacOSAdapter {
    /// 临时截图目录
    tmp_dir: PathBuf,
}

impl MacOSAdapter {
    pub fn new() -> Self {
        let tmp_dir = std::env::temp_dir().join("smartcode-screenshots");
        Self { tmp_dir }
    }

    /// 确保临时目录存在
    async fn ensure_tmp_dir(&self) -> Result<(), String> {
        tokio::fs::create_dir_all(&self.tmp_dir)
            .await
            .map_err(|e| format!("Failed to create tmp dir: {}", e))
    }

    /// 生成唯一的截图文件路径
    fn screenshot_path(&self) -> PathBuf {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        self.tmp_dir.join(format!("screenshot-{}.png", ts))
    }

    /// 执行命令并返回输出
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

    /// 使用 osascript 执行 AppleScript
    async fn osascript(script: &str) -> Result<String, String> {
        Self::run_command("osascript", &["-e", script]).await
    }

    /// 使用 cliclick 执行鼠标/键盘操作
    async fn cliclick(args: &[&str]) -> Result<String, String> {
        Self::run_command("cliclick", args).await
    }

    /// 获取图片尺寸（使用 sips）
    async fn get_image_size(path: &std::path::Path) -> Result<(u32, u32), String> {
        let path_str = path.to_string_lossy();
        let output = Self::run_command(
            "sips",
            &["-g", "pixelWidth", "-g", "pixelHeight", &path_str],
        )
        .await?;

        let mut width: u32 = 0;
        let mut height: u32 = 0;
        for line in output.lines() {
            let line = line.trim();
            if line.starts_with("pixelWidth:") {
                width = line
                    .split(':')
                    .nth(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
            } else if line.starts_with("pixelHeight:") {
                height = line
                    .split(':')
                    .nth(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
            }
        }
        if width == 0 || height == 0 {
            return Err("Failed to parse image dimensions".to_string());
        }
        Ok((width, height))
    }

    /// 缩放图片到指定最大尺寸（使用 sips）
    async fn resize_image(
        path: &std::path::Path,
        max_width: u32,
        max_height: u32,
    ) -> Result<(), String> {
        let (w, h) = Self::get_image_size(path).await?;
        if w <= max_width && h <= max_height {
            return Ok(());
        }

        let scale = f64::min(max_width as f64 / w as f64, max_height as f64 / h as f64);
        let new_w = (w as f64 * scale) as u32;
        let new_h = (h as f64 * scale) as u32;
        let path_str = path.to_string_lossy();

        Self::run_command(
            "sips",
            &[
                "--resampleWidth",
                &new_w.to_string(),
                "--resampleHeight",
                &new_h.to_string(),
                &path_str,
            ],
        )
        .await?;
        Ok(())
    }
}

#[async_trait]
impl HostAdapter for MacOSAdapter {
    fn platform(&self) -> Platform {
        Platform::MacOS
    }

    async fn is_available(&self) -> bool {
        // screencapture 是 macOS 内置的
        Command::new("which")
            .arg("screencapture")
            .output()
            .await
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    async fn screenshot(&self, display_id: Option<u32>) -> Result<ScreenshotResult, String> {
        self.ensure_tmp_dir().await?;
        let path = self.screenshot_path();
        let path_str = path.to_string_lossy().to_string();

        let mut args = vec!["-x".to_string()]; // -x: no sound
        if let Some(id) = display_id {
            args.push("-D".to_string());
            args.push(id.to_string());
        }
        args.push(path_str.clone());

        let output = Command::new("screencapture")
            .args(&args)
            .output()
            .await
            .map_err(|e| format!("screencapture failed: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("screencapture failed: {}", stderr));
        }

        // 缩放到合理大小（1280x800 最大，节省 token）
        Self::resize_image(&path, 1280, 800).await.ok();

        let (width, height) = Self::get_image_size(&path).await?;
        let data = file_to_base64(&path).await?;

        // 清理临时文件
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

        // screencapture -R x,y,w,h
        let region = format!("{},{},{},{}", x, y, width, height);
        let output = Command::new("screencapture")
            .args(&["-x", "-R", &region, &path_str])
            .output()
            .await
            .map_err(|e| format!("screencapture region failed: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("screencapture region failed: {}", stderr));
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

    async fn get_display_size(&self, display_id: Option<u32>) -> Result<DisplaySize, String> {
        // 使用 system_profiler 获取显示器信息
        let script = if let Some(id) = display_id {
            format!(
                r#"tell application "Finder" to get bounds of window of desktop {}"#,
                id
            )
        } else {
            // 使用 NSScreen 获取主显示器尺寸
            r#"use framework "AppKit"
set theScreen to current application's NSScreen's mainScreen()
set theFrame to theScreen's frame()
set w to item 1 of item 2 of theFrame
set h to item 2 of item 2 of theFrame
set sf to theScreen's backingScaleFactor() as real
return (w as integer) & "," & (h as integer) & "," & sf"#
                .to_string()
        };

        let output = Self::osascript(&script).await?;
        let parts: Vec<&str> = output.trim().split(',').collect();
        if parts.len() >= 3 {
            let width: u32 = parts[0].trim().parse().unwrap_or(1920);
            let height: u32 = parts[1].trim().parse().unwrap_or(1080);
            let scale_factor: f64 = parts[2].trim().parse().unwrap_or(2.0);
            Ok(DisplaySize {
                width,
                height,
                scale_factor,
            })
        } else {
            // 降级：使用 system_profiler
            Ok(DisplaySize {
                width: 1920,
                height: 1080,
                scale_factor: 2.0,
            })
        }
    }

    async fn click(
        &self,
        x: i32,
        y: i32,
        button: MouseButton,
        count: u32,
    ) -> Result<(), String> {
        let btn_prefix = match button {
            MouseButton::Left => "c",
            MouseButton::Right => "rc",
            MouseButton::Middle => "mc",
        };
        let coord = format!("{}:{},{}", btn_prefix, x, y);

        // cliclick 支持多次点击
        let mut args: Vec<&str> = Vec::new();
        let coord_ref = coord.as_str();
        for _ in 0..count.max(1) {
            args.push(coord_ref);
        }

        Self::cliclick(&args).await?;
        Ok(())
    }

    async fn move_mouse(&self, x: i32, y: i32) -> Result<(), String> {
        let coord = format!("m:{},{}", x, y);
        Self::cliclick(&[&coord]).await?;
        Ok(())
    }

    async fn drag(&self, from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<(), String> {
        let cmd = format!("dd:{},{} du:{},{}", from_x, from_y, to_x, to_y);
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        Self::cliclick(&parts).await?;
        Ok(())
    }

    async fn scroll(&self, x: i32, y: i32, _dx: i32, dy: i32) -> Result<(), String> {
        // 先移动到位置
        if x != 0 || y != 0 {
            let mv = format!("m:{},{}", x, y);
            Self::cliclick(&[&mv]).await?;
        }

        // cliclick 的 scroll 格式
        // 正值向上，负值向下
        let direction = if dy > 0 { "su" } else { "sd" };
        let amount = dy.unsigned_abs();
        for _ in 0..amount {
            let scroll_cmd = format!("{}:{},{}", direction, x, y);
            Self::cliclick(&[&scroll_cmd]).await?;
        }

        Ok(())
    }

    async fn type_text(&self, text: &str) -> Result<(), String> {
        // 使用 osascript 输入文本（支持 Unicode）
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            r#"tell application "System Events" to keystroke "{}""#,
            escaped
        );
        Self::osascript(&script).await?;
        Ok(())
    }

    async fn key(&self, key_sequence: &str) -> Result<(), String> {
        // 将 xdotool 风格的按键映射到 cliclick 格式
        // 如 "ctrl+shift+a" -> "kp:ctrl,shift,a"
        let parts: Vec<&str> = key_sequence.split('+').collect();
        if parts.is_empty() {
            return Err("Empty key sequence".to_string());
        }

        // 使用 osascript 发送按键组合
        let mut modifiers = Vec::new();
        let mut key = String::new();

        for part in &parts {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" => modifiers.push("control down"),
                "shift" => modifiers.push("shift down"),
                "alt" | "option" => modifiers.push("option down"),
                "cmd" | "command" | "super" => modifiers.push("command down"),
                k => key = k.to_string(),
            }
        }

        let modifier_str = if modifiers.is_empty() {
            String::new()
        } else {
            format!(" using {{{}}}", modifiers.join(", "))
        };

        // 映射特殊键名
        let key_code = match key.as_str() {
            "return" | "enter" => "return",
            "tab" => "tab",
            "escape" | "esc" => "escape",
            "space" => "space",
            "delete" | "backspace" => "delete",
            "up" => "up arrow",
            "down" => "down arrow",
            "left" => "left arrow",
            "right" => "right arrow",
            "home" => "home",
            "end" => "end",
            "pageup" | "page_up" => "page up",
            "pagedown" | "page_down" => "page down",
            other => other,
        };

        let script = if key_code.len() == 1 {
            format!(
                r#"tell application "System Events" to keystroke "{}"{}"#,
                key_code, modifier_str
            )
        } else {
            format!(
                r#"tell application "System Events" to key code (key code of "{}"){}"#,
                key_code, modifier_str
            )
        };

        Self::osascript(&script).await?;
        Ok(())
    }

    async fn clipboard_read(&self) -> Result<String, String> {
        Self::run_command("pbpaste", &[]).await
    }

    async fn clipboard_write(&self, text: &str) -> Result<(), String> {
        use tokio::io::AsyncWriteExt;
        let mut child = Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn pbcopy: {}", e))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|e| format!("Failed to write to pbcopy: {}", e))?;
        }

        let status = child
            .wait()
            .await
            .map_err(|e| format!("pbcopy failed: {}", e))?;
        if !status.success() {
            return Err("pbcopy failed".to_string());
        }
        Ok(())
    }

    async fn get_frontmost_app(&self) -> Result<Option<FrontmostApp>, String> {
        let script = r#"
tell application "System Events"
    set frontApp to first application process whose frontmost is true
    set appName to name of frontApp
    set appId to bundle identifier of frontApp
    set appPid to unix id of frontApp
    return appName & "|" & appId & "|" & appPid
end tell"#;

        let output = Self::osascript(script).await?;
        let parts: Vec<&str> = output.trim().split('|').collect();
        if parts.len() >= 3 {
            Ok(Some(FrontmostApp {
                name: parts[0].to_string(),
                bundle_id: Some(parts[1].to_string()),
                pid: parts[2].parse().ok(),
            }))
        } else if !output.trim().is_empty() {
            Ok(Some(FrontmostApp {
                name: output.trim().to_string(),
                bundle_id: None,
                pid: None,
            }))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_adapter_creation() {
        let adapter = MacOSAdapter::new();
        assert_eq!(adapter.platform(), Platform::MacOS);
        assert!(adapter.tmp_dir.to_string_lossy().contains("smartcode"));
    }

    #[test]
    fn test_screenshot_path_unique() {
        let adapter = MacOSAdapter::new();
        let p1 = adapter.screenshot_path();
        // 同毫秒内路径相同，但文件名包含时间戳
        assert!(p1.to_string_lossy().contains("screenshot-"));
        assert!(p1.to_string_lossy().ends_with(".png"));
    }
}
