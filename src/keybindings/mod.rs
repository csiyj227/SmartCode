//! SmartCode 键绑定模块
//!
//! 可自定义的键盘快捷键系统。

pub mod types;
pub mod defaults;
pub mod parser;
pub mod loader;
pub mod resolver;
pub mod format;
pub mod reserved;
pub mod validate;

pub use types::{KeyBinding, KeyAction, KeySequence};
pub use resolver::{KeybindingResolver, ResolverContext};
pub use parser::KeyChord;
