//! 进程间协议 —— QxRequest / QxResponse 与 /qxe /qxb /qxf 三组路由。
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 环境变量名
pub mod env_keys {
    pub const LOCALE: &str = "LOCALE";
    pub const HOST_APP_VERSION: &str = "HOST_APP_VERSION";
    pub const LOG_LEVEL: &str = "LOG_LEVEL";
    pub const LOG_DIR_NAME: &str = "LOG_DIR_NAME";
    pub const SOCKET_PORT: &str = "SOCKET_PORT";
    pub const SOCKET_TOKEN: &str = "SOCKET_TOKEN";
    pub const APP_DATA_DIR_NAME: &str = "APP_DATA_DIR_NAME";
}

pub mod routes {
    // /qxe —— UI → 引擎 命令
    pub const ENVIRONMENT: &str = "/qxe/environment";
    pub const CONFIG: &str = "/qxe/config";
    /// 独立路由
    pub const CONFIG_RAW: &str = "/qxe/config/raw";
    pub const CONFIG_STATUS: &str = "/qxe/config/status";
    pub const CONFIG_SAVE: &str = "/qxe/config/save";
    pub const CONFIG_RESET: &str = "/qxe/config/reset";
    pub const CONFIG_APPEND_ITEM: &str = "/qxe/config/append-item";
    pub const CONFIG_REVEAL: &str = "/qxe/config/reveal";
    pub const CONFIG_OPEN_IN_EDITOR: &str = "/qxe/config/open-in-editor";
    pub const USER_SETTINGS: &str = "/qxe/user-settings";
    pub const USER_SETTINGS_SET: &str = "/qxe/user-settings/set";
    pub const HOTKEY_RECORDING_START: &str = "/qxe/keyset/recording-start";
    pub const HOTKEY_RECORDING_STOP: &str = "/qxe/keyset/recording-stop";
    pub const LAYER_STACK: &str = "/qxe/layer-stack";
    pub const APP_RULES_ADD: &str = "/qxe/app-rules/add";
    pub const APP_RULES_REMOVE: &str = "/qxe/app-rules/remove";
    pub const SCHEMES: &str = "/qxe/schemes";
    pub const SCHEMES_ACTIVE: &str = "/qxe/schemes/active";
    pub const SCHEMES_CREATE: &str = "/qxe/schemes/create";
    pub const SCHEMES_DELETE: &str = "/qxe/schemes/delete";
    pub const SCHEMES_OPEN_DIR: &str = "/qxe/schemes/open-dir";
    pub const KEY_SEQUENCE_STATUS: &str = "/qxe/key-sequence/status";
    pub const LAYER_PUSH: &str = "/qxe/layer/push";
    pub const LAYER_POP: &str = "/qxe/layer/pop";
    pub const SHOW_WINDOW: &str = "/qxe/utils/show-window";
    pub const SHOW_TOAST: &str = "/qxe/utils/show-toast";
    /// 暂停/恢复：托盘右键菜单与偏好设置共用同一路由
    pub const TOGGLE_PAUSE: &str = "/qxe/utils/toggle-pause";
    pub const CLIPBOARD_LIST: &str = "/qxe/clipboard/list";
    pub const CLIPBOARD_PASTE: &str = "/qxe/clipboard/paste";
    pub const CLIPBOARD_DELETE: &str = "/qxe/clipboard/delete";
    pub const CLIPBOARD_CLEAR: &str = "/qxe/clipboard/clear";
    pub const WINDOW_BINDINGS: &str = "/qxe/cx/window-bindings";
    pub const APP_INFO: &str = "/qxe/app-info";
    pub const COMMANDS: &str = "/qxe/commands";
    pub const RUN_ACTION: &str = "/qxe/action/run";
    pub const APP_RULES: &str = "/qxe/app-rules";
    pub const RELOAD_CONFIG: &str = "/qxe/config/reload";
    pub const QUIT: &str = "/qxe/app/quit";
    pub const DEBUG_LOG: &str = "/qxe/debug/log";
    /// `/qxe/debug/socket-sessions`：当前 WebSocket 会话列表
    pub const DEBUG_SOCKET_SESSIONS: &str = "/qxe/debug/socket-sessions";
    /// 最近 IPC 请求流水，供界面「IPC 调试」页展示
    pub const DEBUG_IPC_LOG: &str = "/qxe/debug/ipc-log";
    /// 清空请求流水
    pub const DEBUG_IPC_LOG_CLEAR: &str = "/qxe/debug/ipc-log/clear";
    pub const WS_CONNECT: &str = "/qxe/ws-connect";

