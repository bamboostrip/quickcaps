//! IPC 调试窗口（`ipc-debug`，Normal 1080×720）：旧版 `renderIpcDebug` / `paintIpc` / `ipcMergedRows` 的移植。
//!
//! 布局：顶栏（标题 + `ws://127.0.0.1:<port>/ws?token=***` + 过滤下拉 / 刷新 / 跟随 / 清空 / 复制 JSON）→ 左栏
//! （「请求流水 | 事件推送」页签 + 计数、合并后的行列表、底部 socket 会话）+ 右栏（手动发送：路由框（已知路由做建议列表）、
//! JSON 请求体、发送 / 格式化 / 回显最后一条、点行出来的详情、发送结果）。
//!
//! 合并（[`merge_rows`]）：界面进程的流水（[`ipc::request_log`]，每次 `IpcHandle::request` 自动记一条）+ 引擎的
//! `/qxe/debug/ipc-log {limit: 150}`，引擎的时间戳是相对 `uptime_secs` 的毫秒，换算成 `now - uptime + at_ms`，按时间排序，
//! 按「全部 / 只看界面进程 / 只看引擎」过滤，只留最后 260 行。调试页自己的两个轮询路由不进流水（[`ipc::QUIET_ROUTES`]）。
//!
//! 刷新：三个随窗口生命周期的任务——每 2 秒（NSH `timer`）拉一次引擎流水与会话；订阅界面流水的变化（[`ipc::subscribe_requests`]）；
//! 订阅 `/qxf/*` 推送（最多留 200 条，页签里显示最新 120 条）。「跟随」开着且列表本来就在底部时，新行来了自动滚到底。
//! 「清空」清界面侧流水并调 `/qxe/debug/ipc-log/clear`；「复制 JSON」把合并后的行（pretty）经 NSH 剪贴板 API 写进系统剪贴板。
//!
//! 纯逻辑（时间 / 摘要格式、合并排序、过滤、详情与复制文本、请求体解析）不依赖 NSH，可以单测。
//!
//! 与旧版的两处小差别：摘要按字符（不是 UTF-16 码元）截断；发送的耗时用 `Instant` 量。
use std::time::{Duration, Instant};

use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{
    ipc::{self, RequestLog},
    widgets,
    windows::preferences::{
        l10n,
        settings::{self, ButtonKind},
    },
};

/// 引擎流水一次拉多少条（旧版 `{ limit: 150 }`）。
pub const ENGINE_LIMIT: u64 = 150;
/// 合并后最多显示多少行（旧版 `slice(-260)`）。
pub const MERGED_MAX: usize = 260;
/// 事件推送保留 / 显示的条数（旧版 `IPC_EVENT_MAX` 200 / `slice(-120)`）。
pub const EVENTS_MAX: usize = 200;
pub const EVENTS_SHOWN: usize = 120;
/// 轮询间隔（旧版 `setInterval(.., 2000)`）。
pub const POLL: Duration = Duration::from_secs(2);
/// 「跟随」判定离底部的距离（旧版 `< 40`）。
pub const NEAR_BOTTOM: f32 = 40.0;

/// 路由框的建议列表（旧版 `IPC_KNOWN_ROUTES`，原样）。
pub const KNOWN_ROUTES: &[&str] = &[
    "/qxe/environment",
    "/qxe/config",
    "/qxe/config/raw",
    "/qxe/config/status",
    "/qxe/config/save",
    "/qxe/config/reset",
    "/qxe/config/reload",
    "/qxe/config/path",
    "/qxe/config/reveal",
    "/qxe/config/open-in-editor",
    "/qxe/user-settings",
    "/qxe/user-settings/set",
    "/qxe/keyset/recording-start",
    "/qxe/keyset/recording-stop",
    "/qxe/layer-stack",
    "/qxe/layer/push",
    "/qxe/layer/pop",
    "/qxe/key-sequence/status",
    "/qxe/utils/toggle-pause",
    "/qxe/utils/show-toast",
    "/qxe/utils/show-window",
    "/qxe/clipboard/list",
    "/qxe/clipboard/paste",
    "/qxe/clipboard/clear",
    "/qxe/cx/window-bindings",
    "/qxe/app-rules",
    "/qxe/app-rules/add",
    "/qxe/app-rules/remove",
    "/qxe/schemes",
    "/qxe/schemes/active",
    "/qxe/schemes/create",
    "/qxe/schemes/delete",
    "/qxe/schemes/open-dir",
    "/qxe/commands",
    "/qxe/action/run",
    "/qxe/app-info",
    "/qxe/app/quit",
    "/qxe/debug/log",
    "/qxe/debug/socket-sessions",
    "/qxe/debug/ipc-log",
    "/qxe/debug/ipc-log/clear",
    "/qxb/window/activate",
    "/qxb/window/close",
    "/qxb/health-check",
    "/qxb/environment",
];

/// 流水过滤（`#ipc_filter`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Ui,
    Engine,
}

impl Filter {
    /// 下拉选项：(值, 文案源串)。
    pub const OPTIONS: &'static [(&'static str, &'static str)] =
        &[("all", "全部流水"), ("ui", "只看界面进程"), ("engine", "只看引擎")];

    pub fn id(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Ui => "ui",
            Filter::Engine => "engine",
        }
    }

    /// 旧版 `store.ipc.filter || 'all'`：不认识的值按全部。
    pub fn parse(id: &str) -> Filter {
        match id {
            "ui" => Filter::Ui,
            "engine" => Filter::Engine,
            _ => Filter::All,
        }
    }
}

/// 左栏页签。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Log,
    Events,
}

/// 引擎流水的一条（`/qxe/debug/ipc-log` 的 `items[]`：`{at_ms, path, status, ms, transport, detail}`）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EngineItem {
    /// 相对引擎启动的毫秒数。
    pub at_ms: u64,
    pub path: String,
    pub status: String,
    pub ms: u64,
    /// `ws` | `http` | `ui`；空则显示 `engine`。
    pub transport: String,
    /// 引擎给的请求 / 响应摘要。
    pub detail: String,
}

impl EngineItem {
    pub fn ok(&self) -> bool {
        self.status == "Ok"
    }

    /// 行里「来源」一栏（旧版 `it.transport || 'engine'`）。
    pub fn src(&self) -> &str {
        if self.transport.is_empty() { "engine" } else { &self.transport }
    }
}

