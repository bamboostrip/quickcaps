//! 偏好设置的数据层：旧版 `store` + `loadAll` 的移植。
//!
//! - [`state()`]：全局信号 [`PrefsState`]，environment / config / status / user-settings 四份回复 +
//!   当前层 + 连接状态；视图只读它，所有改动经 [`set_settings`] 走引擎再回写。
//! - [`load_all`]：四个请求并发（同旧版 `Promise.all`），任一失败整体算失败（`connected = false`）。
//! - [`follow`]：窗口生命周期内的任务（Phase 1 的 `follow` 模式）：先 `load_all`，再订阅引擎事件
//!   （config/reloaded → 重载；user-settings/changed → 合并补丁、只改语言时跳过；paused → env.paused；
//!   layer/changed → layer），外加每秒一拍：运行时长实时跳动、断线重连后自动重载。
//! - [`tab()`]：选中的标签页，全局信号，关窗再开仍在；`CK_TAB=<id>` 环境变量可指定初始页（调试 / 截图用）。
//!
//! 设置真源是整份 JSON（`settings`），强类型 [`ck_core::settings::UserSettings`] 解析成功时缓存在 `typed`
//! （引擎加了字段 / 改了类型时解析失败就用 JSON 路径读，界面不至于空掉）。
use std::time::{Duration, Instant};

use futures_util::future::try_join;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{
    ipc::{self, IpcHandle},
    locale, theme,
};

/// 全部标签页，顺序同旧版侧栏。
pub const TABS: &[&str] = &["general", "keymap", "schemes", "advanced", "apps", "about"];

/// 选中的标签页（全局信号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab(pub &'static str);

impl Default for Tab {
    fn default() -> Self {
        Self(env_tab())
    }
}

/// 初始标签：`CK_TAB` 环境变量（在 [`TABS`] 里才认），默认 general。
fn env_tab() -> &'static str {
    match std::env::var("CK_TAB") {
        Ok(name) => TABS.iter().copied().find(|t| *t == name).unwrap_or("general"),
        Err(_) => "general",
    }
}

pub fn tab() -> Signal<Tab> {
    global::<Tab>()
}

/// 偏好设置页拿到的全部数据。
#[derive(Clone, Debug)]
pub struct PrefsState {
    /// `/qxe/environment`：app_version / data_dir / config_path / socket_port / paused / uptime_secs / locale。
    pub env: Value,
    /// `/qxe/config` 的 `config`（结构化 keymap）。
    pub config: Value,
    /// `/qxe/config` 的 `raw`（jsonc 原文）。
    pub raw: String,
    /// `/qxe/config/status`：valid / errors / layer_count / item_count。
    pub status: Value,
    /// `/qxe/user-settings` 整份 JSON（真源；没加载前为 Null）。
    pub settings: Value,
    /// `settings` 解析成的强类型模型（解析失败为 None，界面退回 JSON 路径）。
    pub typed: Option<ck_core::settings::UserSettings>,
    /// 当前层（`/qxf/layer/changed`）。
    pub layer: String,
    /// `load_all` 成功过一次。
    pub loaded: bool,
    /// 最近一次 `load_all` 的失败原因（成功后清空）。
    pub error: Option<String>,
    /// IPC 句柄现在是否连着（每秒一拍刷新）。
    pub online: bool,
    /// 加载那一刻的 `uptime_secs` 与本地时刻：显示时加上经过的时间。
    pub uptime_base: (u64, Instant),
    /// 每秒 +1：让「已运行」实时重绘。
    pub tick: u64,
}

impl Default for PrefsState {
    fn default() -> Self {
        Self {
            env: Value::Null,
            config: Value::Null,
            raw: String::new(),
            status: Value::Null,
            settings: Value::Null,
            typed: None,
            layer: "base".into(),
            loaded: false,
            error: None,
            online: ipc::handle().is_some_and(IpcHandle::is_connected),
            uptime_base: (0, Instant::now()),
            tick: 0,
        }
    }
}

