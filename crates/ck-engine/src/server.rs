//! 本地 IPC 服务：axum + WebSocket（origin + token 双校验）
use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use ck_core::ipc::{routes, QxRequest, QxResponse};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::dispatch;
use crate::state::Ctx;
use crate::win;

#[derive(Clone)]
struct AppState {
    ctx: Arc<Ctx>,
}

pub fn start(ctx: Arc<Ctx>) -> anyhow::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    ctx.port.store(port as u32, Ordering::Relaxed);

    // 端口 + token 落盘，便于调试/CLI
    let socket_file = ctx.data_dir.join("socket.json");
    if let Ok(s) = serde_json::to_string_pretty(&json!({
        "socket_server_port": port,
        "socket_server_token": ctx.token,
    })) {
        std::fs::write(&socket_file, s).ok();
    }
    // 键名保持原样写进 kv_storage，方便 UI/工具直接读取
    ctx.store.lock().set_kv("quickcaps_engine.socket_server_port", &port.to_string());
    ctx.store.lock().set_kv("quickcaps_engine.socket_server_token", &ctx.token);
    log::info!("IPC 服务监听 127.0.0.1:{port}（token 已写入 socket.json / kv_storage）");

    let state = AppState { ctx: ctx.clone() };
    let app = Router::new()
        .route("/ws", get(ws_upgrade))
        .route(routes::WS_CONNECT, get(ws_upgrade))
        .route("/health", get(health))
        .route("/*path", get(http_handler).post(http_handler))
        .with_state(state);

    let ctx2 = ctx.clone();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                log::error!("创建 tokio runtime 失败: {e}");
                return;
            }
        };
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => l,
                Err(e) => {
                    log::error!("接管监听失败: {e}");
                    return;
                }
            };
            if let Err(e) = axum::serve(listener, app).await {
                log::error!("IPC 服务退出: {e}");
            }
            let _ = ctx2;
        });
    });

    Ok(port)
}

fn origin_ok(origin: &str) -> bool {
    origin.is_empty()
        || origin.starts_with("tauri://localhost")
        || origin.starts_with("http://tauri.localhost")
        || origin.starts_with("https://tauri.localhost")
}

async fn health(State(st): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "app": "QuickCaps",
        "version": ck_core::APP_VERSION,
        "port": st.ctx.port.load(Ordering::Relaxed),
    }))
}

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
    origin: Option<String>,
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    Query(q): Query<WsQuery>,
    State(st): State<AppState>,
) -> Response {
    let token = q.token.unwrap_or_default();
    let origin = q.origin.unwrap_or_default();
    if token != st.ctx.token || !origin_ok(&origin) {
        log::warn!("WS 连接被拒绝：origin={origin} token 校验失败");
        return (StatusCode::UNAUTHORIZED, "invalid token or origin").into_response();
    }
    ws.on_upgrade(move |socket| ws_loop(socket, st.ctx, origin))
}

