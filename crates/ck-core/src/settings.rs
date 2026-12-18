//! `user_settings` —— 用户设置模型
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeySettings {
    pub active_key_scheme_names: Vec<String>,
    pub built_in_key_schemes: Vec<String>,
    pub custom_key_schemes: Vec<String>,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            active_key_scheme_names: vec!["default".into()],
            built_in_key_schemes: vec!["default".into()],
            custom_key_schemes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub is_start_at_login: bool,
    pub is_auto_check_updates: bool,
    pub is_check_beta_update: bool,
    pub is_allow_send_usage: bool,
    pub is_auto_send_crash_report_in_silent: bool,
    pub show_command_pad: bool,
    pub locale: String,
    /// system | light | dark
    pub theme: String,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            is_start_at_login: false,
            is_auto_check_updates: true,
            is_check_beta_update: false,
            is_allow_send_usage: false,
            is_auto_send_crash_report_in_silent: false,
            show_command_pad: true,
            locale: "zh-CN".into(),
            theme: "system".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardSettings {
    pub max_history_size: u32,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            max_history_size: 200,
            thumbnail_width: 320,
            thumbnail_height: 200,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheatSheetSettings {
    pub is_window_pined: bool,
    pub is_close_on_caps_up: bool,
    /// 字段名沿用历史拼写 `hidden_grounps`（保持兼容）
    #[serde(rename = "hidden_grounps", alias = "hidden_groups")]
    pub hidden_grounps: Vec<String>,
}

impl Default for CheatSheetSettings {
    fn default() -> Self {
        Self {
            is_window_pined: false,
            is_close_on_caps_up: true,
            hidden_grounps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HudSettings {
    pub sequence_trace_show_menu: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FeedbackSettings {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WindowBindingSettings {
    pub is_launch_app_without_confirmation: bool,
    pub binding_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaSettings {
    #[serde(alias = "version_first_launch")]
    pub host_app_version_first_launch: String,
    #[serde(alias = "version_last_launch")]
    pub host_app_version_last_launch: String,
    pub time_first_launch: i64,
    pub time_last_launch: i64,
    #[serde(default)]
    pub launched_times: u64,
    #[serde(default)]
    pub is_develop_mode: bool,
    #[serde(default)]
    pub latest_crash_report_get_on_app_launch: Option<String>,
    #[serde(default)]
    pub latest_crash_report_get_on_feedback_send: Option<String>,
}

impl Default for MetaSettings {
    fn default() -> Self {
        let now = chrono_like_now();
        Self {
            host_app_version_first_launch: env!("CARGO_PKG_VERSION").into(),
            host_app_version_last_launch: env!("CARGO_PKG_VERSION").into(),
            time_first_launch: now,
            time_last_launch: now,
            launched_times: 1,
            is_develop_mode: false,
            latest_crash_report_get_on_app_launch: None,
            latest_crash_report_get_on_feedback_send: None,
        }
    }
}

fn chrono_like_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserSettings {
    pub version: String,
    pub hotkey: HotkeySettings,
    pub general: GeneralSettings,
    pub feedback: FeedbackSettings,
    pub clipboard: ClipboardSettings,
    pub cheat_sheet: CheatSheetSettings,
    pub hud: HudSettings,
    pub window_binding: WindowBindingSettings,
    pub meta: MetaSettings,
}

impl UserSettings {
    pub fn new() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").into(),
            ..Default::default()
        }
    }
}