/// 解析 `/qxe/debug/ipc-log` 的回复：不是对象的条目跳过，缺的字段按空 / 0。
pub fn parse_engine(reply: &Value) -> Vec<EngineItem> {
    reply["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|it| it.is_object())
                .map(|it| EngineItem {
                    at_ms: it["at_ms"].as_u64().unwrap_or(0),
                    path: it["path"].as_str().unwrap_or_default().to_owned(),
                    status: it["status"].as_str().unwrap_or_default().to_owned(),
                    ms: it["ms"].as_u64().unwrap_or(0),
                    transport: it["transport"].as_str().unwrap_or_default().to_owned(),
                    detail: it["detail"].as_str().unwrap_or_default().to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 一条 WebSocket 会话（`/qxe/debug/socket-sessions` 的 `sessions[]`）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Session {
    pub id: u64,
    pub transport: String,
    pub since_secs: u64,
    pub origin: String,
    pub requests: u64,
}

pub fn parse_sessions(reply: &Value) -> Vec<Session> {
    reply["sessions"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|s| s.is_object())
                .map(|s| Session {
                    id: s["id"].as_u64().unwrap_or(0),
                    transport: s["transport"].as_str().unwrap_or_default().to_owned(),
                    since_secs: s["since_secs"].as_u64().unwrap_or(0),
                    origin: s["origin"].as_str().unwrap_or_default().to_owned(),
                    requests: s["requests"].as_u64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 一行来自哪边。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Ui,
    Engine,
}

/// 合并后的一行（`.ipc-row`）。
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Unix 毫秒（引擎侧已按 uptime 换算）。
    pub at_ms: u64,
    /// `ui` / `ws` / `http` / `engine`……
    pub src: String,
    pub path: String,
    pub status: String,
    pub ms: u64,
    pub detail: String,
    pub ok: bool,
    pub kind: RowKind,
    /// 界面进程那边的原始流水（详情用）。
    pub entry: Option<RequestLog>,
}

/// 一条事件推送（`/qxf/*`）。
#[derive(Clone, Debug, PartialEq)]
pub struct EventRow {
    pub at_ms: u64,
    pub path: String,
    pub data: Value,
}

/// 窗口当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq)]
pub struct IpcDebugState {
    /// 拉过一次引擎流水（成功或失败）。
    pub loaded: bool,
    pub engine: Vec<EngineItem>,
    pub uptime_secs: u64,
    pub sessions: Vec<Session>,
    pub filter: Filter,
    /// 跟随（新行来了自动滚到底，列表本来就在底部时）。
    pub follow: bool,
    pub tab: Tab,
    /// 点开的行的详情正文（None = 详情区不显示）。
    pub detail: Option<String>,
    pub events: Vec<EventRow>,
    /// `/qxe/environment` 里的 `socket_port`（顶栏那行只显示它，token 永远打码）。
    pub port: Option<u64>,
    pub path: String,
    pub body: String,
    pub result: String,
    pub result_ms: String,
    /// 界面流水的版本号（每次记一条 +1）：变了就重画合并列表。
    pub ui_version: u64,
}

impl Default for IpcDebugState {
    fn default() -> Self {
        Self {
            loaded: false,
            engine: Vec::new(),
            uptime_secs: 0,
            sessions: Vec::new(),
            filter: Filter::All,
            follow: true,
            tab: Tab::Log,
            detail: None,
            events: Vec::new(),
            port: None,
            path: "/qxe/environment".into(),
            body: String::new(),
            result: l10n::translate("（还没发过请求）"),
            result_ms: String::new(),
            ui_version: 0,
        }
    }
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<IpcDebugState> {
    global::<IpcDebugState>()
}

/// 旧版 `ipcTime`：本地时间 `HH:MM:SS.mmm`。
pub fn ipc_time(at_ms: u64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(at_ms as i64)
        .single()
        .map(|t| t.format("%H:%M:%S%.3f").to_string())
        .unwrap_or_default()
}

/// 旧版 `ipcBrief`：`null` / 字符串原样，其它紧凑 JSON；超过 `max` 个字符截断加「…」。
pub fn ipc_brief(v: &Value, max: usize) -> String {
    let s = match v {
        Value::Null => "null".to_owned(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if s.chars().count() > max {
        let mut cut: String = s.chars().take(max).collect();
        cut.push('…');
        cut
    } else {
        s
    }
}

/// 引擎时间戳的基准：引擎启动的 Unix 毫秒（`now - uptime_secs * 1000`）。
pub fn engine_base(now_ms: u64, uptime_secs: u64) -> u64 {
    now_ms.saturating_sub(uptime_secs.saturating_mul(1000))
}

/// 旧版 `ipcMergedRows`：引擎流水 + 界面流水按时间合并（稳定排序），过滤，只留最后 [`MERGED_MAX`] 行。
pub fn merge_rows(
    engine: &[EngineItem],
    ui: &[RequestLog],
    uptime_secs: u64,
    now_ms: u64,
    filter: Filter,
) -> Vec<Row> {
    let base = engine_base(now_ms, uptime_secs);
    let mut rows: Vec<Row> = Vec::with_capacity(engine.len() + ui.len());
    for it in engine {
        rows.push(Row {
            at_ms: base + it.at_ms,
            src: it.src().to_owned(),
            path: it.path.clone(),
            status: it.status.clone(),
            ms: it.ms,
            detail: it.detail.clone(),
            ok: it.ok(),
            kind: RowKind::Engine,
            entry: None,
        });
    }
    for e in ui {
        rows.push(Row {
            at_ms: e.at_ms,
            src: "ui".into(),
            path: e.path.clone(),
            status: if e.ok { "Ok" } else { "Error" }.into(),
            ms: e.ms,
            detail: match &e.res {
                Ok(v) => ipc_brief(v, 400),
                Err(err) => err.clone(),
            },
            ok: e.ok,
            kind: RowKind::Ui,
            entry: Some(e.clone()),
        });
    }
    rows.sort_by_key(|r| r.at_ms);
    rows.retain(|r| match filter {
        Filter::All => true,
        Filter::Ui => r.kind == RowKind::Ui,
        Filter::Engine => r.kind == RowKind::Engine,
    });
    let skip = rows.len().saturating_sub(MERGED_MAX);
    rows.drain(..skip);
    rows
}

/// 当前该显示的合并行（读全局状态 + 界面流水快照）。
pub fn merged(state: Signal<IpcDebugState>) -> Vec<Row> {
    state.with(|s| merge_rows(&s.engine, &ipc::request_log(), s.uptime_secs, ipc::now_ms(), s.filter))
}

/// 旧版 `showIpcDetail` 的正文：界面行带请求 / 响应 / 错误的原始 JSON，引擎行只有摘要。
pub fn row_detail(row: &Row) -> String {
    match &row.entry {
        Some(e) => {
            let mut text = format!(
                "{}{}\n{}{}ms\n\n{}{}",
                l10n::translate("路径: "),
                e.path,
                l10n::translate("耗时: "),
                e.ms,
                l10n::translate("请求:\n"),
                pretty(&e.req)
            );
            match &e.res {
                Ok(v) => text.push_str(&format!("\n\n{}:\n{}", l10n::translate("响应"), pretty(v))),
                Err(err) => text.push_str(&format!("\n\n{}:\n{}", l10n::translate("错误"), err)),
            }
            text
        }
        None => format!(
            "{}{}\n{}{}\n{}{}\n{}{}ms\n\n{}",
            l10n::translate("路径: "),
            row.path,
            l10n::translate("来源: "),
            row.src,
            l10n::translate("状态: "),
            row.status,
            l10n::translate("耗时: "),
            row.ms,
            row.detail
        ),
    }
}

/// 旧版「复制 JSON」的文本：每行 `{at, src, path, status, ms, detail}`，pretty。
pub fn rows_json(rows: &[Row]) -> String {
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "at": ipc_time(r.at_ms),
                "src": r.src,
                "path": r.path,
                "status": r.status,
                "ms": r.ms,
                "detail": r.detail,
            })
        })
        .collect();
    pretty(&Value::Array(items))
}

/// pretty JSON（失败退回紧凑写法）。
pub fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}

/// 左栏页签旁的计数：`界面 N 条 · 引擎 M 条`。
pub fn count_text(ui: usize, engine: usize) -> String {
    l10n::tr_format("界面 {} 条 · 引擎 {} 条", &[&ui.to_string(), &engine.to_string()])
}

/// 事件推送计数：`N 条`。
pub fn event_count_text(count: usize) -> String {
    l10n::translate(&format!("{count} 条"))
}

/// 会话一行：`存活 Ns · M 次请求`。
pub fn session_line(s: &Session) -> String {
    l10n::tr_format("存活 {}s · {} 次请求", &[&s.since_secs.to_string(), &s.requests.to_string()])
}

/// 跟随按钮文案：`跟随：开` / `跟随：关`。
pub fn follow_label(on: bool) -> String {
    l10n::translate(if on { "跟随：开" } else { "跟随：关" })
}

/// 顶栏那行：`ws://127.0.0.1:<port>/ws?token=***`（没有端口 `?`）。
pub fn endpoint_line(port: Option<u64>) -> String {
    format!("ws://127.0.0.1:{}/ws?token=***", port.map(|p| p.to_string()).unwrap_or_else(|| "?".into()))
}

/// 旧版发送前的请求体解析：空白 → `null`（不带）；不是合法 JSON → 错误文案。
pub fn composer_payload(raw: &str) -> Result<Option<Value>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    serde_json::from_str::<Value>(raw).map(Some).map_err(|e| e.to_string())
}

/// 旧版「格式化」：空白按 `null`。
pub fn format_json(raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    serde_json::from_str::<Value>(if raw.is_empty() { "null" } else { raw }).map_err(|e| e.to_string())
}

/// 列表离底部不到 [`NEAR_BOTTOM`]（旧版 `scrollHeight - scrollTop - clientHeight < 40`）。
pub fn is_near_bottom(e: &ScrollEvent) -> bool {
    e.content_size.height.0 - e.offset.y.0 - e.size.height.0 < NEAR_BOTTOM
}

// ────────────── 引擎线程上的动作 ──────────────

/// 流水请求体。
pub fn log_payload() -> Value {
    json!({ "limit": ENGINE_LIMIT })
}

/// 拉一次引擎流水 + 会话（旧版 `refreshIpcFromEngine`）：流水拉失败保留上一份，会话拉失败清空。
pub async fn refresh(state: Signal<IpcDebugState>) {
    let Some(handle) = ipc::handle() else {
        state.update(|s| s.loaded = true);
        return;
    };
    let (log, sessions) = futures_util::join!(
        handle.request(ck_core::ipc::routes::DEBUG_IPC_LOG, log_payload()),
        handle.request(ck_core::ipc::routes::DEBUG_SOCKET_SESSIONS, Value::Null),
    );
    let parsed_sessions = sessions.ok().map(|reply| parse_sessions(&reply));
    state.update(|s| {
        if let Ok(reply) = &log {
            s.engine = parse_engine(reply);
            s.uptime_secs = reply["uptime_secs"].as_u64().unwrap_or(0);
        }
        s.loaded = true;
    });
    state.update(|s| s.sessions = parsed_sessions.unwrap_or_default());
    if let Err(e) = &log {
        log::warn!("读取引擎流水失败: {e}");
    }
}

/// 轮询任务：立刻拉一次，之后每 [`POLL`] 一次（NSH `timer`，随窗口生命周期）。
async fn poll(state: Signal<IpcDebugState>) {
    loop {
        refresh(state.clone()).await;
        timer(POLL).await;
    }
}

/// 界面流水变化 → 版本号 +1 → 合并列表重画。
async fn watch_requests(state: Signal<IpcDebugState>) {
    let mut version = ipc::subscribe_requests();
    loop {
        if version.changed().await.is_err() {
            break;
        }
        state.update(|s| s.ui_version += 1);
    }
}

/// `/qxf/*` 推送 → 事件面板（最多留 [`EVENTS_MAX`] 条）。
async fn follow_events(state: Signal<IpcDebugState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    let mut events = handle.subscribe();
    loop {
        match events.recv().await {
            Ok(v) => {
                let row = EventRow {
                    at_ms: ipc::now_ms(),
                    path: v["path"].as_str().unwrap_or_default().to_owned(),
                    data: v["data"].clone(),
                };
                state.update(|s| {
                    s.events.push(row);
                    let skip = s.events.len().saturating_sub(EVENTS_MAX);
                    s.events.drain(..skip);
                });
            }
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// 顶栏那行要的端口（旧版 renderIpcDebug 里自己拉一次 `/qxe/environment`）。
async fn load_env(state: Signal<IpcDebugState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    if let Ok(env) = handle.request(ck_core::ipc::routes::ENVIRONMENT, Value::Null).await {
        state.update(|s| s.port = env["socket_port"].as_u64());
    }
}

/// 点一行：详情区显示它（旧版 showIpcDetail）。
pub fn select_row(state: Signal<IpcDebugState>, detail: String) {
    state.update(|s| s.detail = Some(detail));
}

/// 「清空」：清界面侧流水，再请引擎清它那份，然后立刻重拉。
pub fn clear(state: Signal<IpcDebugState>) {
    ipc::clear_request_log();
    spawn(async move {
        if let Some(handle) = ipc::handle() {
            if let Err(e) = handle.request(ck_core::ipc::routes::DEBUG_IPC_LOG_CLEAR, Value::Null).await {
                log::warn!("清空引擎流水失败: {e}");
            }
        }
        refresh(state).await;
    });
}

/// 「复制 JSON」：合并后的行（pretty）写进系统剪贴板（NSH `set_clipboard_text`）；系统拒绝才提示失败。
pub fn copy_json(state: Signal<IpcDebugState>) {
    let text = rows_json(&merged(state));
    spawn(async move {
        match set_clipboard_text(text).await {
            ClipboardWrite::Failed => settings::toast_raw(&l10n::tr_format("复制失败: {}", &["clipboard refused"])),
            _ => settings::toast("流水已复制"),
        }
    });
}

/// 「格式化」请求体。
pub fn format_body(state: Signal<IpcDebugState>) {
    match format_json(&state.with(|s| s.body.clone())) {
        Ok(v) => state.update(|s| s.body = pretty(&v)),
        Err(e) => settings::toast_raw(&l10n::tr_format("JSON 不合法: {}", &[&e])),
    }
}

/// 「回显最后一条」：最后一条界面流水的路径与请求体填进表单。
pub fn recall_last(state: Signal<IpcDebugState>) {
    let Some(last) = ipc::request_log().pop() else {
        settings::toast("还没有请求");
        return;
    };
    state.update(|s| {
        s.path = last.path.clone();
        s.body = pretty(&last.req);
    });
}

/// 「发送」：路径必填；请求体不是合法 JSON 直接写进结果区；否则发出去，结果区写 pretty 回复 / 错误与耗时。
pub fn send(state: Signal<IpcDebugState>) {
    let s = state.get();
    let path = s.path.trim().to_owned();
    if path.is_empty() {
        settings::toast("先填一个路由");
        return;
    }
    let payload = match composer_payload(&s.body) {
        Ok(payload) => payload.unwrap_or(Value::Null),
        Err(e) => {
            state.update(|s| s.result = l10n::tr_format("请求体不是合法 JSON:\n{}", &[&e]));
            return;
        }
    };
    log::info!("IPC 调试手动发送: {path}");
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        let started = Instant::now();
        let result = handle.request(&path, payload).await;
        let ms = started.elapsed().as_millis();
        state.update(|s| match &result {
            Ok(v) => {
                s.result_ms = format!("{ms}ms · Ok");
                s.result = pretty(v);
            }
            Err(e) => {
                s.result_ms = format!("{ms}ms · Error");
                s.result = e.clone();
            }
        });
    });
}

/// `ipc-debug` 窗口的内容。
#[component]
pub fn IpcDebug() -> impl IntoElement {
    let state = state();
    spawn(poll(state.clone()));
    spawn(watch_requests(state.clone()));
    spawn(follow_events(state.clone()));
    spawn(load_env(state.clone()));
    content(state)
}

/// 窗口主体：顶栏 + 两栏（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<IpcDebugState>) -> AnyElement {
    let rows_ref = element_ref();
    let near_bottom = signal(true);
    // 行集一变（引擎流水 / 界面流水 / 事件 / 页签 / 过滤），跟随开着且本来就在底部 → 滚到底。
    // 滚动命令等布局落地后再发（短延时），否则按旧行高算。
    {
        let st = state.clone();
        let rows_ref = rows_ref.clone();
        let follow = st.clone();
        let near = near_bottom.clone();
        effect(move || {
            st.with(|s| (s.engine.len(), s.uptime_secs, s.ui_version, s.events.len(), s.tab, s.filter));
            let rows_ref = rows_ref.clone();
            let go = follow.with(|s| s.follow) && near.get_untracked();
            set_timeout(Duration::from_millis(40), move || {
                if go {
                    rows_ref.scroll_to_end(false);
                }
            });
        });
    }
    view()
        .flex_1()
        .flex_col()
        .min_h(px(0.0))
        .bg(move || theme().background)
        .text_color(widgets::foreground())
        .child(bar(state.clone()))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .child(log_pane(state.clone(), rows_ref, near_bottom))
                .child(send_pane(state.clone()))
                .into_element(),
        )
        .into_element()
}

/// 顶栏（`.ipc__bar`）：品牌（标题 + 打码的地址）+ 过滤 / 刷新 / 跟随 / 清空 / 复制 JSON。
fn bar(state: Signal<IpcDebugState>) -> AnyElement {
    let port_state = state.clone();
    let filter_sel = {
        let state = state.clone();
        move || state.with(|s| s.filter.id().to_owned())
    };
    let pick_filter = {
        let state = state.clone();
        move |id: &'static str| state.update(|s| s.filter = Filter::parse(id))
    };
    let follow_on = {
        let state = state.clone();
        move || state.with(|s| s.follow)
    };
    let follow_label = {
        let state = state.clone();
        move || state.with(|s| follow_label(s.follow))
    };
    let toggle_follow = {
        let state = state.clone();
        move || state.update(|s| s.follow = !s.follow)
    };
    // 跟随：开着时 primary（旧版 is-primary 跟着切换）
    let follow_button = {
        let on = std::rc::Rc::new(follow_on.clone());
        let label = std::rc::Rc::new(follow_label.clone());
        let toggle = std::rc::Rc::new(toggle_follow.clone());
        let (on_c, label_c, toggle_c) = (on.clone(), label.clone(), toggle.clone());
        when(
            move || on_c(),
            move || {
                let label = label_c.clone();
                let toggle = toggle_c.clone();
                settings::button(
                    move || label(),
                    ButtonKind::Primary,
                    move || toggle(),
                )
            },
        )
        .otherwise(move || {
            let label = label.clone();
            let toggle = toggle.clone();
            settings::button(
                move || label(),
                ButtonKind::Light,
                move || toggle(),
            )
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap(px(11.2))
        .px(px(11.2))
        .py(px(7.7))
        .border_b_1()
        .border_color(widgets::border_light())
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(8.4))
                .child(text(l10n::tr("IPC 调试")).text_size(px(settings::LABEL)).font_weight(FontWeight::SEMIBOLD).text_color(widgets::strong()))
                .child(
                    widgets::mono(move || endpoint_line(port_state.with(|s| s.port)))
                        .text_size(px(10.1))
                        .text_color(widgets::mute())
                        .number_of_lines(1)
                        .min_w(px(0.0)),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.6))
                .child(settings::select(Filter::OPTIONS, filter_sel, pick_filter))
                .child(settings::button(l10n::tr("刷新"), ButtonKind::Light, {
                    let state = state.clone();
                    move || {
                        spawn(refresh(state.clone()));
                    }
                }))
                .child(follow_button)
                .child(settings::button(l10n::tr("清空"), ButtonKind::Light, {
                    let state = state.clone();
                    move || clear(state.clone())
                }))
                .child(settings::button(l10n::tr("复制 JSON"), ButtonKind::Light, {
                    let state = state.clone();
                    move || copy_json(state.clone())
                }))
                .into_element(),
        )
        .into_element()
}

/// 左栏（`.ipc__pane--log`）：页签 + 计数、行列表（跟随滚动）、会话。
fn log_pane(state: Signal<IpcDebugState>, rows_ref: ElementRef, near_bottom: Signal<bool>) -> AnyElement {
    let tab_sel = {
        let state = state.clone();
        move || state.with(|s| match s.tab {
            Tab::Log => "log".to_owned(),
            Tab::Events => "events".to_owned(),
        })
    };
    let pick_tab = {
        let state = state.clone();
        move |id: &'static str| state.update(|s| s.tab = if id == "events" { Tab::Events } else { Tab::Log })
    };
    let count_state = state.clone();
    let count = move || {
        crate::locale::signal().get();
        count_state.with(|s| count_text(ipc::request_log().len(), s.engine.len()))
    };
    let evt_state = state.clone();
    let evt_count = move || evt_state.with(|s| event_count_text(s.events.len()));
    let on_scroll = near_bottom.clone();
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .border_r_1()
        .border_color(widgets::border_light())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .px(px(11.2))
                .py(px(6.3))
                .border_b_1()
                .border_color(widgets::border_light())
                .child(settings::segmented(&[("log", "请求流水"), ("events", "事件推送")], tab_sel, pick_tab))
                .child(text(count).text_size(px(10.1)).text_color(widgets::mute()))
                .child(text(evt_count).text_size(px(10.1)).text_color(widgets::mute()))
                .into_element(),
        )
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .element_ref(&rows_ref)
                .on_scroll(move |e: &ScrollEvent| on_scroll.set(is_near_bottom(e)))
                .child(dynamic(move || rows_list(state.clone()))),
        )
        .child(sessions_panel(state.clone()))
        .into_element()
}

