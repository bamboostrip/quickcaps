//! 快键 QuickCaps —— 界面进程（`QuickCapsUI.exe`）
//!
//! 结构：
//! - 通过环境变量拿到 `SOCKET_PORT` / `SOCKET_TOKEN` / `APP_DATA_DIR_NAME`
//! - 用 WebSocket 连引擎，所有业务走 `/qxe/*`
//! - 前端是静态资源（单页应用，由 Tauri 直接加载）
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

struct Outgoing {
    text: String,
}

/// 命令面板的 UI 状态（pad_* 命令）：
/// 打开面板前的前台窗口 label、当前候选、面板是否已初始化。
static PAD_PREV_WINDOW: Mutex<Option<String>> = Mutex::new(None);
static PAD_CANDIDATES: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static PAD_INITED: AtomicBool = AtomicBool::new(false);
/// 引擎运行时切语言时覆盖进程启动 env；新窗口标题也要用新值。
static RUNTIME_LOCALE: Mutex<Option<&'static str>> = Mutex::new(None);

fn current_locale() -> &'static str {
    if let Some(locale) = *RUNTIME_LOCALE.lock() {
        return locale;
    }
    let raw = std::env::var("CK_LOCALE")
        .or_else(|_| std::env::var(ck_core::ipc::env_keys::LOCALE))
        .unwrap_or_else(|_| "zh-CN".into());
    ck_core::i18n::normalize(&raw)
}

fn tr(source: impl AsRef<str>) -> String {
    ck_core::i18n::translate(current_locale(), source.as_ref())
}

fn tr_format(template: &str, values: &[&str]) -> String {
    ck_core::i18n::translate_format(current_locale(), template, values)
}

fn window_title(name: &str, locale: &str) -> &'static str {
    match (name, ck_core::i18n::is_english(locale)) {
        ("hud", _) => "HUD",
        ("toast", _) => "Toast",
        ("which-key", _) => "which-key",
        ("preferences", true) => "QuickCaps Preferences",
        ("cheat-sheet", true) => "Shortcut Cheat Sheet",
        ("edit-keymap", true) => "Edit Keymap",
        ("clipboard", true) => "Clipboard History",
        ("app-info", true) => "About QuickCaps",
        ("keyboard-map", true) => "Keyboard Map",
        ("command-pad", true) => "Command Palette",
        ("ipc-debug", true) => "IPC Debug",
        ("apps", true) => "App Rules",
        (_, true) => "QuickCaps",
        ("preferences", false) => "快键 QuickCaps 偏好设置",
        ("cheat-sheet", false) => "快捷键速查表",
        ("edit-keymap", false) => "编辑键位",
        ("clipboard", false) => "剪贴板历史",
        ("app-info", false) => "关于 快键 QuickCaps",
        ("keyboard-map", false) => "键盘图",
        ("command-pad", false) => "命令面板",
        ("ipc-debug", false) => "IPC 调试",
        ("apps", false) => "应用规则",
        (_, false) => "快键 QuickCaps",
    }
}

fn refresh_window_titles(app: &AppHandle, locale: &'static str) {
    for (label, window) in app.webview_windows() {
        let title = window_title(&label, locale);
        if let Err(e) = window.set_title(title) {
            log::warn!("更新窗口标题失败: {label}: {e}");
        }
    }
}

/// 更新界面进程的运行时语言；只有真正变化时才刷新标题。
fn apply_locale(locale: &'static str, app: Option<&AppHandle>) {
    let changed = {
        let mut runtime = RUNTIME_LOCALE.lock();
        if *runtime == Some(locale) {
            false
        } else {
            *runtime = Some(locale);
            true
        }
    };
    if changed {
        if let Some(app) = app {
            refresh_window_titles(app, locale);
        }
    }
}

/// 每次读取 environment 都用它校准语言，覆盖重连/引擎重启后的旧值。
fn apply_environment_locale(app: &AppHandle, env: &Value) {
    if let Some(raw) = env.get("locale").and_then(|v| v.as_str()) {
        apply_locale(ck_core::i18n::normalize(raw), Some(app));
    }
}

