//! 与引擎（QuickCaps.exe）的 WebSocket 通信：移植自旧版 lib.rs 的 `IpcState::request` / `connect_loop`。
//!
//! 线程模型（与旧版的区别）：NSH 的 `run_app` 在自己的 UI 线程（也就是引擎线程）上跑且永不返回，
//! 那条线程不能阻塞、也没有 tokio 运行时；所以 tokio 运行时放独立线程，UI 侧只拿一个 [`IpcHandle`]：
//! - [`IpcHandle::request`] 把请求经无界通道交给 tokio 线程，再等 oneshot 回复（6 秒超时在 tokio 侧扫描）；
//! - 引擎事件：窗口显隐 / 语言切换 / toast 走 [`EngineEvent`] 通道（App 根组件在引擎线程上消费，见 lib.rs），
//!   其余事件原样广播（[`IpcHandle::subscribe`]），各窗口自己挑感兴趣的 path；
//! - 用的都是 `tokio::sync` 通道，它们不依赖 tokio 运行时，可以在 NSH 的执行器上直接 `.await`。
//!
//! 端口 / token：先读环境变量 `SOCKET_PORT` / `SOCKET_TOKEN`（引擎拉起界面时注入），
//! 没有就退回 `%APPDATA%\QuickCaps\socket.json`（引擎每次启动都重写，开发时对着已运行的引擎跑就用它）。
//! 每次重连都重新解析，引擎重启换了端口也能接上。
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::locale::tr;

/// 请求超时（与旧版一致）。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
/// 断线后重连间隔。
const RECONNECT_DELAY: Duration = Duration::from_secs(2);
/// 没拿到端口时的提示间隔。
const NO_PORT_DELAY: Duration = Duration::from_secs(3);
/// 广播通道容量：没人订阅时事件直接丢，满了也让后来的覆盖旧的。
const EVENT_CAPACITY: usize = 256;

/// 一次待回复的请求（tokio 线程消费）。
struct Outgoing {
    id: u64,
    text: String,
    reply: oneshot::Sender<Result<Value, String>>,
}

/// 请求 id -> (发出时间, 回复通道)。超时由 tokio 线程扫描。
type PendingMap = Arc<Mutex<HashMap<u64, (Instant, oneshot::Sender<Result<Value, String>>)>>>;

/// 需要引擎线程立刻处理的引擎事件（其余事件只广播）。
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// `/qxf/show-window` 或 `/qxf/window/action`：`{window, action}`。
    WindowAction { window: String, action: String },
    /// `/qxf/locale`：已规范化的语言（`zh-CN` / `en-US`）。
    Locale(&'static str),
    /// `/qxf/toast`：`{message, duration}`。文案引擎已按当前语言生成，界面不再翻译；
    /// toast 窗口可能还没开，所以要引擎线程立刻处理（见 `windows::toast::show`）。
    Toast {
        message: String,
        /// 毫秒；缺省或 0 由 toast 模块换成默认值。
        duration: Option<u64>,
    },
}

/// UI 侧句柄：任何线程可用（Send + Sync）。
#[derive(Clone)]
pub struct IpcHandle {
    tx: mpsc::UnboundedSender<Outgoing>,
    next_id: Arc<AtomicU64>,
    connected: Arc<AtomicBool>,
    engine_events: mpsc::UnboundedSender<EngineEvent>,
    events: broadcast::Sender<Value>,
}

impl IpcHandle {
    /// 是否已连上引擎。
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// 向引擎发一次 `/qxe`/`/qxb` 请求并等待回复（6 秒超时）；
    /// 结束后记一条界面进程流水（[`request_log`]，调试页自己轮询的 [`QUIET_ROUTES`] 除外）。
    pub async fn request(&self, path: &str, data: Value) -> Result<Value, String> {
        let at_ms = now_ms();
        let started = Instant::now();
        let (id, result) = self.send(path, data.clone()).await;
        if !is_quiet(path) {
            let ms = started.elapsed().as_millis() as u64;
            record(RequestLog {
                id,
                at_ms,
                path: path.to_owned(),
                ok: result.is_ok(),
                ms,
                req: data,
                res: result.clone(),
            });
        }
        result
    }