/// 行列表（随状态整块重画）：页签决定流水 / 事件；没拉过显示「加载中…」。
fn rows_list(state: Signal<IpcDebugState>) -> AnyElement {
    crate::locale::signal().get();
    let s = state.get();
    if !s.loaded {
        return widgets::empty_hint(l10n::tr("加载中…")).into_element();
    }
    match s.tab {
        Tab::Log => {
            let rows = merge_rows(&s.engine, &ipc::request_log(), s.uptime_secs, ipc::now_ms(), s.filter);
            if rows.is_empty() {
                return widgets::empty_hint(l10n::tr("还没有请求。左侧窗口发出任意操作就会出现在这里。")).into_element();
            }
            let selected = s.detail.clone();
            view()
                .flex_col()
                .children(rows.iter().enumerate().map(|(index, row)| {
                    let is_selected = selected.as_deref() == Some(row_detail(row).as_str());
                    log_row(index, row, is_selected, state.clone())
                }))
                .into_element()
        }
        Tab::Events => {
            if s.events.is_empty() {
                return widgets::empty_hint(l10n::tr("还没有事件推送。改配置、按键、切层都会触发 /qxf/*。")).into_element();
            }
            let list: Vec<&EventRow> = s.events.iter().rev().take(EVENTS_SHOWN).collect();
            view().flex_col().children(list.into_iter().map(event_row)).into_element()
        }
    }
}