/// IPC 请求 id -> 一次性回复通道
type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct IpcState {
    tx: mpsc::UnboundedSender<Outgoing>,
    pending: PendingMap,
    next_id: AtomicU64,
    connected: Arc<AtomicBool>,
}

impl IpcState {
    async fn request(&self, path: &str, data: Value) -> Result<Value, String> {
        if !self.connected.load(Ordering::Relaxed) {
            return Err(tr("尚未连接到引擎（QuickCaps.exe 是否在运行？）"));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        let payload = json!({ "id": id, "path": path, "method": "POST", "data": data });
        self.tx
            .send(Outgoing { text: payload.to_string() })
            .map_err(|_| tr("发送失败：连接已关闭"))?;
        match tokio::time::timeout(Duration::from_secs(6), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(tr("引擎没有响应")),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(tr("请求超时"))
            }
        }
    }
}

#[tauri::command]
async fn socket_request(
    path: String,
    data: Option<Value>,
    state: tauri::State<'_, Arc<IpcState>>,
) -> Result<Value, String> {
    let st = state.inner().clone();
    st.request(&path, data.unwrap_or(Value::Null)).await
}

#[derive(Serialize)]
struct WindowInfo {
    label: String,
    visible: bool,
}

#[tauri::command]
async fn list_windows(app: AppHandle) -> Vec<WindowInfo> {
    app.webview_windows()
        .iter()
        .map(|(label, w)| WindowInfo {
            label: label.clone(),
            visible: w.is_visible().unwrap_or(false),
        })
        .collect()
}

/// 窗口 label 同时接受 PascalCase 与 kebab-case，双向兼容。
fn canonical_window(name: &str) -> &str {
    match name {
        "Preferences" => "preferences",
        "CheatSheet" => "cheat-sheet",
        "EditKeymap" => "edit-keymap",
        "AppInfo" => "app-info",
        "Hud" => "hud",
        "Toast" => "toast",
        "CommandPad" => "command-pad",
        _ => name,
    }
}

#[tauri::command]
async fn show_window_no_activate(app: AppHandle, window: String) -> Result<(), String> {
    let w = ensure_window(&app, canonical_window(&window))?;
    let _ = w.show();
    let _ = w.unminimize();
    Ok(())
}

#[tauri::command]
async fn hide_window_no_activate(app: AppHandle, window: String) -> Result<(), String> {
    // 隐藏一个还没创建过的窗口没有意义：以前这里走 ensure_window 会顺手把窗口建出来
    if let Some(w) = app.get_webview_window(canonical_window(&window)) {
        let _ = w.hide();
    }
    Ok(())
}

/// 浮层窗口（HUD / toast / which-key / 速查表）显示时不抢焦点
fn is_overlay(window: &str) -> bool {
    matches!(window, "hud" | "toast" | "which-key" | "cheat-sheet")
}

/// 统一执行一次窗口动作：hide / close 绝不隐式创建窗口。
fn apply_window_action(app: &AppHandle, window: &str, action: &str) -> Result<(), String> {
    let name = canonical_window(window);
    match action {
        "hide" => {
            if let Some(w) = app.get_webview_window(name) {
                let _ = w.hide();
            }
        }
        "close" => {
            if let Some(w) = app.get_webview_window(name) {
                let _ = w.close();
            }
        }
        "activate" => {
            let w = ensure_window(app, name)?;
            let _ = w.show();
            let _ = w.set_focus();
        }
        "show" => {
            let w = ensure_window(app, name)?;
            let _ = w.show();
            let _ = w.unminimize();
            if !is_overlay(name) {
                let _ = w.set_focus();
            }
        }
        "toggle" => {
            let w = ensure_window(app, name)?;
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
            } else {
                let _ = w.show();
                let _ = w.unminimize();
                if !is_overlay(name) {
                    let _ = w.set_focus();
                }
            }
        }
        other => return Err(tr_format("未知窗口操作 {}", &[other])),
    }
    Ok(())
}