/// `typed` 由 `settings` 派生，比较时忽略；`tick` / `online` 也不算「数据变了」。
impl PartialEq for PrefsState {
    fn eq(&self, other: &Self) -> bool {
        self.env == other.env
            && self.config == other.config
            && self.raw == other.raw
            && self.status == other.status
            && self.settings == other.settings
            && self.layer == other.layer
            && self.loaded == other.loaded
            && self.error == other.error
    }
}

/// 全局状态信号（引擎线程读写）。
pub fn state() -> Signal<PrefsState> {
    global::<PrefsState>()
}

impl PrefsState {
    /// `settings.<ns>.<key>`（没有就是 Null）。
    pub fn get(&self, ns: &str, key: &str) -> &Value {
        &self.settings[ns][key]
    }

    pub fn bool(&self, ns: &str, key: &str) -> Option<bool> {
        self.get(ns, key).as_bool()
    }

    pub fn u32(&self, ns: &str, key: &str) -> Option<u32> {
        self.get(ns, key).as_u64().and_then(|v| u32::try_from(v).ok())
    }

    pub fn string(&self, ns: &str, key: &str) -> Option<String> {
        self.get(ns, key).as_str().map(str::to_owned)
    }

    /// 主题偏好：设置里的 `general.theme`（没加载时用 CK_THEME 的解析结果）。
    pub fn theme(&self) -> &'static str {
        match self.string("general", "theme") {
            Some(raw) => theme::parse_pref(&raw),
            None => theme::preferred(),
        }
    }

    /// 语言偏好：设置里的 `general.locale`（规范化），没加载时用当前运行语言。
    pub fn locale(&self) -> &'static str {
        self.string("general", "locale")
            .map(|raw| ck_core::i18n::normalize(&raw))
            .unwrap_or_else(locale::current)
    }

    /// 是否已暂停（env.paused）。
    pub fn paused(&self) -> bool {
        self.env["paused"].as_bool().unwrap_or(false)
    }

    /// 已运行秒数：加载时的值 + 本地经过的时间。
    pub fn uptime_secs(&self) -> u64 {
        self.uptime_base.0 + self.uptime_base.1.elapsed().as_secs()
    }

    /// 用一份完整的 user-settings 回复替换设置；返回主题偏好是否变了
    /// （调用方在引擎线程上 `theme::apply`——这里不碰 NSH，单元测试里也能直接调）。
    pub fn apply_settings(&mut self, settings: &Value) -> bool {
        let before = self.theme();
        self.settings = settings.clone();
        self.typed = serde_json::from_value::<ck_core::settings::UserSettings>(settings.clone()).ok();
        self.theme() != before
    }

    /// 用 `/qxe/user-settings/set` 之后的四份回复整体替换。
    pub fn apply_loaded(&mut self, env: Value, config: Value, raw: String, status: Value, settings: Value) -> bool {
        self.env = env;
        self.config = config;
        self.raw = raw;
        self.status = status;
        self.uptime_base = (self.env["uptime_secs"].as_u64().unwrap_or(0), Instant::now());
        self.loaded = true;
        self.error = None;
        self.apply_settings(&settings)
    }

    /// `/qxe/environment` 到手后的语言校准（重连 / 引擎重启后覆盖旧值）。
    pub fn apply_env_locale(&self) {
        locale::apply_environment(&self.env);
    }
}