/// 「来源」小标签的颜色（旧版 `.ipc-src-*`）：ui 蓝、ws 绿、http 黄、evt 紫，其它灰。
fn src_color(src: &str) -> AdaptiveColor {
    match src {
        "ui" => widgets::fixed(0x4ea1ff),
        "ws" => widgets::fixed(0x57c78a),
        "http" => widgets::fixed(0xd7a45a),
        "evt" => widgets::fixed(0xc084fc),
        _ => widgets::fixed(0x888888),
    }
}

/// `.ipc-row` 的公共骨架：时间 / 来源 / 路径 / 状态 / 毫秒 / 摘要 六格（92 / 46 / 1.1fr / 66 / 58 / 2fr）。
fn row_frame(
    at_ms: u64,
    src: &str,
    path: &str,
    status: &str,
    status_color: AdaptiveColor,
    ms: Option<u64>,
    detail: &str,
    path_color: AdaptiveColor,
    leading: Option<AnyElement>,
    body: impl FnOnce(View) -> View,
) -> AnyElement {
    let color = src_color(src);
    let base = view()
        .flex_row()
        .items_center()
        .gap(px(6.3))
        .px(px(11.2))
        .py(px(3.1))
        .border_b_1()
        .border_color(widgets::border_light())
        .children(leading)
        .child(
            widgets::mono(ipc_time(at_ms))
                .w(px(92.0))
                .text_size(px(10.4))
                .text_color(widgets::mute())
                .flex_shrink_0(),
        )
        .child(
            view()
                .w(px(46.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .px(px(4.0))
                .py(px(2.0))
                .border_1()
                .border_color(move || color.clone())
                .child(text(src.to_owned()).text_size(px(10.0)).line_height(px(12.0)).text_color(move || color.clone()))
                .flex_shrink_0(),
        )
        .child(
            widgets::mono(path.to_owned())
                .basis(nsh_core::geometry::relative(0.3))
                .min_w(px(120.0))
                .text_size(px(10.4))
                .text_color(move || path_color.clone())
                .number_of_lines(1)
                .flex_shrink_0(),
        )
        .child(
            text(status.to_owned())
                .w(px(66.0))
                .text_size(px(10.4))
                .text_color(move || status_color.clone())
                .number_of_lines(1)
                .flex_shrink_0(),
        )
        .child(
            view()
                .w(px(58.0))
                .items_end()
                .flex_shrink_0()
                .child(
                    widgets::mono(ms.map(|ms| format!("{ms}ms")).unwrap_or_default())
                        .text_size(px(10.4))
                        .text_color(widgets::mute()),
                ),
        )
        .child(
            widgets::mono(detail.to_owned())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(10.4))
                .text_color(widgets::secondary())
                .number_of_lines(1),
        );
    body(base).into_element()
}

/// 流水里的一行（可点开详情；出错路径红字；选中行主色左条）。
fn log_row(index: usize, row: &Row, selected: bool, state: Signal<IpcDebugState>) -> AnyElement {
    let ok_color = widgets::fixed(0x57c78a);
    let bad_color = widgets::fixed(0xe06c75);
    let status_color = if row.ok { ok_color } else { bad_color };
    let path_color = if row.ok { widgets::foreground()() } else { widgets::fixed(0xe06c75) };
    let detail = row_detail(row);
    let pressed = state.clone();
    let detail_for_press = detail.clone();
    row_frame(
        row.at_ms,
        &row.src,
        &row.path,
        &row.status,
        status_color,
        Some(row.ms),
        &row.detail,
        path_color,
        Some(
            view()
                .w(px(2.0))
                .h(px(14.0))
                .flex_shrink_0()
                .bg(move || if selected { theme().primary } else { theme().background })
                .into_element(),
        ),
        move |v| {
            let _ = index;
            v.cursor(Cursor::Pointer)
                .bg(move || if selected { theme().accent } else { theme().background })
                .hover(|s| s.bg(theme().accent.opacity(0.5)))
                .on_press(move || select_row(pressed.clone(), detail_for_press.clone()))
        },
    )
}

/// 事件推送的一行（`evt` 紫、状态箭头、摘要 600 字）。
fn event_row(e: &EventRow) -> AnyElement {
    let mute_color = widgets::fixed(0x888888);
    let foreground = widgets::foreground()();
    row_frame(
        e.at_ms,
        "evt",
        &e.path,
        "→",
        mute_color,
        None,
        &ipc_brief(&e.data, 600),
        foreground,
        None,
        |v| v.cursor(Cursor::Default),
    )
}

/// 底部会话面板（`.ipc__sessions`，最高 30%）：`#id` 标签 + 传输 + 来源 + 存活 / 请求数。
fn sessions_panel(state: Signal<IpcDebugState>) -> AnyElement {
    let sess_state = state.clone();
    view()
        .flex_col()
        .flex_shrink_0()
        .max_h(px(150.0))
        .border_t_1()
        .border_color(widgets::border_light())
        .px(px(11.2))
        .py(px(6.3))
        .child(dynamic(move || {
            let s = sess_state.get();
            if s.sessions.is_empty() {
                return settings::help_text(l10n::tr("没有活动会话（引擎没连上？）")).into_element();
            }
            scroll()
                .flex_col()
                .children(s.sessions.iter().map(|session| {
                    let line = session_line(session);
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.3))
                        .py(px(2.5))
                        .child(settings::tag(format!("#{}", session.id), settings::TagKind::Light))
                        .child(widgets::mono(session.transport.clone()).text_size(px(10.1)).text_color(widgets::foreground()))
                        .child(text(session.origin.clone()).text_size(px(10.1)).text_color(widgets::mute()).number_of_lines(1))
                        .child(text(line).text_size(px(10.1)).text_color(widgets::mute()))
                        .into_element()
                }))
                .into_element()
        }))
        .into_element()
}