    /// [`Self::request`] 的本体：组帧、投递、等回复（不记流水）。返回请求 id 与结果。
    async fn send(&self, path: &str, data: Value) -> (u64, Result<Value, String>) {
        if !self.is_connected() {
            return (0, Err(tr("尚未连接到引擎（QuickCaps.exe 是否在运行？）")));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        let payload = json!({ "id": id, "path": path, "method": "POST", "data": data });
        let sent = self.tx.send(Outgoing { id, text: payload.to_string(), reply: tx });
        if let Err(_) = sent {
            return (id, Err(tr("发送失败：连接已关闭")));
        }
        // 通道被丢弃（连接断了 / 超时被清理）都按「引擎没有响应」处理
        (id, rx.await.unwrap_or_else(|_| Err(tr("引擎没有响应"))))
    }

    /// 订阅引擎推送的全部事件（含窗口 / 语言事件的原样 JSON）。
    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }
}

// ────────────── 界面进程的请求流水（IPC 调试窗口）──────────────
// 旧版 web/app.js 的 invoke()：每次请求进一个 400 条的环形缓冲（IPC_LOG），调试页再和引擎的
// /qxe/debug/ipc-log 合并显示。缓冲在任何线程都可写（tokio 线程 / 引擎线程都走 IpcHandle::request），
// 读是快照；变化经 watch 通道通知引擎线程上的窗口重画。

/// 环形缓冲上限（旧版 `IPC_LOG_MAX`）。
pub const REQUEST_LOG_MAX: usize = 400;
/// 调试页自己轮询的两个路由不进流水（旧版 `IPC_QUIET`），否则两秒一条会把日志刷满。
pub const QUIET_ROUTES: &[&str] = &[
    ck_core::ipc::routes::DEBUG_IPC_LOG,
    ck_core::ipc::routes::DEBUG_SOCKET_SESSIONS,
];

/// 一次界面进程请求的流水（旧版 `IPC_LOG` 的 entry：`{id, at, path, ok, ms, req, res | err}`）。
#[derive(Clone, Debug, PartialEq)]
pub struct RequestLog {
    pub id: u64,
    /// 发出时刻（Unix 毫秒）。
    pub at_ms: u64,
    pub path: String,
    pub ok: bool,
    /// 耗时（毫秒）。
    pub ms: u64,
    /// 请求体（`null` 表示没带）。
    pub req: Value,
    /// 成功时的回复数据 / 失败时的错误文案。
    pub res: Result<Value, String>,
}

/// 这条路由要不要记进流水（调试页自己的轮询不记）。
pub fn is_quiet(path: &str) -> bool {
    QUIET_ROUTES.contains(&path)
}

/// 当前时刻（Unix 毫秒）。
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static REQUEST_LOG: Mutex<VecDeque<RequestLog>> = Mutex::new(VecDeque::new());
static REQUEST_LOG_SEQ: AtomicU64 = AtomicU64::new(0);
static REQUEST_LOG_WATCH: once_cell::sync::OnceCell<watch::Sender<u64>> = once_cell::sync::OnceCell::new();

fn request_log_watch() -> &'static watch::Sender<u64> {
    REQUEST_LOG_WATCH.get_or_init(|| watch::channel(0).0)
}

/// 记一条流水：超出上限丢最旧的；通知订阅者（没人订阅也不算错）。
pub fn record(entry: RequestLog) {
    let mut log = REQUEST_LOG.lock();
    log.push_back(entry);
    while log.len() > REQUEST_LOG_MAX {
        log.pop_front();
    }
    drop(log);
    let _ = request_log_watch().send(REQUEST_LOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1);
}

/// 流水快照（先发出的在前）。
pub fn request_log() -> Vec<RequestLog> {
    REQUEST_LOG.lock().iter().cloned().collect()
}

/// 「清空」：只清界面进程这一侧的流水（引擎那边另外调 `/qxe/debug/ipc-log/clear`）。
pub fn clear_request_log() {
    REQUEST_LOG.lock().clear();
    let _ = request_log_watch().send(REQUEST_LOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1);
}