/// 旧版 `isLocaleOnlyPayload`：事件只改了语言，设置页不必重载。
pub fn is_locale_only_payload(data: &Value) -> bool {
    let Some(obj) = data.as_object() else {
        return false;
    };
    let only = |obj: &serde_json::Map<String, Value>, key: &str| obj.len() == 1 && obj.contains_key(key);
    let locale = |v: &Value| v["locale"].as_str().is_some_and(|s| !s.trim().is_empty());
    if only(obj, "locale") {
        return data["locale"].as_str().is_some();
    }
    for wrapper in ["general", "data", "settings", "patch"] {
        if only(obj, wrapper) {
            let inner = &data[wrapper];
            if inner.as_object().is_some_and(|m| only(m, "locale")) {
                return locale(inner);
            }
            if inner.as_object().is_some_and(|m| only(m, "general")) {
                return inner["general"].as_object().is_some_and(|g| only(g, "locale")) && locale(&inner["general"]);
            }
        }
    }
    obj.len() == 2 && obj.contains_key("key") && obj.contains_key("value")
        && data["key"].as_str() == Some("general.locale")
}

/// 事件里带的补丁只合并已知命名空间（引擎可能捎带 `ok: true` 之类的字段）。
pub fn merge_settings_patch(settings: &mut Value, patch: &Value) -> bool {
    const NAMESPACES: &[&str] = &[
        "version", "hotkey", "general", "feedback", "clipboard", "cheat_sheet", "hud", "window_binding", "meta"
    ];
    let mut changed = false;
    if let (Some(target), Some(source)) = (settings.as_object_mut(), patch.as_object()) {
        for ns in NAMESPACES {
            if let Some(value) = source.get(*ns) {
                match (target.get_mut(*ns), value) {
                    (Some(Value::Object(t)), Value::Object(s)) => {
                        for (k, v) in s {
                            if t.get(k) != Some(v) {
                                t.insert(k.clone(), v.clone());
                                changed = true;
                            }
                        }
                    }
                    (None, v) => {
                        target.insert((*ns).to_owned(), v.clone());
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
    }
    changed
}

/// 一条引擎事件；返回是否改变了状态（语言事件由根组件处理，这里不重复）。
pub fn apply_event(state: &Signal<PrefsState>, v: &Value) -> bool {
    let path = v["path"].as_str().unwrap_or("");
    let data = &v["data"];
    match path {
        p if p == ck_core::ipc::routes::EVT_PAUSED => {
            let paused = data["paused"].as_bool().unwrap_or(false);
            state.update(|s| {
                if let Some(env) = s.env.as_object_mut() {
                    env.insert("paused".into(), json!(paused));
                }
            });
            true
        }
        p if p == ck_core::ipc::routes::EVT_LAYER_CHANGED => {
            let layer = data["layer"].as_str().unwrap_or("base").to_owned();
            state.update(|s| s.layer = layer);
            true
        }
        p if p == ck_core::ipc::routes::EVT_USER_SETTINGS => {
            if is_locale_only_payload(data) {
                return false;
            }
            let before_theme = state.with(|s| s.theme());
            let mut merged = false;
            state.update(|s| {
                if let Value::Object(_) = s.settings {
                    if merge_settings_patch(&mut s.settings, data) {
                        s.typed = serde_json::from_value(s.settings.clone()).ok();
                        merged = true;
                    }
                }
            });
            if merged && state.with(|s| s.theme()) != before_theme {
                theme::apply(state.with(|s| s.theme()));
            }
            merged
        }
        _ => false,
    }
}

/// 旧版 `loadAll`：四个请求并发；任一失败 → 整体失败，状态标成未连接。
pub async fn load_all(state: Signal<PrefsState>) -> Result<(), String> {
    let Some(handle) = ipc::handle() else {
        let err = locale::tr("尚未连接到引擎（QuickCaps.exe 是否在运行？）");
        state.update(|s| {
            s.error = Some(err.clone());
            s.online = false;
        });
        return Err(err);
    };
    use ck_core::ipc::routes;
    let result = try_join(
        try_join(
            handle.request(routes::ENVIRONMENT, Value::Null),
            handle.request(routes::CONFIG, Value::Null),
        ),
        try_join(
            handle.request(routes::CONFIG_STATUS, Value::Null),
            handle.request(routes::USER_SETTINGS, Value::Null),
        ),
    )
    .await;
    match result {
        Ok(((env, cfg), (status, settings))) => {
            let mut theme_changed = false;
            state.update(|s| {
                s.online = handle.is_connected();
                theme_changed = s.apply_loaded(
                    env,
                    cfg["config"].clone(),
                    cfg["raw"].as_str().unwrap_or_default().to_owned(),
                    status,
                    settings,
                );
            });
            // 语言信号写在 update 之外：`Signal::update` 的闭包运行期间节点里没有值（NSH `take_signal_value`
            // → `UpdateGuard` 放回），在闭包里写语言信号会同步重跑读 state 的组件（键位页的层表），撞上
            // 「a signal always holds a value」（修复前每次 load_all 都记一条 ERROR）。
            state.with_untracked(|s| s.apply_env_locale());
            if theme_changed && !keep_launch_theme() {
                theme::apply(state.get_untracked().theme());
            }
            Ok(())
        }
        Err(e) => {
            log::warn!("加载偏好设置失败: {e}");
            state.update(|s| {
                s.error = Some(e.clone());
                s.online = handle.is_connected();
            });
            Err(e)
        }
    }
}

/// 旧版 `invoke('/qxe/user-settings/set', partial)`：部分合并，回复是整份设置，直接替换状态。
/// 失败时把错误文案原样抛给调用方（各处弹 alert / toast）。
pub async fn set_settings(partial: Value) -> Result<Value, String> {
    let Some(handle) = ipc::handle() else {
        return Err(locale::tr("尚未连接到引擎（QuickCaps.exe 是否在运行？）"));
    };
    let reply = handle
        .request(ck_core::ipc::routes::USER_SETTINGS_SET, partial)
        .await?;
    let mut theme_changed = false;
    state().update(|s| theme_changed = s.apply_settings(&reply));
    if theme_changed {
        theme::apply(state().get_untracked().theme());
    }
    Ok(reply)
}

/// 调试 / 截图用：设了 `CK_KEEP_THEME` 就不在加载后按保存的主题设置切外观，保持启动时的 `CK_THEME`
/// （用户的设置是 `system` 时跟着系统走，没法在浅色系统的机器上截深色图）。正常运行不设，无影响。
fn keep_launch_theme() -> bool {
    std::env::var_os("CK_KEEP_THEME").is_some()
}

/// 窗口生命周期内的任务：加载 → 订阅事件 → 每秒一拍。
pub async fn follow(state: Signal<PrefsState>) {
    let Some(handle) = ipc::handle() else {
        let _ = load_all(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的配置重载 / 设置变更事件被丢掉。
    let mut events = handle.subscribe();
    let _ = load_all(state.clone()).await;
    loop {
        let event = tokio::select! {
            received = events.recv() => match received {
                Ok(v) => Some(v),
                // 慢了丢几条不要紧：重载事件会整份重拉
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = timer(Duration::from_secs(1)) => {
                tick(state.clone(), handle.clone()).await;
                None
            }
        };
        let Some(v) = event else { continue };
        let path = v["path"].as_str().unwrap_or("");
        if path == ck_core::ipc::routes::EVT_CONFIG_RELOADED {
            let _ = load_all(state.clone()).await;
        } else {
            apply_event(&state, &v);
        }
    }
}

/// 每秒一拍：运行时长 +1；连上了却还没加载过、或连接状态翻转（断线后重连）时重载一次。
async fn tick(state: Signal<PrefsState>, handle: ipc::IpcHandle) {
    let online = handle.is_connected();
    let stale = state.with(|s| s.online != online || (!s.loaded && online));
    state.update(|s| s.tick = s.tick.wrapping_add(1));
    if stale {
        let _ = load_all(state).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(json_str: &str) -> Value {
        serde_json::from_str(json_str).unwrap()
    }

    #[test]
    fn locale_only_payloads_are_recognized_like_legacy() {
        assert!(is_locale_only_payload(&patch(r#"{"locale":"en-US"}"#)));
        assert!(is_locale_only_payload(&patch(r#"{"general":{"locale":"en-US"}}"#)));
        assert!(is_locale_only_payload(&patch(r#"{"data":{"locale":"zh-CN"}}"#)));
        assert!(is_locale_only_payload(&patch(r#"{"data":{"general":{"locale":"zh-CN"}}}"#)));
        assert!(is_locale_only_payload(&patch(r#"{"settings":{"general":{"locale":"zh-CN"}}}"#)));
        assert!(is_locale_only_payload(&patch(r#"{"key":"general.locale","value":"en-US"}"#)));
        // 不是纯语言：要重载
        assert!(!is_locale_only_payload(&patch(r#"{"general":{"is_start_at_login":true}}"#)));
        assert!(!is_locale_only_payload(&patch(r#"{"general":{"locale":"en-US","theme":"dark"}}"#)));
        assert!(!is_locale_only_payload(&patch(r#"{"general":{"locale":"en-US"},"ok":true}"#)));
        assert!(!is_locale_only_payload(&Value::Null));
        assert!(!is_locale_only_payload(&patch(r#"[]"#)));
    }

    #[test]
    fn settings_patch_merges_known_namespaces_only() {
        let mut settings = patch(r#"{"general":{"is_start_at_login":false,"theme":"dark"},"clipboard":{"max_history_size":200}}"#);
        let changed = merge_settings_patch(
            &mut settings,
            &patch(r#"{"general":{"is_start_at_login":true},"ok":true,"extra":1}"#),
        );
        assert!(changed);
        assert_eq!(settings["general"]["is_start_at_login"], json!(true));
        assert_eq!(settings["general"]["theme"], json!("dark"), "补丁没带的键不动");
        assert!(settings.get("ok").is_none(), "非命名空间字段不进设置");
        assert!(settings.get("extra").is_none());
        // 相同的补丁不算变化；新命名空间整个加进来
        assert!(!merge_settings_patch(&mut settings, &patch(r#"{"general":{"is_start_at_login":true}}"#)));
        assert!(merge_settings_patch(&mut settings, &patch(r#"{"hud":{"sequence_trace_show_menu":true}}"#)));
        assert_eq!(settings["hud"]["sequence_trace_show_menu"], json!(true));
    }

    #[test]
    fn typed_settings_parse_with_json_fallback() {
        let mut s = PrefsState::default();
        let full = ck_core::settings::UserSettings::new();
        s.apply_settings(&serde_json::to_value(&full).unwrap());
        assert!(s.typed.is_some(), "引擎回复的整份设置能解析成强类型");
        assert_eq!(s.theme(), "system");
        assert_eq!(s.locale(), "zh-CN");
        assert_eq!(s.u32("clipboard", "max_history_size"), Some(200));
        // 字段缺失 / 类型不对：退回 JSON，界面照常读
        s.apply_settings(&patch(r#"{"general":{"theme":"light","locale":"en-US","is_start_at_login":true}}"#));
        assert!(s.typed.is_none());
        assert_eq!(s.theme(), "light");
        assert_eq!(s.locale(), "en-US");
        assert_eq!(s.bool("general", "is_start_at_login"), Some(true));
        assert_eq!(s.bool("general", "nope"), None);
        assert_eq!(s.u32("general", "locale"), None);
    }

    #[test]
    fn uptime_and_paused_read_env() {
        let mut s = PrefsState::default();
        s.apply_loaded(
            patch(r#"{"paused":true,"uptime_secs":42}"#),
            Value::Null,
            String::new(),
            Value::Null,
            Value::Null,
        );
        assert!(s.loaded && s.error.is_none());
        assert!(s.paused());
        assert!(s.uptime_secs() >= 42, "至少是加载时的值");
        assert_eq!(s.theme(), crate::theme::preferred(), "没有设置时用 CK_THEME");
    }

    #[test]
    fn default_tab_follows_env_or_general() {
        // 测试进程里不设 CK_TAB
        assert_eq!(env_tab(), "general");
        assert!(TABS.contains(&"schemes"));
    }
}