/// 只读的等宽正文框（旧版 `pre`：`pre-wrap` + `break-word`，代码底色，最高 220）：NSH 的多行 `Input` 不折行，
/// 长摘要会被裁掉，所以用会自动换行的 `text` 放在可滚动的框里（代价是不能选中复制；要复制用「复制 JSON」）。
fn pre_box(content: impl Fn() -> String + 'static) -> AnyElement {
    view()
        .w_full()
        .max_h(px(220.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(widgets::border())
        .bg(widgets::code_background())
        .px(px(12.0))
        .py(px(9.0))
        .child(scroll().flex_col().child(widgets::mono(content).text_size(px(11.5)).line_height(px(17.0)).text_color(widgets::strong())))
        .into_element()
}

/// 面板头（`.ipc__pane-head`）：粗标题 + 灰色副题。
fn pane_head(title: &'static str, sub: impl Fn() -> String + 'static) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .px(px(11.2))
        .py(px(6.3))
        .border_b_1()
        .border_color(widgets::border_light())
        .child(text(l10n::tr(title)).text_size(px(11.2)).font_weight(FontWeight::SEMIBOLD).text_color(widgets::strong()))
        .child(text(sub).text_size(px(10.1)).text_color(widgets::mute()).number_of_lines(1))
        .into_element()
}

/// 右栏（`.ipc__pane--send`）：表单、详情（点行后出现）、发送结果；整体可滚。
fn send_pane(state: Signal<IpcDebugState>) -> AnyElement {
    let path = {
        let state = state.clone();
        move || state.with(|s| s.path.clone())
    };
    let path_change = {
        let state = state.clone();
        move |text: &str| state.update(|s| s.path = text.to_owned())
    };
    let body = {
        let state = state.clone();
        move || state.with(|s| s.body.clone())
    };
    let body_change = {
        let state = state.clone();
        move |text: &str| state.update(|s| s.body = text.to_owned())
    };
    let detail_state = state.clone();
    let detail_text = move || detail_state.with(|s| s.detail.clone().unwrap_or_default());
    let ms_state = state.clone();
    let result_ms = move || ms_state.with(|s| s.result_ms.clone());
    let result_state = state.clone();
    let result = move || result_state.with(|s| s.result.clone());
    scroll()
        .flex_col()
        .w(px(424.0))
        .min_w(px(320.0))
        .flex_shrink_0()
        .child(pane_head("手动发送", l10n::tr("直接调引擎 /qxe 路由")))
        .child(
            view()
                .flex_col()
                .gap(px(6.3))
                .px(px(11.2))
                .py(px(8.4))
                .child(settings::combo_field(path, "/qxe/environment", KNOWN_ROUTES, 400.0, path_change))
                .child(settings::text_area_placeholder(body, 90.0, 160.0, false, "JSON 请求体，可留空", body_change))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(5.6))
                        .child(settings::button(l10n::tr("发送"), ButtonKind::Primary, {
                            let state = state.clone();
                            move || send(state.clone())
                        }))
                        .child(settings::button(l10n::tr("格式化"), ButtonKind::Light, {
                            let state = state.clone();
                            move || format_body(state.clone())
                        }))
                        .child(settings::button(l10n::tr("回显最后一条"), ButtonKind::Light, {
                            let state = state.clone();
                            move || recall_last(state.clone())
                        }))
                        .into_element(),
                )
                .into_element(),
        )
        .child(when(
            {
                let state = state.clone();
                move || state.with(|s| s.detail.is_some())
            },
            move || {
                view()
                    .flex_col()
                    .border_t_1()
                    .border_color(widgets::border_light())
                    .child(pane_head("详情", l10n::tr("点上面任意一行也可以看")))
                    .child(
                        view().px(px(11.2)).py(px(8.4)).child(pre_box(detail_text)),
                    )
                    .into_element()
            },
        ))
        .child(
            view()
                .flex_col()
                .border_t_1()
                .border_color(widgets::border_light())
                .child(pane_head("发送结果", result_ms))
                .child(
                    view()
                        .px(px(11.2))
                        .py(px(8.4))
                        .child(pre_box(result)),
                )
                .into_element(),
        )
        .into_element()
}