#[tauri::command]
async fn window_activate(app: AppHandle, window: String) -> Result<(), String> {
    let w = ensure_window(&app, canonical_window(&window))?;
    let _ = w.set_focus();
    Ok(())
}

#[tauri::command]
async fn hud_set_size_no_flash(app: AppHandle, width: u32, height: u32) -> Result<(), String> {
    let w = ensure_window(&app, "hud")?;
    w.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(width, height)))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn window_action(app: AppHandle, window: String, action: String) -> Result<(), String> {
    apply_window_action(&app, &window, &action)
}

/// `get_window_init_data label=`：返回窗口初始化数据。
/// 通过 `__window_init_data_queue__` 队列推给页面，同时同步返回等价数据。
#[tauri::command]
async fn get_window_init_data(
    app: AppHandle,
    label: Option<String>,
    state: tauri::State<'_, Arc<IpcState>>,
) -> Result<Value, String> {
    let label = label.unwrap_or_else(|| {
        app.webview_windows()
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "preferences".into())
    });
    let st = state.inner().clone();
    // 初始化数据取自引擎 environment；失败时给出最小可用集。
    let env = st
        .request("/qxb/environment", Value::Null)
        .await
        .unwrap_or_else(|_| json!({}));
    apply_environment_locale(&app, &env);
    Ok(json!({
        "label": label,
        "theme": std::env::var("CK_THEME").unwrap_or_else(|_| "dark".into()),
        "locale": current_locale(),
        "environment": env,
    }))
}

/// `reveal_path_in_file_manager invoked: path=`：
/// 用 `explorer.exe /select,<path>` 在资源管理器中定位文件。
#[tauri::command]
fn reveal_path_in_file_manager(path: String) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("empty path, aborting".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("spawn explorer failed: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

/// `frontend_log`：前端日志桥。
#[tauri::command]
fn frontend_log(level: Option<String>, message: String) {
    let level = level.unwrap_or_else(|| "info".into());
    log::info!("[frontend:{level}] {message}");
}

/// `custom_show_toast`：UI 侧自定义 toast。
#[tauri::command]
async fn custom_show_toast(
    state: tauri::State<'_, Arc<IpcState>>,
    message: String,
    duration: Option<u64>,
) -> Result<(), String> {
    let st = state.inner().clone();
    let mut data = json!({ "message": message });
    if let Some(d) = duration {
        data["duration"] = json!(d);
    }
    st.request("/qxb/toast/show", data).await.map(|_| ())
}

/// `local_window_commands` 权限集：
/// 批量窗口命令（每个元素 {window, action}），等价于多次 window_action。
#[tauri::command]
async fn local_window_commands(
    app: AppHandle,
    commands: Vec<Value>,
) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for c in commands {
        let window = c.get("window").and_then(|v| v.as_str()).unwrap_or("");
        let action = c.get("action").and_then(|v| v.as_str()).unwrap_or("show");
        apply_window_action(&app, window, action)?;
        done.push(format!("{}:{action}", canonical_window(window)));
    }
    Ok(done)
}

/// `pad_init`：命令面板初始化
#[tauri::command]
fn pad_init() -> Result<Value, String> {
    PAD_INITED.store(true, Ordering::Relaxed);
    Ok(json!({ "ok": true }))
}

/// `pad_edit`：编辑面板输入
#[tauri::command]
fn pad_edit(text: String) -> Result<Value, String> {
    // 候选过滤由前端完成；这里记录最近一次输入供调试/恢复
    log::debug!("pad_edit: {text}");
    Ok(json!({ "text": text }))
}

/// `pad_fire`：执行选中命令
#[tauri::command]
async fn pad_fire(
    state: tauri::State<'_, Arc<IpcState>>,
    item: Value,
) -> Result<Value, String> {
    let st = state.inner().clone();
    let layer = item.get("layer").and_then(|v| v.as_str()).unwrap_or("");
    let keys = item.get("keys").and_then(|v| v.as_str()).unwrap_or("");
    st.request("/qxe/action/run", json!({ "layer": layer, "keys": keys }))
        .await
}

/// `pad_surface_clear`：清空面板表面候选
#[tauri::command]
fn pad_surface_clear() -> Result<Value, String> {
    PAD_CANDIDATES.lock().clear();
    PAD_INITED.store(false, Ordering::Relaxed);
    Ok(json!({ "ok": true }))
}

/// `pad_list_candidates`：列出当前候选
#[tauri::command]
fn pad_list_candidates() -> Result<Vec<Value>, String> {
    Ok(PAD_CANDIDATES.lock().clone())
}

/// `pad_capture_prev_app`：
/// 记住打开命令面板前的前台窗口，关闭时恢复。
#[tauri::command]
fn pad_capture_prev_app(app: AppHandle) -> Result<Value, String> {
    // 取当前聚焦的窗口 label（命令面板即将抢占焦点）
    let focused = app
        .webview_windows()
        .into_values()
        .find(|w| w.is_focused().unwrap_or(false))
        .map(|w| w.label().to_string());
    *PAD_PREV_WINDOW.lock() = focused.clone();
    Ok(json!({ "window": focused }))
}

/// `pad_restore_prev_app`：恢复之前捕获的窗口焦点
#[tauri::command]
fn pad_restore_prev_app(app: AppHandle) -> Result<Value, String> {
    let prev = PAD_PREV_WINDOW.lock().clone();
    if let Some(label) = &prev {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.set_focus();
        }
    }
    *PAD_PREV_WINDOW.lock() = None;
    Ok(json!({ "window": prev }))
}

