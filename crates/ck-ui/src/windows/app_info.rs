//! 关于窗口（Dialog）：旧版 `renderAppInfo` 的移植。
//!
//! 小窗外壳（标题「关于」+ 关闭按钮）+ 品牌行（logo 方块、名称、`v<app_version>`）+ 一句简介 + 三行等宽说明
//! （引擎 / 界面 / IPC）。名称 / 简介 / 引擎 / IPC 来自 `/qxe/app-info`，版本来自 `/qxe/environment`；
//! 「界面」一行是界面自己的描述（引擎的 `ui` 字段还写着 Tauri 2 + WebView2，与偏好设置「关于」页保持一致）。
//! 两个请求各自失败按空处理（旧版各自 `.catch(() => ({}))`），名称退回「快键 QuickCaps」。关闭按钮只藏窗口。
use nsh_core::prelude::*;
use serde_json::Value;

use crate::{
    ipc,
    widgets,
    windows::preferences::l10n,
};

/// 「界面」一行（与偏好设置「关于」页一致；引擎给的 `ui` 字段仍是 Tauri 2 + WebView2，不用它）。
pub const UI_DESCRIPTION: &str = "NSH（Native Shell）纯 Rust";

/// 引擎没给名称时的默认值（旧版 `info.name || '快键 QuickCaps'`）。
pub const DEFAULT_NAME: &str = "快键 QuickCaps";

/// 关于窗口的数据（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct InfoState {
    /// 拉过一次（成功或失败）。
    pub loaded: bool,
    pub name: String,
    /// `v` 后面的版本号（`environment.app_version`），可以为空。
    pub version: String,
    pub note: String,
    pub engine: String,
    pub ipc: String,
}

/// 由 `/qxe/environment` 与 `/qxe/app-info` 的回复拼出数据（缺的 / 失败的按空，名称退回默认）。
pub fn from_parts(env: &Value, info: &Value) -> InfoState {
    let field = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_owned();
    let mut name = field(info, "name");
    if name.is_empty() {
        name = DEFAULT_NAME.to_owned();
    }
    InfoState {
        loaded: true,
        name,
        version: field(env, "app_version"),
        note: field(info, "note"),
        engine: field(info, "engine"),
        ipc: field(info, "ipc"),
    }
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<InfoState> {
    global::<InfoState>()
}

/// 两个请求各自失败按空处理（旧版各自 `.catch(() => ({}))`）。
async fn lenient(handle: ipc::IpcHandle, path: &'static str) -> Value {
    match handle.request(path, Value::Null).await {
        Ok(reply) => reply,
        Err(e) => {
            log::warn!("读取 {path} 失败: {e}");
            Value::Null
        }
    }
}

/// 拉一次 `/qxe/environment` + `/qxe/app-info` 写进状态。
pub async fn fetch(state: Signal<InfoState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    let (env, info) = futures_util::future::join(
        lenient(handle.clone(), ck_core::ipc::routes::ENVIRONMENT),
        lenient(handle.clone(), ck_core::ipc::routes::APP_INFO),
    )
    .await;
    state.set(from_parts(&env, &info));
}

/// 跟进引擎：拉一次 → 引擎再次 show 本窗口时重拉（版本 / 简介可能随引擎重启变化）。
async fn follow(state: Signal<InfoState>) {
    let Some(handle) = ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的 show 事件被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if super::cheat_sheet::is_show_event_for(&v, "app-info") => fetch(state.clone()).await,
            Ok(_) => {}
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `app-info` 窗口的内容。
#[component]
pub fn AppInfo() -> impl IntoElement {
    let state = state();
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 品牌行 + 简介 + 等宽说明（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<InfoState>) -> AnyElement {
    let name = {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            state.with(|s| s.name.clone())
        }
    };
    let version = {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            state.with(|s| format!("v{}", s.version))
        }
    };
    let note = {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            state.with(|s| s.note.clone())
        }
    };
    let line = |label: &'static str, field: fn(&InfoState) -> &String| {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            let value = state.with(|s| field(s).clone());
            if value.is_empty() {
                String::new()
            } else {
                format!("{} {value}", l10n::translate(label))
            }
        }
    };
    widgets::mini(
        l10n::tr("关于"),
        Some(widgets::close_button("app-info")),
        widgets::mini_body(
            view()
                .flex_col()
                .pt(px(2.8))
                .pb(px(11.2))
                .child(widgets::brand_row(name, version))
                .child(
                    text(note)
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .pt(px(10.0))
                        .text_color(widgets::secondary()),
                )
                .child(
                    view()
                        .flex_col()
                        .gap(px(4.0))
                        .mt(px(12.0))
                        .child(
                            widgets::mono(line("引擎", |s| &s.engine))
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .text_color(widgets::foreground()),
                        )
                        .child(
                            widgets::mono(move || {
                                crate::locale::signal().get();
                                l10n::translate(&format!("{} {UI_DESCRIPTION}", l10n::translate("界面")))
                            })
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(widgets::foreground()),
                        )
                        .child(
                            widgets::mono(line("IPC", |s| &s.ipc))
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .text_color(widgets::foreground()),
                        ),
                )
                .into_element(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn info_falls_back_like_legacy() {
        let s = from_parts(
            &json!({ "app_version": "1.2.3" }),
            &json!({ "name": "快键 QuickCaps", "note": "n", "engine": "e", "ui": "Tauri", "ipc": "i" }),
        );
        assert!(s.loaded);
        assert_eq!(s.name, "快键 QuickCaps");
        assert_eq!(s.version, "1.2.3");
        assert_eq!((s.note.as_str(), s.engine.as_str(), s.ipc.as_str()), ("n", "e", "i"));
        // 请求失败（Null）或字段缺失：空，名称退回默认
        let s = from_parts(&Value::Null, &Value::Null);
        assert_eq!(s.name, DEFAULT_NAME);
        assert_eq!((s.version.as_str(), s.note.as_str(), s.engine.as_str(), s.ipc.as_str()), ("", "", "", ""));
        let s = from_parts(&json!({ "app_version": 7 }), &json!({ "name": "" }));
        assert_eq!(s.name, DEFAULT_NAME, "空名称也退回");
        assert_eq!(s.version, "", "不是字符串按空");
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<InfoState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedAppInfo() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    #[test]
    fn app_info_renders_brand_note_and_mono_lines_headless() {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<InfoState>();
        *INJECT.lock() = Some(rx);
        tx.send(from_parts(
            &json!({ "app_version": "1.0.0" }),
            &json!({ "name": "快键 QuickCaps", "note": "CapsLock 增强工具", "engine": "Rust + Win32", "ipc": "axum WebSocket" }),
        ))
        .expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedAppInfo>());
        config.viewport = size(px(460.0), px(420.0));
        let mut app = nsh_testing::Headless::start(config).expect("headless 启动");
        app.wait_for("引擎 Rust + Win32").expect("引擎行");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "关于", "快", "快键 QuickCaps", "v1.0.0", "CapsLock 增强工具", "界面 NSH（Native Shell）纯 Rust", "IPC axum WebSocket",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!texts.contains("Tauri"), "引擎的 ui 字段不用: {texts}");
    }
}