    pub const CONFIG_PATH: &str = "/qxe/config/path";
    pub const SETTING_START_AT_LOGIN: &str = "/qxe/user-settings/general/is-start-at-login";
    pub const HOTKEY_ACTIVE_SCHEME: &str = "/qxe/user-settings/hotkey/active-key-scheme";
    pub const HOTKEY_SET_CUSTOM_SCHEME: &str = "/qxe/user-settings/hotkey/set-custom-key-scheme";
    pub const HOTKEY_APPEND_CUSTOM_SCHEME: &str = "/qxe/user-settings/hotkey/append-custom-key-scheme";
    pub const HOTKEY_REMOVE_CUSTOM_SCHEME: &str = "/qxe/user-settings/hotkey/remove-custom-key-scheme";

    // /qxb —— 窗口控制
    pub const WINDOW_CLOSE: &str = "/qxb/window/close";
    pub const WINDOW_ACTIVATE: &str = "/qxb/window/activate";
    pub const WINDOW_TOGGLE: &str = "/qxb/window/toggle";
    pub const WINDOW_MINIMIZE: &str = "/qxb/window/minimize";
    pub const HEALTH_CHECK: &str = "/qxb/health-check";
    pub const ENVIRONMENT_QXB: &str = "/qxb/environment";
    pub const EXIT: &str = "/qxb/exit";
    pub const TOAST_SHOW: &str = "/qxb/toast/show";
    pub const TOAST_HIDE: &str = "/qxb/toast/hide";

    // /qxf —— 引擎 → UI 推送
    pub const EVT_CONFIG_RELOADED: &str = "/qxf/config/reloaded";
    pub const EVT_CONFIG_ERROR: &str = "/qxf/config/error";
    pub const EVT_CONFIG_WARNING: &str = "/qxf/config/warning";
    pub const EVT_LAYER_CHANGED: &str = "/qxf/layer/changed";
    pub const EVT_SHOW_WINDOW: &str = "/qxf/show-window";
    pub const EVT_TOAST: &str = "/qxf/toast";
    pub const EVT_CLIPBOARD_UPDATED: &str = "/qxf/clipboard/updated";
    pub const EVT_KEYSTROKE: &str = "/qxf/keystroke";
    pub const EVT_RECORDING: &str = "/qxf/keyset/recording";
    pub const EVT_KEY_SEQUENCE: &str = "/qxf/key-sequence/progress";
    pub const EVT_WINDOW_BINDINGS: &str = "/qxf/window-bindings/changed";
    pub const EVT_WINDOW_ACTION: &str = "/qxf/window/action";
    pub const EVT_LOCALE: &str = "/qxf/locale";
    /// 暂停状态变化（托盘菜单 / 设置页都可能触发，界面按钮要跟着变）
    pub const EVT_PAUSED: &str = "/qxf/paused";
    /// 用户设置变化（托盘菜单改了开关，已打开的设置页要同步）
    pub const EVT_USER_SETTINGS: &str = "/qxf/user-settings/changed";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QxRequest {
    #[serde(default)]
    pub id: u64,
    pub path: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QxResponse {
    #[serde(default)]
    pub id: u64,
    /// Ok | Unauthorized | InternalError | NotFound
    pub status: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl QxResponse {
    pub fn ok(id: u64, data: Value) -> Self {
        Self { id, status: "Ok".into(), data, error: None }
    }
    pub fn err(id: u64, msg: impl Into<String>) -> Self {
        Self {
            id,
            status: "InternalError".into(),
            data: Value::Null,
            error: Some(msg.into()),
        }
    }
    pub fn unauthorized(id: u64) -> Self {
        Self {
            id,
            status: "Unauthorized".into(),
            data: Value::Null,
            error: Some("invalid token or origin".into()),
        }
    }
    pub fn not_found(id: u64, path: &str) -> Self {
        Self {
            id,
            status: "NotFound".into(),
            data: Value::Null,
            error: Some(format!("unhandled request -> {path}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub path: String,
    pub data: Value,
}