/// 订阅流水变化（每次 [`record`] / [`clear_request_log`] 都会通知一次；初值立即可读）。
pub fn subscribe_requests() -> watch::Receiver<u64> {
    request_log_watch().subscribe()
}

static IPC: once_cell::sync::OnceCell<IpcHandle> = once_cell::sync::OnceCell::new();
/// tokio 运行时的句柄（connect_loop 在运行时里跑，第一次进入时记下）：给不在运行时里的代码起计时任务用。
static TOKIO: once_cell::sync::OnceCell<tokio::runtime::Handle> = once_cell::sync::OnceCell::new();

/// 起一个 tokio 侧的计时：`after` 到点后 receiver 收到 `()`。
///
/// 为什么绕到 tokio：空闲退出要在一个窗口都没有时计时，这段等待必须完全独立于 NSH 的调度（NSH 的 `timer`
/// 只在归属根组件的任务里可靠——窗口回调里 spawn 的任务会随窗口销毁被丢掉）。tokio 在 `ck-ipc` 线程上自己跑，
/// 到点后经 oneshot 的 waker 把等它的 NSH 任务叫醒（实测没有可见窗口时也能唤醒，和引擎事件同一条路）。
/// oneshot 不依赖 tokio 运行时上下文，可以直接在 NSH 的执行器上 await。IPC 没启动时返回 None。
pub fn sleep(after: Duration) -> Option<tokio::sync::oneshot::Receiver<()>> {
    let runtime = TOKIO.get()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    runtime.spawn(async move {
        tokio::time::sleep(after).await;
        let _ = tx.send(());
    });
    Some(rx)
}
/// 引擎线程消费的窗口 / 语言事件接收端：App 根组件启动时取走一次。
static ENGINE_EVENTS_RX: Mutex<Option<mpsc::UnboundedReceiver<EngineEvent>>> = Mutex::new(None);

/// 启动 IPC 后台线程（幂等），返回句柄。必须在 `run_app` 之前调用。
pub fn start() -> &'static IpcHandle {
    IPC.get_or_init(|| {
        let connected = Arc::new(AtomicBool::new(false));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = mpsc::unbounded_channel::<Outgoing>();
        let (engine_events, engine_rx) = mpsc::unbounded_channel::<EngineEvent>();
        let (events, _) = broadcast::channel::<Value>(EVENT_CAPACITY);
        *ENGINE_EVENTS_RX.lock() = Some(engine_rx);
        let handle = IpcHandle {
            tx,
            next_id: Arc::new(AtomicU64::new(0)),
            connected: connected.clone(),
            engine_events,
            events,
        };
        let worker = handle.clone();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("启动 tokio 运行时");
        std::thread::Builder::new()
            .name("ck-ipc".into())
            .spawn(move || runtime.block_on(connect_loop(worker, rx, pending, connected)))
            .expect("启动 IPC 线程");
        handle
    })
}

/// 已启动的 IPC 句柄（测试里可能没启动）。
pub fn handle() -> Option<&'static IpcHandle> {
    IPC.get()
}

/// 取走引擎事件接收端（只有第一个调用者拿到）。
pub fn take_engine_events() -> Option<mpsc::UnboundedReceiver<EngineEvent>> {
    ENGINE_EVENTS_RX.lock().take()
}

/// 一条引擎消息该不该让引擎线程立刻动手：窗口显隐与语言切换要。
pub fn route_engine_event(v: &Value) -> Option<EngineEvent> {
    let path = v.get("path")?.as_str()?;
    let data = &v["data"];
    match path {
        p if p == ck_core::ipc::routes::EVT_LOCALE => data["locale"]
            .as_str()
            .map(|raw| EngineEvent::Locale(ck_core::i18n::normalize(raw))),
        p if p == ck_core::ipc::routes::EVT_TOAST => data["message"]
            .as_str()
            .filter(|message| !message.is_empty())
            .map(|message| EngineEvent::Toast {
                message: message.to_owned(),
                duration: data["duration"].as_u64(),
            }),
        p if p == ck_core::ipc::routes::EVT_SHOW_WINDOW
            || p == ck_core::ipc::routes::EVT_WINDOW_ACTION =>
        {
            let window = data["window"].as_str().unwrap_or("").to_owned();
            if window.is_empty() {
                return None;
            }
            Some(EngineEvent::WindowAction {
                window,
                action: data["action"].as_str().unwrap_or("show").to_owned(),
            })
        }
        _ => None,
    }
}