#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::geometry::Point;

    fn engine(at_ms: u64, path: &str, transport: &str) -> EngineItem {
        EngineItem {
            at_ms,
            path: path.into(),
            status: "Ok".into(),
            ms: 3,
            transport: transport.into(),
            detail: "null → {\"ok\":true}".into(),
        }
    }

    fn ui(id: u64, at_ms: u64, path: &str, ok: bool) -> RequestLog {
        RequestLog {
            id,
            at_ms,
            path: path.into(),
            ok,
            ms: 7,
            req: json!({ "limit": 80 }),
            res: if ok { Ok(json!({ "items": [] })) } else { Err("请求超时".into()) },
        }
    }

    #[test]
    fn time_and_brief_format_like_legacy() {
        // 本地时间 HH:MM:SS.mmm（用当天某个整点验证位数）
        use chrono::TimeZone;
        let t = chrono::Local.with_ymd_and_hms(2026, 12, 31, 9, 5, 7).unwrap();
        let ms = t.timestamp_millis() as u64 + 42;
        assert_eq!(ipc_time(ms), "09:05:07.042");
        assert_eq!(ipc_time(0).len(), 12, "纪元也有 12 位");
        assert_eq!(ipc_brief(&Value::Null, 160), "null");
        assert_eq!(ipc_brief(&json!("plain"), 160), "plain", "字符串不加引号");
        assert_eq!(ipc_brief(&json!({ "b": [1, 2] }), 160), "{\"b\":[1,2]}", "紧凑 JSON");
        assert_eq!(ipc_brief(&json!("abcdef"), 3), "abc…", "超长截断加省略号");
        assert_eq!(ipc_brief(&json!("中文中文"), 3), "中文中…", "按字符截断");
        assert_eq!(ipc_brief(&json!("abc"), 3), "abc");
    }

    #[test]
    fn merge_orders_by_time_converts_uptime_and_filters() {
        let now = 1_000_000;
        let uptime = 100; // 引擎启动于 now - 100_000
        let engine_rows = vec![engine(10, "/qxe/layer-stack", "ws"), engine(150_000, "/qxe/key-sequence/status", "ws")];
        let ui_rows = vec![ui(1, now - 50_000, "/qxe/commands", true), ui(2, now - 10, "/qxe/app-info", false)];
        let rows = merge_rows(&engine_rows, &ui_rows, uptime, now, Filter::All);
        // 引擎 at = base + at_ms：base = 900_000 → 900_010 / 1_050_000；界面 950_000 / 999_990
        assert_eq!(rows.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
            ["/qxe/layer-stack", "/qxe/commands", "/qxe/app-info", "/qxe/key-sequence/status"]);
        assert_eq!(rows[0].at_ms, 900_010);
        assert_eq!(rows[0].src, "ws");
        assert_eq!(rows[0].kind, RowKind::Engine);
        assert_eq!(rows[1].src, "ui");
        assert_eq!(rows[1].status, "Ok");
        assert_eq!(rows[2].status, "Error");
        assert!(!rows[2].ok);
        assert_eq!(rows[2].detail, "请求超时", "失败行摘要是错误文案");
        assert_eq!(rows[1].detail, "{\"items\":[]}", "成功行摘要 = ipcBrief(res, 400)");
        assert_eq!(engine_base(now, uptime), 900_000);
        assert_eq!(engine_base(5, 10), 0, "uptime 比 now 大不溢出");
        // 过滤
        let only_ui = merge_rows(&engine_rows, &ui_rows, uptime, now, Filter::Ui);
        assert!(only_ui.iter().all(|r| r.kind == RowKind::Ui) && only_ui.len() == 2);
        let only_engine = merge_rows(&engine_rows, &ui_rows, uptime, now, Filter::Engine);
        assert!(only_engine.iter().all(|r| r.kind == RowKind::Engine) && only_engine.len() == 2);
        // 只留最后 260 行
        let many: Vec<RequestLog> = (0..300).map(|i| ui(i, i, "/qxe/x", true)).collect();
        let rows = merge_rows(&[], &many, 0, now, Filter::All);
        assert_eq!(rows.len(), MERGED_MAX);
        assert_eq!(rows[0].at_ms, 40, "最旧的被切掉");
        // transport 缺省显示 engine
        assert_eq!(engine(0, "/qxe/x", "").src(), "engine");
        assert!(parse_engine(&json!({ "items": [
            { "at_ms": 5, "path": "/qxe/a", "status": "Ok", "ms": 1, "transport": "ws", "detail": "x" },
            "junk", { "path": "/qxe/b" }
        ] })).len() == 2);
    }

    #[test]
    fn detail_copy_and_counts_follow_legacy() {
        let e = ui(7, 0, "/qxe/commands", true);
        let row = merge_rows(&[], &[e], 0, 0, Filter::All).remove(0);
        let detail = row_detail(&row);
        assert!(detail.starts_with("路径: /qxe/commands\n耗时: 7ms\n\n请求:\n{\n  \"limit\": 80\n}\n\n响应:\n"), "{detail}");
        let failed = merge_rows(&[], &[ui(8, 0, "/qxe/x", false)], 0, 0, Filter::All).remove(0);
        assert!(row_detail(&failed).ends_with("错误:\n请求超时"));
        let eng = merge_rows(&[engine(1, "/qxe/layer-stack", "ws")], &[], 0, 0, Filter::All).remove(0);
        assert_eq!(row_detail(&eng), "路径: /qxe/layer-stack\n来源: ws\n状态: Ok\n耗时: 3ms\n\nnull → {\"ok\":true}");
        assert_eq!(l10n::translate_in("en-US", &row_detail(&eng)).lines().next().unwrap(), "Path: /qxe/layer-stack");
        // 复制 JSON
        let text = rows_json(&[eng]);
        assert!(text.contains("\"src\": \"ws\"") && text.contains("\"path\": \"/qxe/layer-stack\"") && text.starts_with("[\n  {"), "{text}");
        assert_eq!(count_text(12, 34), "界面 12 条 · 引擎 34 条");
        assert_eq!(l10n::translate_in("en-US", &count_text(12, 34)), "UI 12 entries · Engine 34 entries");
        assert_eq!(event_count_text(3), "3 条");
        assert_eq!(session_line(&Session { since_secs: 12, requests: 3, ..Default::default() }), "存活 12s · 3 次请求");
        assert_eq!(l10n::translate_in("en-US", &session_line(&Session { since_secs: 12, requests: 3, ..Default::default() })), "Alive 12s · 3 requests");
        assert_eq!(follow_label(true), "跟随：开");
        assert_eq!(follow_label(false), "跟随：关");
        assert_eq!(l10n::translate_in("en-US", &follow_label(false)), "Follow: Off");
        assert_eq!(endpoint_line(Some(54321)), "ws://127.0.0.1:54321/ws?token=***");
        assert_eq!(endpoint_line(None), "ws://127.0.0.1:?/ws?token=***");
        assert_eq!(Filter::parse("ui"), Filter::Ui);
        assert_eq!(Filter::parse("engine"), Filter::Engine);
        assert_eq!(Filter::parse("nope"), Filter::All);
    }

    #[test]
    fn composer_payload_and_format_follow_legacy() {
        assert_eq!(composer_payload(""), Ok(None));
        assert_eq!(composer_payload("  \n "), Ok(None));
        assert_eq!(composer_payload("null"), Ok(Some(Value::Null)));
        assert_eq!(composer_payload("{\"limit\":80}"), Ok(Some(json!({ "limit": 80 }))));
        assert!(composer_payload("{bad").is_err());
        assert_eq!(format_json(""), Ok(Value::Null));
        assert_eq!(format_json("[1,2]").map(|v| pretty(&v)).unwrap(), "[\n  1,\n  2\n]");
        assert!(format_json("{bad").is_err());
        assert_eq!(log_payload(), json!({ "limit": 150 }));
        assert_eq!(KNOWN_ROUTES.len(), 45);
        assert_eq!(KNOWN_ROUTES[0], "/qxe/environment");
    }

    #[test]
    fn near_bottom_uses_scroll_metrics() {
        let e = |offset: f32, content: f32, size: f32| ScrollEvent {
            offset: Point::new(px(offset), px(offset)),
            content_size: nsh_core::geometry::size(px(20.0), px(content)),
            size: nsh_core::geometry::size(px(20.0), px(size)),
            zoom_scale: 1.0,
        };
        assert!(is_near_bottom(&e(970.0, 1000.0, 60.0)), "差 30 < 40");
        assert!(!is_near_bottom(&e(900.0, 1000.0, 60.0)), "差 40 不算");
        assert!(is_near_bottom(&e(0.0, 10.0, 60.0)), "内容比视口短：一直在底部");
    }

    #[test]
    fn quiet_routes_and_strings_translate() {
        assert!(ipc::is_quiet(ck_core::ipc::routes::DEBUG_IPC_LOG));
        assert!(ipc::is_quiet(ck_core::ipc::routes::DEBUG_SOCKET_SESSIONS));
        assert!(!ipc::is_quiet(ck_core::ipc::routes::DEBUG_IPC_LOG_CLEAR), "清空要记进流水");
        for (zh, en) in [
            ("全部流水", "All Traffic"), ("只看界面进程", "UI Process Only"), ("只看引擎", "Engine Only"), ("刷新", "Refresh"),
            ("复制 JSON", "Copy JSON"), ("请求流水", "Request Log"), ("事件推送", "Event Push"), ("手动发送", "Send Manually"),
            ("直接调引擎 /qxe 路由", "Call engine /qxe routes directly"), ("JSON 请求体，可留空", "JSON request body, may be empty"),
            ("发送", "Send"), ("格式化", "Format"), ("回显最后一条", "Load Last Request"), ("详情", "Details"),
            ("点上面任意一行也可以看", "Click any row above to inspect it"), ("发送结果", "Send Result"), ("（还没发过请求）", "(No request sent yet)"),
            ("还没有请求", "No requests yet"), ("先填一个路由", "Enter a route first"), ("流水已复制", "Log copied"), ("复制失败: ", "Copy failed: "),
            ("JSON 不合法: ", "Invalid JSON: "), ("没有活动会话（引擎没连上？）", "No active sessions (engine not connected?)"),
        ] {
            assert_eq!(l10n::translate_in("en-US", zh), en, "{zh}");
        }
        assert!(l10n::translate_in("en-US", "请求体不是合法 JSON:\n").starts_with("Invalid JSON request body:"));
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<IpcDebugState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedIpcDebug() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: IpcDebugState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<IpcDebugState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedIpcDebug>());
        config.viewport = size(px(1080.0), px(720.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    #[test]
    fn ipc_debug_renders_toolbar_rows_sessions_composer_and_detail_headless() {
        let injected = IpcDebugState {
            loaded: true,
            engine: vec![engine(1, "/qxe/layer-stack", "ws"), EngineItem { status: "Err".into(), ..engine(2, "/qxe/key-sequence/status", "http") }],
            sessions: vec![Session { id: 7, transport: "ws".into(), since_secs: 12, origin: "ui".into(), requests: 3 }],
            events: vec![EventRow { at_ms: 0, path: "/qxf/layer/changed".into(), data: json!({ "layer": "nav" }) }],
            port: Some(54321),
            ..Default::default()
        };
        let mut app = mount(injected);
        app.wait_for("IPC 调试").expect("标题");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "ws://127.0.0.1:54321/ws?token=***", "全部流水", "刷新", "跟随：开", "清空", "复制 JSON", "请求流水", "事件推送",
            "引擎 2 条", "/qxe/layer-stack", "/qxe/key-sequence/status", "Err", "手动发送", "直接调引擎 /qxe 路由",
            "发送", "格式化", "回显最后一条", "发送结果", "#7", "ws", "ui",
            "存活 12s · 3 次请求",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        // 以 / 开头的 text: 选择器按正则解析，这里写成正则
        assert_eq!(app.screen().input_text("text:/qxe\\/environment/").expect("selector").as_deref(), Some("/qxe/environment"), "路由框默认值: {texts}");
        assert!(texts.contains("（还没发过请求）"), "结果框初值: {texts}");
        assert!(!texts.contains("详情"), "没点行之前不显示详情区: {texts}");
        assert!(app.screen().matches("text:JSON 请求体，可留空").expect("selector"), "请求体占位符: {texts}");
        // 点一行 → 详情
        app.press("/qxe/layer-stack").expect("点行");
        app.wait_for("详情").expect("详情区");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("路径: /qxe/layer-stack\n来源: ws\n状态: Ok\n耗时: 3ms"), "详情正文: {texts}");
        drop(app);

        // 事件页签：最新在前
        let mut app = mount(IpcDebugState {
            loaded: true,
            tab: Tab::Events,
            events: vec![
                EventRow { at_ms: 0, path: "/qxf/first".into(), data: json!(1) },
                EventRow { at_ms: 1, path: "/qxf/second".into(), data: json!({ "a": "中文" }) },
            ],
            ..Default::default()
        });
        app.wait_for("/qxf/second").expect("事件行");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("/qxf/first") && texts.contains("evt") && texts.contains("{\"a\":\"中文\"}"), "{texts}");
        assert!(texts.find("/qxf/second") < texts.find("/qxf/first"), "最新在前: {texts}");
        drop(app);

        // 空状态 + 跟随关 + 没拉过
        let mut app = mount(IpcDebugState { loaded: true, follow: false, ..Default::default() });
        app.wait_for("跟随：关").expect("跟随关");
        app.wait_for("没有活动会话（引擎没连上？）").expect("会话空状态");
        drop(app);
        let mut app = mount(IpcDebugState::default());
        app.wait_for("加载中…").expect("加载中");
        drop(app);
        let mut app = mount(IpcDebugState { loaded: true, tab: Tab::Events, ..Default::default() });
        app.wait_for("还没有事件推送。改配置、按键、切层都会触发 /qxf/*。").expect("事件空状态");
    }
}