async fn ws_loop(mut socket: WebSocket, ctx: Arc<Ctx>, origin: String) {
    let session_id = ctx.session_open(&origin, "ws");
    log::info!(
        "UI 已连接（WebSocket）#{} origin={origin} 会话数={}",
        session_id,
        ctx.sessions_snapshot().len()
    );
    let mut rx = ctx.events.subscribe();
    // 新连接（含重连）先同步一次语言，避免 UI 沿用旧的 RUNTIME_LOCALE。
    ctx.emit(routes::EVT_LOCALE, json!({ "locale": ctx.locale() }));
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        ctx.session_touch(session_id);
                        let resp = match serde_json::from_str::<QxRequest>(&text) {
                            Ok(req) => dispatch_timed(&ctx, req, "ws"),
                            Err(e) => {
                                let detail = e.to_string();
                                QxResponse::err(
                                    0,
                                    ctx.tr_format("请求格式错误: {}", &[detail.as_str()]),
                                )
                            }
                        };
                        let body = serde_json::to_string(&resp).unwrap_or_default();
                        if socket.send(Message::Text(body)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            evt = rx.recv() => {
                if let Ok(evt) = evt {
                    let body = serde_json::to_string(&evt).unwrap_or_default();
                    if socket.send(Message::Text(body)).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
    ctx.session_close(session_id);
    log::info!("UI 断开连接 #{}", session_id);
}

async fn http_handler(
    axum::extract::Path(path): axum::extract::Path<String>,
    headers: HeaderMap,
    State(st): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let token = headers
        .get("x-socket-token")
        .or_else(|| headers.get("token"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if token != st.ctx.token || !origin_ok(&origin) {
        log::warn!("HTTP 请求被拒绝：origin={origin}");
        return (
            StatusCode::UNAUTHORIZED,
            Json(QxResponse::unauthorized(0)),
        )
            .into_response();
    }
    let req = QxRequest {
        id: 0,
        path: format!("/{path}"),
        method: None,
        data: body.map(|b| b.0).unwrap_or(Value::Null),
    };
    let resp = dispatch_timed(&st.ctx, req, "http");
    let mut r = Json(resp).into_response();
    r.headers_mut().insert(
        "Access-Control-Allow-Origin",
        "http://tauri.localhost".parse().unwrap(),
    );
    r
}

/// 统一请求分发（HTTP 与 WS 共用）
#[allow(dead_code)] // 预留给 WS 入口；当前 WS 走 dispatch_timed
pub fn handle_request(ctx: &Arc<Ctx>, req: QxRequest) -> QxResponse {
    dispatch_timed(ctx, req, "ws")
}

/// 带计时的分发：把每次调用写进 IPC 流水，供「IPC 调试」页 / `/qxe/debug/ipc-log` 查看
fn dispatch_timed(ctx: &Arc<Ctx>, req: QxRequest, transport: &str) -> QxResponse {
    let started = std::time::Instant::now();
    let path = req.path.split('?').next().unwrap_or("").to_string();
    let req_summary = summarize(&req.data);
    let resp = dispatch_request(ctx, req);
    let ms = started.elapsed().as_millis() as u64;
    // 调试页自己轮询的两个路由不记录，否则日志会被自己刷满
    let quiet = matches!(
        path.as_str(),
        routes::DEBUG_IPC_LOG | routes::DEBUG_SOCKET_SESSIONS
    );
    if !quiet {
        ctx.log_ipc(
            &path,
            &resp.status,
            ms,
            transport,
            format!("{req_summary} → {}", summarize(&resp.data)),
        );
    }
    resp
}

/// 请求/响应摘要（紧凑 JSON，超长由 log_ipc 截断）
fn summarize(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::String(s) => format!("{s:?}"),
        other => other.to_string(),
    }
}

fn dispatch_request(ctx: &Arc<Ctx>, req: QxRequest) -> QxResponse {
    let id = req.id;
    let path = req.path.split('?').next().unwrap_or("").to_string();
    let data = req.data;

    match path.as_str() {
        routes::ENVIRONMENT => QxResponse::ok(
            id,
            json!({
                "app_name": ck_core::APP_NAME,
                "app_version": ck_core::APP_VERSION,
                "platform": "windows",
                "data_dir": ctx.data_dir,
                "config_path": ctx.config_path,
                "log_dir": ctx.log_dir,
                "db_path": ctx.db_path,
                "socket_port": ctx.port.load(Ordering::Relaxed),
                "paused": ctx.paused.load(Ordering::Relaxed),
                "uptime_secs": ctx.started_at.elapsed().as_secs(),
                "locale": ctx.locale(),
            }),
        ),

        routes::CONFIG => {
            let cfg = ctx.config();
            QxResponse::ok(
                id,
                json!({
                    "config": cfg.to_json(),
                    "path": ctx.config_path,
                    "raw": std::fs::read_to_string(&ctx.config_path).unwrap_or_default(),
                }),
            )
        }

        // /qxe/config/raw 独立返回未解析的 jsonc 原文
        routes::CONFIG_RAW => QxResponse::ok(
            id,
            json!({ "raw": std::fs::read_to_string(&ctx.config_path).unwrap_or_default() }),
        ),
        routes::CONFIG_STATUS => {
            let text = std::fs::read_to_string(&ctx.config_path).unwrap_or_default();
            let mut outcome = ck_core::config::KeymapConfig::parse(&text);
            outcome.errors = ctx.tr_config_errors(outcome.errors);
            QxResponse::ok(
                id,
                json!({
                    "valid": outcome.errors.is_empty(),
                    "errors": outcome.errors,
                    "layer_count": outcome.config.as_ref().map(|c| c.layers.len()).unwrap_or(0),
                    "item_count": ctx.compiled.read().item_count(),
                }),
            )
        }

        routes::CONFIG_SAVE => {
            let raw = data.get("raw").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            if raw.trim().is_empty() {
                return QxResponse::err(id, ctx.tr("内容为空"));
            }
            // 先验证再落盘，避免把配置写坏
            let mut outcome = ck_core::config::KeymapConfig::parse(&raw);
            outcome.errors = ctx.tr_config_errors(outcome.errors);
            if let Err(e) = crate::state::atomic_write_config(&ctx.config_path, &raw) {
                let detail = e.to_string();
                return QxResponse::err(
                    id,
                    ctx.tr_format("写入失败: {}", &[detail.as_str()]),
                );
            }
            let ok = ctx.reload_config();
            QxResponse::ok(
                id,
                json!({ "ok": ok, "errors": outcome.errors, "path": ctx.config_path }),
            )
        }

        routes::CONFIG_RESET => {
            let backup = ctx.config_path.with_extension("jsonc.bak");
            let _ = std::fs::copy(&ctx.config_path, &backup);
            let text = ck_core::config::DEFAULT_KEYMAP_JSONC;
            if let Err(e) = crate::state::atomic_write_config(&ctx.config_path, text) {
                let detail = e.to_string();
                return QxResponse::err(
                    id,
                    ctx.tr_format("写入失败: {}", &[detail.as_str()]),
                );
            }
            ctx.reload_config();
            QxResponse::ok(id, json!({ "ok": true, "backup": backup }))
        }

        routes::CONFIG_APPEND_ITEM => {
            let layer_name = data.get("layer").and_then(|v| v.as_str()).unwrap_or("quickcaps_1_0_win");
            let keys = data.get("keys").and_then(|v| v.as_str()).unwrap_or("");
            let action = data.get("action").cloned().unwrap_or(Value::String("noop".into()));
            if keys.trim().is_empty() {
                return QxResponse::err(id, ctx.tr("keys 不能为空"));
            }
            let text = std::fs::read_to_string(&ctx.config_path).unwrap_or_default();
            let mut root: Value = match ck_core::config::jsonc_parse(&text) {
                Ok(v) => v,
                Err(e) => {
                    let detail = e.to_string();
                    return QxResponse::err(
                        id,
                        ctx.tr_format("现有配置解析失败: {}", &[detail.as_str()]),
                    );
                }
            };
            let Some(layers) = root.get_mut("layers").and_then(|v| v.as_array_mut()) else {
                return QxResponse::err(id, ctx.tr("配置里没有 layers"));
            };
            let mut found = false;
            for layer in layers.iter_mut() {
                let name = layer
                    .get("name")
                    .or_else(|| layer.get("id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name == layer_name {
                    found = true;
                    // 层不是对象（用户手改坏了配置）时不能 unwrap，release 下 panic=abort 会直接退出进程
                    let Some(bindings) = layer
                        .as_object_mut()
                        .map(|o| o.entry("bindings").or_insert(json!({})))
                    else {
                        return QxResponse::err(
                            id,
                            ctx.tr_format("层 {} 不是对象", &[layer_name]),
                        );
                    };
                    match bindings {
                        Value::Object(map) => {
                            map.insert(keys.to_string(), action.clone());
                        }
                        _ => return QxResponse::err(id, ctx.tr("layer.bindings 结构不支持")),
                    }
                }
            }
            if !found {
                return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer_name]));
            }
            let pretty = serde_json::to_string_pretty(&root).unwrap_or(text);
            if let Err(e) = crate::state::atomic_write_config(&ctx.config_path, &pretty) {
                let detail = e.to_string();
                return QxResponse::err(
                    id,
                    ctx.tr_format("写入失败: {}", &[detail.as_str()]),
                );
            }
            ctx.reload_config();
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::CONFIG_REVEAL => {
            // explorer 的 /select 参数必须把路径整体加引号，否则含空格的目录会被拆断
            let cmd = format!("/select,\"{}\"", ctx.config_path.display());
            win::open_with_args("explorer.exe", &cmd);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::CONFIG_OPEN_IN_EDITOR => {
            win::open_path(&ctx.config_path.to_string_lossy());
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::RELOAD_CONFIG => {
            let ok = ctx.reload_config();
            QxResponse::ok(id, json!({ "ok": ok }))
        }

        routes::USER_SETTINGS => {
            let mut s = ctx.settings.read().clone();
            // 开机的真实状态只看注册表：否则会出现「设置里明明开着、开机却没启动」
            s.general.is_start_at_login = crate::shell::read_run_key();
            QxResponse::ok(id, json!(s))
        }

        routes::USER_SETTINGS_SET => {
            let mut s = ctx.settings.read().clone();
            let old_locale = ck_core::i18n::normalize(&s.general.locale);
            let mut cur = serde_json::to_value(&s).unwrap_or(Value::Null);
            merge_json(&mut cur, &data);
            if let Ok(next) = serde_json::from_value::<ck_core::settings::UserSettings>(cur) {
                let locale_changed =
                    ck_core::i18n::normalize(&next.general.locale) != old_locale;
                s = next;
                *ctx.settings.write() = s.clone();
                ctx.save_settings();
                // 主题可能变了：原生 toast 的配色跟着切
                crate::toast::set_light(ctx.resolved_theme() == "light");
                if locale_changed {
                    // 托盘提示/菜单下一次读取 settings 即生效；悬浮提示需要主动刷新。
                    crate::shell::refresh_tray_tip();
                    ctx.emit(routes::EVT_LOCALE, json!({ "locale": ctx.locale() }));
                }
                // 自启动不能只是个存在数据库里的布尔值：和注册表实际状态对齐。
                // 这里比较的是「注册表」而不是「旧内存值」，这样手动删过 / 改过
                // Run 项造成的漂移也能被纠正回来。
                let want = s.general.is_start_at_login;
                if want != crate::shell::read_run_key() {
                    if crate::shell::apply_start_at_login(want) {
                        log::info!("设置页切换开机自启 -> {want}");
                    } else {
                        // 写失败就回滚，避免界面与实际状态不一致
                        s.general.is_start_at_login = !want;
                        *ctx.settings.write() = s.clone();
                        ctx.save_settings();
                        log::warn!("设置页切换开机自启失败，已回滚");
                    }
                    ctx.emit(
                        ck_core::ipc::routes::EVT_USER_SETTINGS,
                        json!({ "general": { "is_start_at_login": s.general.is_start_at_login } }),
                    );
                }
                QxResponse::ok(id, json!(s))
            } else {
                QxResponse::err(id, ctx.tr("设置格式不正确"))
            }
        }

        routes::HOTKEY_RECORDING_START => {
            let mut st = ctx.hook_state.lock();
            st.recording = true;
            st.recorded.clear();
            st.caps_down = false;
            st.caps_used = false;
            st.alias_vk = 0;
            drop(st);
            QxResponse::ok(id, json!({ "recording": true }))
        }

        routes::HOTKEY_RECORDING_STOP => {
            let mut st = ctx.hook_state.lock();
            st.recording = false;
            st.caps_down = false;
            st.caps_used = false;
            st.alias_vk = 0;
            let keys: Vec<String> = st.recorded.iter().map(|c| c.label()).collect();
            st.recorded.clear();
            drop(st);
            QxResponse::ok(id, json!({ "recording": false, "keys": keys.join(" ") }))
        }

        routes::LAYER_STACK => {
            let st = ctx.hook_state.lock();
            let stack = st.stack.clone();
            let cur = st.stack.last().cloned();
            drop(st);
            QxResponse::ok(id, json!({ "stack": stack, "current": cur }))
        }

        routes::KEY_SEQUENCE_STATUS => {
            let cands = ctx.last_candidates.read().clone();
            let matched = ctx.last_matched.read().clone();
            QxResponse::ok(
                id,
                json!({ "matched": matched, "candidates": cands, "outcome": "InFlight" }),
            )
        }

        routes::LAYER_PUSH => {
            let layer = data.get("layer").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if layer.is_empty() || ctx.config().layer(&layer).is_none() {
                return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer.as_str()]));
            }
            let action = ck_core::action::Action::LayerPush { layer };
            let _ = dispatch::execute(ctx, &action);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::LAYER_POP => {
            let _ = dispatch::execute(ctx, &ck_core::action::Action::LayerPop);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::SHOW_WINDOW => {
            let name = data
                .get("window")
                .and_then(|v| v.as_str())
                .unwrap_or("preferences")
                .to_string();
            ctx.show_window(&name);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::SHOW_TOAST => {
            let msg = data
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let duration = data
                .get("duration")
                .and_then(|v| v.as_u64())
                .unwrap_or(2400);
            ctx.toast_with_duration(msg, duration);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::TOGGLE_PAUSE => {
            let paused = !ctx.paused.load(std::sync::atomic::Ordering::Relaxed);
            ctx.paused.store(paused, std::sync::atomic::Ordering::Relaxed);
            if paused {
                crate::hook::reset_runtime(ctx);
            }
            // 托盘提示与菜单标签跟着暂停状态走
            crate::shell::refresh_tray_tip();
            // 让所有界面窗口（设置页 / HUD）同步按钮文案
            ctx.emit(routes::EVT_PAUSED, json!({ "paused": paused }));
            QxResponse::ok(id, json!({ "paused": paused }))
        }

        routes::CLIPBOARD_LIST => {
            let limit = data.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
            let items = ctx.store.lock().clipboard_list(limit);
            let mut out = Vec::with_capacity(items.len());
            for (i, e) in items.iter().enumerate() {
                // 前 24 条带缩略图 base64，避免一次传太多
                let thumb_b64 = if e.kind == "image" && i < 24 {
                    use base64::Engine as _;
                    e.thumb.as_ref().and_then(|p| {
                        std::fs::read(p)
                            .ok()
                            .map(|b| base64::engine::general_purpose::STANDARD.encode(b))
                    })
                } else {
                    None
                };
                out.push(json!({
                    "id": e.id,
                    "kind": e.kind,
                    "content": e.content,
                    "meta": e.meta,
                    "created_at": e.created_at,
                    "thumb_b64": thumb_b64,
                }));
            }
            QxResponse::ok(id, json!({ "items": out, "count": out.len() }))
        }

        routes::CLIPBOARD_PASTE => {
            let cid = data.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let plain = data.get("plain").and_then(|v| v.as_bool()).unwrap_or(false);
            let Some(entry) = ctx.store.lock().clipboard_get(cid) else {
                return QxResponse::err(id, ctx.tr("剪贴板记录不存在"));
            };
            let kind = entry.kind.clone();
            // 历史窗口点击：前端先 hide 再请求本路由。这里再把焦点还给打开窗口前的外部应用，
            // 否则 Shift+Insert 会被当前仍在焦点的 WebView 吃掉，而不是粘到用户原来的窗口。
            let prev = ctx.clipboard_return_hwnd.swap(0, Ordering::Relaxed);
            if prev != 0 && unsafe { win::IsWindow(prev) } != 0 {
                win::force_foreground(prev);
                std::thread::sleep(std::time::Duration::from_millis(180));
            }
            if let Err(e) = crate::clipboard::paste_history_entry(ctx, &entry, plain) {
                log::warn!("历史记录 #{cid} 粘贴失败: {e}");
                let detail = ctx.tr_known(&e);
                let msg = ctx.tr_format("粘贴历史记录失败：{}", &[detail.as_str()]);
                ctx.toast(msg.clone());
                return QxResponse::err(id, msg);
            }
            QxResponse::ok(id, json!({ "ok": true, "id": cid, "kind": kind }))
        }

        routes::CLIPBOARD_DELETE => {
            let cid = data.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            ctx.store.lock().clipboard_delete(cid);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::CLIPBOARD_CLEAR => {
            ctx.store.lock().clipboard_clear();
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::WINDOW_BINDINGS => {
            let map = ctx.bindings.read().clone();
            let mut out = serde_json::Map::new();
            for (k, b) in map {
                out.insert(
                    k,
                    json!({
                        "hwnd": b.hwnd,
                        "exe": b.exe,
                        "title": b.title,
                        "alive": unsafe { win::IsWindow(b.hwnd) } != 0
                    }),
                );
            }
            QxResponse::ok(id, Value::Object(out))
        }

        routes::COMMANDS => QxResponse::ok(id, json!({ "items": ctx.command_list() })),

        routes::SCHEMES => crate::schemes::handle_list(ctx, id),
        routes::SCHEMES_ACTIVE => crate::schemes::handle_set_active(ctx, id, &data),
        routes::SCHEMES_CREATE => crate::schemes::handle_create(ctx, id, &data),
        routes::SCHEMES_DELETE => crate::schemes::handle_delete(ctx, id, &data),
        routes::SCHEMES_OPEN_DIR => crate::schemes::handle_open_dir(ctx, id),

        routes::APP_RULES_ADD => crate::features::app_rules_add(ctx, id, &data),
        routes::APP_RULES_REMOVE => crate::features::app_rules_remove(ctx, id, &data),
        routes::APP_INFO => QxResponse::ok(
            id,
            json!({
                "name": ck_core::APP_NAME,
                "version": ck_core::APP_VERSION,
                "engine": "Rust + Win32 (WH_KEYBOARD_LL / SendInput)",
                "ui": ctx.tr("Tauri 2 + WebView2（Bulma/Buefy 样式）"),
                "ipc": ctx.tr("axum WebSocket · /qxe 命令 /qxb 窗口 /qxf 事件"),
                "note": ctx.tr("CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板。"),
                "uptime_secs": ctx.started_at.elapsed().as_secs(),
            }),
        ),

        routes::DEBUG_LOG => {
            let path = ctx.log_dir.join("quickcaps.log");
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let tail: String = text
                .lines()
                .rev()
                .take(120)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            QxResponse::ok(id, json!({ "path": path, "log": tail }))
        }

        // `/qxe/debug/socket-sessions`：界面「请求日志 / 控制台」页用它看有几路连接
        routes::DEBUG_SOCKET_SESSIONS => {
            let sessions = ctx.sessions_snapshot();
            QxResponse::ok(
                id,
                json!({
                    "count": sessions.len(),
                    "port": ctx.port.load(std::sync::atomic::Ordering::Relaxed),
                    "uptime_secs": ctx.started_at.elapsed().as_secs(),
                    "sessions": sessions,
                }),
            )
        }

        // 最近请求流水（UI 调试页轮询）
        routes::DEBUG_IPC_LOG => {
            let limit = data
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(120)
                .min(300) as usize;
            QxResponse::ok(
                id,
                json!({
                    "items": ctx.ipc_log_snapshot(limit),
                    "uptime_secs": ctx.started_at.elapsed().as_secs(),
                }),
            )
        }

        routes::DEBUG_IPC_LOG_CLEAR => {
            ctx.ipc_log.lock().clear();
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::RUN_ACTION => {
            let layer = data.get("layer").and_then(|v| v.as_str()).unwrap_or("");
            let keys = data.get("keys").and_then(|v| v.as_str()).unwrap_or("");
            let cfg = ctx.config();
            let Some(l) = cfg.layer(layer) else {
                return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer]));
            };
            let Some(item) = l.find(keys) else {
                return QxResponse::err(
                    id,
                    ctx.tr_format("层 {} 里没有键位 {}", &[layer, keys]),
                );
            };
            let binding = item.binding.clone();
            match binding {
                ck_core::binding::Binding::Action { action } => {
                    if let Err(e) = dispatch::execute(ctx, &action) {
                        return QxResponse::err(id, ctx.tr_known(e));
                    }
                }
                other => {
                    // 时序类绑定在命令面板里执行“轻按”那一路
                    match other {
                        ck_core::binding::Binding::TapHold { tap, .. } => {
                            let _ = dispatch::execute(ctx, &tap);
                        }
                        ck_core::binding::Binding::LongPress { short, .. } => {
                            let _ = dispatch::execute(ctx, &short);
                        }
                        ck_core::binding::Binding::ModTap { tap, .. } => {
                            let _ = dispatch::execute(ctx, &tap);
                        }
                        ck_core::binding::Binding::Complex { double_tap, .. } => {
                            let _ = dispatch::execute(ctx, &double_tap);
                        }
                        ck_core::binding::Binding::Directive { .. } => {}
                        ck_core::binding::Binding::Action { action } => {
                            let _ = dispatch::execute(ctx, &action);
                        }
                    }
                }
            }
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::APP_RULES => {
            let cfg = ctx.config();
            let mut layers = Vec::new();
            for l in &cfg.layers {
                let apps = l.activation.apps.clone();
                let when_items: Vec<serde_json::Value> = l
                    .bindings
                    .iter()
                    .filter(|b| b.when.as_ref().map(|w| !w.apps.is_empty()).unwrap_or(false))
                    .map(|b| {
                        json!({
                            "keys": b.keys,
                            "apps": b.when.as_ref().map(|w| w.apps.clone()).unwrap_or_default(),
                            "label": b.label(),
                        })
                    })
                    .collect();
                if !apps.is_empty() || !when_items.is_empty() {
                    layers.push(json!({
                        "name": l.name,
                        "auto_apps": apps,
                        "when_items": when_items
                    }));
                }
            }
            QxResponse::ok(id, json!({ "layers": layers }))
        }

        routes::QUIT => {
            crate::shell::exit_engine(ctx);
            QxResponse::ok(id, json!({ "ok": true }))
        }

        // ── /qxb 窗口控制 ──────────────────
        routes::WINDOW_CLOSE => {
            let w = data.get("window").and_then(|v| v.as_str()).unwrap_or("preferences");
            ctx.window_action(w, "close");
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::WINDOW_ACTIVATE => {
            let w = data.get("window").and_then(|v| v.as_str()).unwrap_or("preferences");
            ctx.show_window(w);
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::WINDOW_TOGGLE => {
            let w = data.get("window").and_then(|v| v.as_str()).unwrap_or("preferences");
            ctx.toggle_window(w);
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::WINDOW_MINIMIZE => {
            let w = data.get("window").and_then(|v| v.as_str()).unwrap_or("preferences");
            ctx.window_action(w, "hide");
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::HEALTH_CHECK => QxResponse::ok(
            id,
            json!({
                "ok": true,
                "app": ck_core::APP_NAME,
                "version": ck_core::APP_VERSION,
                "port": ctx.port.load(Ordering::Relaxed),
            }),
        ),
        routes::ENVIRONMENT_QXB => QxResponse::ok(
            id,
            json!({
                "app": ck_core::APP_NAME,
                "version": ck_core::APP_VERSION,
                // Environment 字段
                "host_app_version": ck_core::APP_VERSION,
                "host_app_build_number": "7000",
                "log_level": std::env::var("LOG_LEVEL").unwrap_or_else(|_| "info".into()),
                "log_dir": ctx.log_dir.to_string_lossy(),
                "app_data_dir": ctx.data_dir.to_string_lossy(),
                "data_dir": ctx.data_dir,
                "paused": ctx.paused.load(Ordering::Relaxed),
                "locale": ctx.locale(),
            }),
        ),
        routes::EXIT => {
            crate::shell::exit_engine(ctx);
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::TOAST_SHOW => {
            let msg = data.get("message").and_then(|v| v.as_str()).unwrap_or("");
            let duration = data
                .get("duration")
                .or_else(|| data.get("duration_ms"))
                .and_then(|v| v.as_u64())
                .unwrap_or(2400);
            ctx.toast_with_duration(msg, duration);
            QxResponse::ok(id, json!({ "ok": true }))
        }
        routes::TOAST_HIDE => {
            if !crate::toast::hide() {
                ctx.window_action("toast", "hide");
            }
            QxResponse::ok(id, json!({ "ok": true }))
        }

        routes::CONFIG_PATH => {
            QxResponse::ok(id, json!({ "path": ctx.config_path, "active": true }))
        }
        // /qxe/user-settings/* 的细粒度设置路由，落到真实 settings 读写。
        routes::SETTING_START_AT_LOGIN => {
            let enabled = data
                .get("enabled")
                .or_else(|| data.get("is_start_at_login").or_else(|| data.get("value")))
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| ctx.settings.read().general.is_start_at_login);
            let ok = crate::shell::apply_start_at_login(enabled);
            if ok {
                ctx.settings.write().general.is_start_at_login = enabled;
                ctx.save_settings();
            }
            let actual = ctx.settings.read().general.is_start_at_login;
            ctx.emit(
                ck_core::ipc::routes::EVT_USER_SETTINGS,
                json!({ "general": { "is_start_at_login": actual }, "ok": ok }),
            );
            QxResponse::ok(id, json!({ "ok": ok, "is_start_at_login": actual }))
        }
        routes::HOTKEY_ACTIVE_SCHEME => {
            let name = data
                .get("name")
                .or_else(|| data.get("scheme"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let mut s = ctx.settings.read().clone();
            if let Some(n) = name {
                s.hotkey.active_key_scheme_names = vec![n];
            }
            let result = s.hotkey.active_key_scheme_names.clone();
            *ctx.settings.write() = s;
            ctx.save_settings();
            QxResponse::ok(id, json!({ "ok": true, "active": result }))
        }
        routes::HOTKEY_SET_CUSTOM_SCHEME | routes::HOTKEY_APPEND_CUSTOM_SCHEME => {
            let name = data
                .get("name")
                .or_else(|| data.get("scheme"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let replace = path == routes::HOTKEY_SET_CUSTOM_SCHEME;
            let mut s = ctx.settings.read().clone();
            if !name.is_empty() {
                if replace {
                    s.hotkey.custom_key_schemes = vec![name];
                } else if !s.hotkey.custom_key_schemes.contains(&name) {
                    s.hotkey.custom_key_schemes.push(name);
                }
            }
            let result = s.hotkey.custom_key_schemes.clone();
            *ctx.settings.write() = s;
            ctx.save_settings();
            QxResponse::ok(id, json!({ "ok": true, "custom": result }))
        }
        routes::HOTKEY_REMOVE_CUSTOM_SCHEME => {
            let name = data
                .get("name")
                .or_else(|| data.get("scheme"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut s = ctx.settings.read().clone();
            s.hotkey.custom_key_schemes.retain(|n| n != name);
            let result = s.hotkey.custom_key_schemes.clone();
            *ctx.settings.write() = s;
            ctx.save_settings();
            QxResponse::ok(id, json!({ "ok": true, "custom": result }))
        }

        other => QxResponse::not_found(id, other),
    }
}

fn merge_json(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                merge_json(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p.clone(),
    }
}
