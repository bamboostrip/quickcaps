//! ck-core —— QuickCaps 的共享模型层
//!
//! 模块划分：
//! - [`keys`]     键位 DSL（`^c`、`left*3`、`(a b)*2`）
//! - [`action`]   49 个动作枚举 + 解析
//! - [`binding`]  Action / TapHold / ModTap / LongPress
//! - [`config`]   keymap.jsonc 模型、jsonc 解析、默认方案
//! - [`settings`] user_settings
//! - [`ipc`]      QxRequest/QxResponse、/qxe /qxb /qxf 路由表
//! - [`i18n`]     用户可见文案的双语映射

pub mod action;
pub mod binding;
pub mod config;
pub mod i18n;
pub mod ipc;
pub mod keys;
pub mod settings;

pub const APP_NAME: &str = "QuickCaps";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ENGINE_EXE: &str = "QuickCaps.exe";
pub const UI_EXE: &str = "QuickCapsUI.exe";
pub const KEYMAP_FILE: &str = "keymap.jsonc";
pub const DB_FILE: &str = "quickcaps_engine.sqlite3";
pub const APP_DATA_DIR_NAME: &str = "QuickCaps";
