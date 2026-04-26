//! Computer Use 模块
//!
//! 提供跨平台的计算机操作能力：截屏、鼠标、键盘、剪贴板等。
//! macOS 使用 screencapture + cliclick + osascript，
//! Linux 支持 X11（xdotool + scrot）和 Wayland（wtype + grim）。
//!
//! 对标 CC: `utils/computerUse/`

pub mod types;
pub mod executor;
pub mod macos_adapter;
pub mod linux_adapter;