/// `job_attach` / `job_detach` / `job_resize`：
/// 命令面板里 job 子窗口的附加/分离/尺寸调整。
#[tauri::command]
fn job_attach(app: AppHandle, label: String) -> Result<Value, String> {
    let w = ensure_window(&app, canonical_window(&label))?;
    let _ = w.show();
    Ok(json!({ "attached": label }))
}

#[tauri::command]
fn job_detach(app: AppHandle, label: String) -> Result<Value, String> {
    let name = canonical_window(&label);
    if let Some(w) = app.get_webview_window(name) {
        let _ = w.hide();
    }
    Ok(json!({ "detached": label }))
}

#[tauri::command]
fn job_resize(app: AppHandle, label: String, width: u32, height: u32) -> Result<Value, String> {
    let name = canonical_window(&label);
    let w = ensure_window(&app, name)?;
    w.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(width, height)))
        .map_err(|e| e.to_string())?;
    Ok(json!({ "width": width, "height": height }))
}

fn ensure_window(app: &AppHandle, name: &str) -> Result<tauri::WebviewWindow, String> {
    // 串行化创建，避免多窗口同时收到 show 事件时重复建窗
    static CREATE_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _guard = CREATE_LOCK.lock();
    let name = canonical_window(name);
    if let Some(w) = app.get_webview_window(name) {
        return Ok(w);
    }
    let (w, h, always_on_top, decorations, skip_taskbar) = match name {
        "preferences" => (1000.0, 700.0, false, true, false),
        "cheat-sheet" => (860.0, 620.0, true, false, false),
        "edit-keymap" => (760.0, 640.0, false, true, false),
        "clipboard" => (460.0, 560.0, true, false, false),
        "app-info" => (460.0, 420.0, true, false, false),
        "hud" => (320.0, 72.0, true, false, true),
        "toast" => (360.0, 84.0, true, false, true),
        "keyboard-map" => (900.0, 560.0, true, false, false),
        "command-pad" => (680.0, 520.0, true, false, false),
        "ipc-debug" => (1080.0, 720.0, false, true, false),
        "which-key" => (460.0, 300.0, true, false, true),
        "apps" => (860.0, 660.0, false, true, false),
        _ => (900.0, 600.0, false, true, false),
    };
    let locale = current_locale();
    let title = window_title(name, locale);
    let url = WebviewUrl::App("index.html".into());
    let overlay = matches!(name, "hud" | "toast" | "which-key");
    let theme_pref = std::env::var("CK_THEME").unwrap_or_else(|_| "dark".into());
    let (bg, native_theme) = if theme_pref.eq_ignore_ascii_case("light") {
        ((250u8, 250u8, 250u8), tauri::Theme::Light)
    } else {
        ((17u8, 17u8, 17u8), tauri::Theme::Dark)
    };
    let alpha = if overlay { 0 } else { 255 };
    let builder = WebviewWindowBuilder::new(app, name, url)
        .background_color(tauri::webview::Color(bg.0, bg.1, bg.2, alpha))
        .transparent(overlay)
        .theme(Some(native_theme))
        .title(title)
        .inner_size(w, h)
        .resizable(!matches!(name, "hud" | "toast"))
        .decorations(decorations)
        .always_on_top(always_on_top)
        .skip_taskbar(skip_taskbar)
        .initialization_script(format!(
            "window.__CK_VIEW = {name:?}; window.__CK_THEME = {:?}; window.__CK_LOCALE = {:?};",
            theme_pref, locale
        ))
        .visible(false);
    let window = builder.build().map_err(|e| {
        log::error!("创建窗口 {name} 失败: {e}");
        e.to_string()
    })?;
    log::info!("窗口已创建: {name}");
    if !matches!(name, "hud" | "toast") {
        let _ = window.center();
    }
    Ok(window)
}