/// which-key / HUD 的一个候选（`candidates[]`，同引擎的 `Candidate`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// 整条按键序列（如 `cx-m-a`）。
    pub keys: String,
    /// 动作说明。
    pub label: String,
    /// 按下这一段之后序列还没完（指向更深层的前缀）。
    pub is_prefix: bool,
    /// 下一段要按的键。
    pub next: String,
}

/// EVT_KEY_SEQUENCE / `/qxe/key-sequence/status` 的数据：`{matched, candidates, outcome, timeout_active}`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeySequence {
    pub matched: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub outcome: String,
    pub timeout_active: bool,
}

/// 解析一条按键序列事件 / 状态回复：缺的字段按空处理，不是对象的候选跳过。
pub fn key_sequence(data: &Value) -> KeySequence {
    let strings = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    KeySequence {
        matched: strings(&data["matched"]),
        candidates: data["candidates"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|c| c.is_object())
                    .map(|c| Candidate {
                        keys: c["keys"].as_str().unwrap_or_default().to_owned(),
                        label: c["label"].as_str().unwrap_or_default().to_owned(),
                        is_prefix: c["is_prefix"].as_bool().unwrap_or(false),
                        next: c["next"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        outcome: data["outcome"].as_str().unwrap_or_default().to_owned(),
        timeout_active: data["timeout_active"].as_bool().unwrap_or(false),
    }
}

#[cfg(test)]
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("测试 tokio 运行时")
        .block_on(future)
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

/// `%APPDATA%\<APP_DATA_DIR_NAME>\socket.json` 里的 `socket_server_port` / `socket_server_token`。
pub fn socket_json() -> Option<(u16, String)> {
    let appdata = std::env::var("APPDATA").ok()?;
    let dir = std::env::var(ck_core::ipc::env_keys::APP_DATA_DIR_NAME)
        .unwrap_or_else(|_| ck_core::APP_DATA_DIR_NAME.to_owned());
    let raw = std::fs::read_to_string(Path::new(&appdata).join(dir).join("socket.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    Some((
        v["socket_server_port"].as_u64()? as u16,
        v["socket_server_token"].as_str()?.to_owned(),
    ))
}

/// 当前该连哪里：环境变量优先，缺的用 socket.json 补。
fn endpoint() -> (u16, String) {
    let mut port = env_port();
    let mut token = env_token();
    if port == 0 || token.is_empty() {
        if let Some((p, t)) = socket_json() {
            if port == 0 {
                port = p;
            }
            if token.is_empty() {
                token = t;
            }
        }
    }
    (port, token)
}

/// 把超时的请求清掉并回复「请求超时」。
fn fail_timeouts(pending: &PendingMap) {
    let now = Instant::now();
    let expired: Vec<_> = {
        let mut map = pending.lock();
        let ids: Vec<u64> = map
            .iter()
            .filter(|(_, (at, _))| now.duration_since(*at) >= REQUEST_TIMEOUT)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter().filter_map(|id| map.remove(&id)).collect()
    };
    for (_, reply) in expired {
        let _ = reply.send(Err(tr("请求超时")));
    }
}

/// 连接断开：所有在途请求立刻失败，不等超时。
fn fail_all(pending: &PendingMap, message: String) {
    let all: Vec<_> = pending.lock().drain().collect();
    for (_, (_, reply)) in all {
        let _ = reply.send(Err(message.clone()));
    }
}

/// 一条消息：有 `status` 的是请求回复，有 `path` 的是引擎推送。
fn on_message(handle: &IpcHandle, pending: &PendingMap, v: Value) {
    if v.get("status").is_some() {
        let id = v["id"].as_u64().unwrap_or(0);
        if let Some((_, reply)) = pending.lock().remove(&id) {
            let ok = v["status"].as_str().unwrap_or("") == "Ok";
            let data = v.get("data").cloned().unwrap_or(Value::Null);
            let err = v["error"].as_str().unwrap_or("").to_owned();
            let _ = reply.send(if ok { Ok(data) } else { Err(err) });
        }
        return;
    }
    if v.get("path").is_some() {
        if let Some(event) = route_engine_event(&v) {
            let _ = handle.engine_events.send(event);
        }
        // 没人订阅 / 通道满了都不是错误
        let _ = handle.events.send(v);
    }
}

async fn connect_loop(
    handle: IpcHandle,
    mut rx: mpsc::UnboundedReceiver<Outgoing>,
    pending: PendingMap,
    connected: Arc<AtomicBool>,
) {
    let mut sweep = tokio::time::interval(REQUEST_TIMEOUT / 12);
    let _ = TOKIO.set(tokio::runtime::Handle::current());
    loop {
        let (port, token) = endpoint();
        if port == 0 {
            // 旧版行为：没端口就每 3 秒提示一次「请从托盘启动」。
            // 注意要走 engine_events（根组件把它变成 toast 窗口），只塞进广播是没人处理的。
            let _ = handle.engine_events.send(EngineEvent::Toast {
                message: tr("未拿到引擎端口，请从托盘启动"),
                duration: None,
            });
            tokio::time::sleep(NO_PORT_DELAY).await;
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
                                Some(Outgoing { id, text, reply }) => {
                                    if write.send(Message::Text(text)).await.is_err() {
                                        let _ = reply.send(Err(tr("发送失败：连接已关闭")));
                                        break;
                                    }
                                    pending.lock().insert(id, (Instant::now(), reply));
                                }
                                None => return,
                            }
                        }
                        incoming = read.next() => {
                            match incoming {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                        on_message(&handle, &pending, v);
                                    }
                                }
                                Some(Ok(Message::Close(_))) | None => break,
                                Some(Ok(_)) => {}
                                Some(Err(_)) => break,
                            }
                        }
                        _ = sweep.tick() => fail_timeouts(&pending),
                    }
                }
                connected.store(false, Ordering::Relaxed);
                fail_all(&pending, tr("与引擎的连接已断开"));
                log::warn!("与引擎的连接断开，2 秒后重连");
            }
            Err(e) => {
                log::warn!("连接引擎失败: {e}");
                connected.store(false, Ordering::Relaxed);
            }
        }
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_without_connection_fails_fast() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let (engine_events, _) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(4);
        let handle = IpcHandle {
            tx,
            next_id: Arc::new(AtomicU64::new(0)),
            connected: Arc::new(AtomicBool::new(false)),
            engine_events,
            events,
        };
        let err = block_on(handle.request("/qxb/environment", Value::Null))
            .expect_err("未连接必须立刻报错");
        assert_eq!(err, "尚未连接到引擎（QuickCaps.exe 是否在运行？）");
    }

    #[test]
    fn routes_window_and_locale_events_only() {
        let show = json!({"path": "/qxf/show-window", "data": {"window": "hud", "action": "show"}});
        assert_eq!(
            route_engine_event(&show),
            Some(EngineEvent::WindowAction { window: "hud".into(), action: "show".into() })
        );
        let action = json!({"path": "/qxf/window/action", "data": {"window": "toast"}});
        assert_eq!(
            route_engine_event(&action),
            Some(EngineEvent::WindowAction { window: "toast".into(), action: "show".into() })
        );
        let locale = json!({"path": "/qxf/locale", "data": {"locale": "en-US"}});
        assert_eq!(route_engine_event(&locale), Some(EngineEvent::Locale("en-US")));
        // toast：文案必填（空的不弹），duration 原样带走（缺省 → None）
        let toast = json!({"path": "/qxf/toast", "data": {"message": "hi", "duration": 1200}});
        assert_eq!(
            route_engine_event(&toast),
            Some(EngineEvent::Toast { message: "hi".into(), duration: Some(1200) })
        );
        assert_eq!(
            route_engine_event(&json!({"path": "/qxf/toast", "data": {"message": "x"}})),
            Some(EngineEvent::Toast { message: "x".into(), duration: None })
        );
        assert_eq!(route_engine_event(&json!({"path": "/qxf/toast", "data": {"message": ""}})), None);
        assert_eq!(route_engine_event(&json!({"path": "/qxf/toast", "data": {"duration": 5}})), None);
        // 其它事件只广播，不进引擎线程通道；空窗口名也忽略
        assert_eq!(
            route_engine_event(&json!({"path": "/qxf/layer/changed", "data": {"layer": "nav"}})),
            None
        );
        assert_eq!(
            route_engine_event(&json!({"path": "/qxf/show-window", "data": {"window": ""}})),
            None
        );
    }

    #[test]
    fn key_sequence_parses_candidates_leniently() {
        let data = json!({
            "matched": ["m", 7, "a"],
            "candidates": [
                { "keys": "cx-m-a", "label": "全选", "is_prefix": false, "next": "a" },
                { "keys": "cx-m-b", "label": "加粗", "is_prefix": true },
                "junk",
                { "keys": "cx-m-c", "label": "拷贝", "is_prefix": false, "next": "c" }
            ],
            "outcome": "InFlight",
            "timeout_active": true
        });
        let seq = key_sequence(&data);
        assert_eq!(seq.matched, vec!["m".to_owned(), "a".to_owned()]);
        assert_eq!(seq.outcome, "InFlight");
        assert!(seq.timeout_active);
        assert_eq!(seq.candidates.len(), 3, "不是对象的候选跳过");
        assert_eq!(seq.candidates[0].next, "a");
        assert!(seq.candidates[1].is_prefix);
        assert_eq!(seq.candidates[1].next, "", "缺 next 按空");
        // 空数据 / 空候选（hide_which_key 推的那种）
        let empty = key_sequence(&json!({"matched": [], "candidates": [], "outcome": "Completed"}));
        assert!(empty.candidates.is_empty());
        assert_eq!(empty.outcome, "Completed");
        assert_eq!(key_sequence(&Value::Null), KeySequence::default());
    }

    #[test]
    fn timeouts_fail_pending_requests() {
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = oneshot::channel();
        pending.lock().insert(1, (Instant::now() - REQUEST_TIMEOUT, tx));
        fail_timeouts(&pending);
        assert_eq!(block_on(rx).unwrap(), Err("请求超时".to_owned()));
        assert!(pending.lock().is_empty());
    }

    #[test]
    fn request_log_is_a_bounded_ring_and_notifies() {
        // 并行测试里 request_without_connection_fails_fast 也会记一条，所以只数自己记的那些
        fn mine(log: &[RequestLog]) -> Vec<&RequestLog> {
            log.iter().filter(|e| e.path == "/qxe/ring-test").collect()
        }
        let rx = subscribe_requests();
        for i in 0..(REQUEST_LOG_MAX as u64 + 5) {
            record(RequestLog {
                id: i,
                at_ms: i,
                path: "/qxe/ring-test".into(),
                ok: i % 2 == 0,
                ms: 1,
                req: Value::Null,
                res: Ok(Value::Null),
            });
        }
        let log = request_log();
        assert_eq!(log.len(), REQUEST_LOG_MAX, "超出的丢最旧");
        let ours = mine(&log);
        assert!(ours.len() >= REQUEST_LOG_MAX - 1, "自己记的都在: {}", ours.len());
        // 并行的那条流水可能挤掉自己一条：首 id 只能是 5 或 6
        assert!((5..=6).contains(&ours.first().map(|e| e.id).unwrap_or(0)), "最旧的几条被挤出: {:?}", ours.first().map(|e| e.id));
        assert_eq!(ours.last().map(|e| e.id), Some(REQUEST_LOG_MAX as u64 + 4));
        assert!(rx.has_changed().unwrap(), "订阅者收到通知");
        clear_request_log();
        // 别的测试可能同时在并行记录请求，只看本测试自己的路径。
        assert!(mine(&request_log()).is_empty());
    }
}