fn env_port() -> u16 {
    std::env::var(ck_core::ipc::env_keys::SOCKET_PORT)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn env_token() -> String {
    std::env::var(ck_core::ipc::env_keys::SOCKET_TOKEN).unwrap_or_default()
}

pub fn run() {
    init_log();
    let connected = Arc::new(AtomicBool::new(false));
    let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
    let (tx, rx) = mpsc::unbounded_channel::<Outgoing>();

    let state = Arc::new(IpcState {
        tx,
        pending: pending.clone(),
        next_id: AtomicU64::new(0),
        connected: connected.clone(),
    });

    let startup_window = std::env::var("CK_WINDOW").unwrap_or_else(|_| {
        std::env::args()
            .find(|a| a.starts_with("--window="))
            .map(|a| a["--window=".len()..].to_string())
            .unwrap_or_else(|| "preferences".to_string())
    });

    tauri::Builder::default()
        .manage(state.clone())
        .invoke_handler(tauri::generate_handler![
            socket_request,
            list_windows,
            window_action,
            show_window_no_activate,
            hide_window_no_activate,
            window_activate,
            hud_set_size_no_flash,
            get_window_init_data,
            reveal_path_in_file_manager,
            frontend_log,
            custom_show_toast,
            local_window_commands,
            pad_init,
            pad_edit,
            pad_fire,
            pad_surface_clear,
            pad_list_candidates,
            pad_capture_prev_app,
            pad_restore_prev_app,
            job_attach,
            job_detach,
            job_resize
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let port = env_port();
            let token = env_token();

            // WS 客户端
            {
                let handle = handle.clone();
                let pending = pending.clone();
                let connected = connected.clone();
                tauri::async_runtime::spawn(async move {
                    connect_loop(handle, port, token, rx, pending, connected).await;
                });
            }

            // 打开启动窗口
            let w = ensure_window(&handle, &startup_window)?;
            let _ = w.show();
            // 浮层（which-key / toast / hud / 速查表）不能抢焦点，
            // 否则「引擎为了显示浮层而拉起界面」时会把用户正在打字的窗口顶掉
            if !is_overlay(canonical_window(&startup_window)) {
                let _ = w.set_focus();
            }

            // 引擎事件 → 前端
            // （connect_loop 内部已通过 app.emit 转发）
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Tauri 启动失败");
}

async fn connect_loop(
    app: AppHandle,
    port: u16,
    token: String,
    mut rx: mpsc::UnboundedReceiver<Outgoing>,
    pending: PendingMap,
    connected: Arc<AtomicBool>,
) {
    loop {
        if port == 0 {
            let _ = app.emit(
                "qx-event",
                json!({ "path": "/qxf/toast", "data": { "message": tr("未拿到引擎端口，请从托盘启动") } }),
            );
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }
        let url = format!("ws://127.0.0.1:{port}/ws?token={token}");
        match tokio_tungstenite::connect_async(&url).await {
            Ok((stream, _)) => {
                log::info!("已连接到引擎 {url}");
                connected.store(true, Ordering::Relaxed);
                let (mut write, mut read) = stream.split();
                loop {
                    tokio::select! {
                        out = rx.recv() => {
                            match out {
                                Some(Outgoing { text }) => {
                                    if write.send(Message::Text(text)).await.is_err() {
                                        break;
                                    }
                                }
                                None => return,
                            }
                        }
                        incoming = read.next() => {
                            match incoming {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                        // 响应
                                        if v.get("status").is_some() {
                                            let id = v["id"].as_u64().unwrap_or(0);
                                            if let Some(tx) = pending.lock().remove(&id) {
                                                let ok = v["status"].as_str().unwrap_or("") == "Ok";
                                                let data = v.get("data").cloned().unwrap_or(Value::Null);
                                                let err = v["error"].as_str().unwrap_or("").to_string();
                                                let _ = tx.send(if ok { Ok(data) } else { Err(err) });
                                            }
                                        } else if v.get("path").is_some() {
                                            // 事件推送：窗口显隐在 Rust 侧先处理一遍。
                                            // 原因：界面进程可能还活着，但所有窗口都是隐藏的，
                                            // 隐藏的 WebView2 会被节流（JS 不跑），只靠页面 JS 转发就点不动。
                                            // 注意：hide/close 只对已存在的窗口生效，
                                            // 绝不能用 ensure_window 把窗口「凭空建出来」。
                                            if let Some(path) = v["path"].as_str() {
                                                if path == ck_core::ipc::routes::EVT_LOCALE {
                                                    let locale = v["data"]["locale"]
                                                        .as_str()
                                                        .map(ck_core::i18n::normalize)
                                                        .unwrap_or_else(current_locale);
                                                    apply_locale(locale, Some(&app));
                                                }
                                                if path == "/qxf/show-window" || path == "/qxf/window/action" {
                                                    let win = v["data"]["window"].as_str().unwrap_or("").to_string();
                                                    let act = v["data"]["action"].as_str().unwrap_or("show").to_string();
                                                    if !win.is_empty() {
                                                        match apply_window_action(&app, &win, &act) {
                                                            Ok(()) => log::info!("引擎要求显示窗口: {win} ({act})"),
                                                            Err(e) => log::warn!("窗口动作失败: {win} ({act}): {e}"),
                                                        }
                                                    }
                                                }
                                            }
                                            let _ = app.emit("qx-event", v);
                                        }
                                    }
                                }
                                Some(Ok(Message::Close(_))) | None => break,
                                Some(Ok(_)) => {}
                                Some(Err(_)) => break,
                            }
                        }
                    }
                }
                connected.store(false, Ordering::Relaxed);
                log::warn!("与引擎的连接断开，2 秒后重连");
            }
            Err(e) => {
                log::warn!("连接引擎失败: {e}");
                connected.store(false, Ordering::Relaxed);
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// UI 进程日志：%APPDATA%\QuickCaps\logs\ui.log
fn init_log() {
    struct F(std::sync::Mutex<Option<std::fs::File>>);
    static FILE: once_cell::sync::Lazy<F> = once_cell::sync::Lazy::new(|| {
        let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
            .join(ck_core::APP_DATA_DIR_NAME)
            .join("logs");
        std::fs::create_dir_all(&dir).ok();
        F(std::sync::Mutex::new(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("ui.log"))
                .ok(),
        ))
    });
    struct L;
    impl log::Log for L {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            use std::io::Write;
            let line = format!(
                "{} {:5} [{}] {}\n",
                chrono::Local::now().format("%H:%M:%S%.3f"),
                r.level(),
                r.target(),
                r.args()
            );
            eprintln!("{line}");
            if let Some(f) = FILE.0.lock().unwrap().as_mut() {
                let _ = f.write_all(line.as_bytes());
                let _ = f.flush();
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: L = L;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
}
