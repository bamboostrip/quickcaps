//! 全局上下文：配置、编译后的键位索引（含别名修饰键 / which-key 候选）、事件总线
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use ck_core::action::Action;
use ck_core::binding::{Binding, Directive};
use ck_core::config::{KeymapConfig, LayerActivationType};
use ck_core::ipc::{routes, Event};
use ck_core::keys::{Chord, MOD_ALIAS};
use ck_core::settings::UserSettings;
use parking_lot::{Mutex, RwLock};
use serde_json::json;
use tokio::sync::broadcast;

use crate::store::Store;
use crate::sysclip::ClipboardSnapshot;
use crate::win;

/// which-key 的一个候选
#[derive(Debug, Clone, serde::Serialize)]
pub struct Candidate {
    pub keys: String,
    pub label: String,
    pub is_prefix: bool,
    /// 该候选还需要按下的下一段
    pub next: String,
}

/// 有待判定的按键（tap_hold / long_press / mod_tap / complex）
pub struct Pending {
    pub vk: u16,
    pub at: u64,
    pub binding: Binding,
    pub layer: String,
    /// 已经触发过（长按/按住那一路），避免 keyup 再触发一次
    pub fired: bool,
    /// mod_tap 已经发送了原键按下
    pub key_down: bool,
}

#[derive(Default)]
pub struct HookState {
    pub caps_down: bool,
    pub caps_down_at: u64,
    pub caps_used: bool,
    /// 当前按住的别名修饰键物理 VK（caps 默认是 0x14）
    pub alias_vk: u16,
    /// keyboard lock：处理中置位，超时强制解锁
    pub kb_locked: bool,
    pub kb_locked_at: u64,
    /// 支持多键重叠判定，按物理 VK 分别挂起
    pub pending: HashMap<u16, Pending>,
    pub seq: Vec<Chord>,
    pub seq_at: u64,
    pub stack: Vec<String>,
    pub recording: bool,
    pub recorded: Vec<Chord>,
    /// 双击判定：(vk, 上一次轻按时间)
    pub last_tap: Option<(u16, u64)>,
    /// which-key 是否正在显示
    pub which_key: bool,
    /// 本次按住别名修饰键期间，速查表是否由「按住」类绑定打开（而不是轻按/直接动作）。
    /// 只有这种打开方式才在松开别名键时自动收起；直接 `show_cheat_sheet` 保持打开。
    pub cheat_sheet_hold: bool,
    /// 已被我们吞掉 key-down 的物理键 → 按下时刻。
    /// key-up 必须与 key-down 对称处理，否则会留下“卡住的键”（系统里一直按住）。
    pub swallowed: HashMap<u16, u64>,
}

/// 一个序列的键：(vk, mods)，mods 里可能带 MOD_ALIAS
pub type SeqKey = Vec<(u16, u8)>;
/// 每层：(seq, binding 下标)
pub type SeqIndex = Vec<(SeqKey, usize)>;

#[derive(Default)]
pub struct Compiled {
    /// 每层：(vk, mods) -> binding 下标（mods 里可能带 MOD_ALIAS）
    pub single: Vec<HashMap<(u16, u8), usize>>,
    /// 每层：序列 -> binding 下标
    pub seqs: Vec<SeqIndex>,
    /// 每层：首段 chord -> 序列下标（which-key 用）
    pub first_chord: Vec<HashMap<(u16, u8), Vec<usize>>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BoundWindow {
    pub hwnd: isize,
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub title: String,
}

/// IPC 调试用：一次请求的流水（`/qxe/debug/*` + UI 的 request-logs 页面）
#[derive(Debug, Clone, serde::Serialize)]
pub struct IpcLogEntry {
    /// 相对引擎启动的毫秒数
    pub at_ms: u64,
    pub path: String,
    pub status: String,
    pub ms: u64,
    /// ws | http | ui（ui 由界面进程自己记录）
    pub transport: String,
    /// 请求/响应摘要（截断到 300 字符）
    pub detail: String,
}

/// 一条 WebSocket 会话（`/qxe/debug/socket-sessions`）
#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionInfo {
    pub id: u64,
    pub transport: String,
    pub since_secs: u64,
    pub origin: String,
    pub requests: u64,
}

pub struct Ctx {
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub log_dir: PathBuf,
    pub db_path: PathBuf,
    pub store: Mutex<Store>,
    pub cfg: RwLock<Arc<KeymapConfig>>,
    pub compiled: RwLock<Compiled>,
    pub settings: RwLock<UserSettings>,
    pub events: broadcast::Sender<Event>,
    pub paused: AtomicBool,
    /// 剪贴板事务锁：串行化所有系统剪贴板读写、内部动作和监听采集。
    pub clipboard_op: Mutex<()>,
    /// 最近一个外部前台窗口，以及打开历史窗口时解析出的返回目标。
    pub last_external_hwnd: AtomicIsize,
    pub clipboard_return_hwnd: AtomicIsize,
    /// 最近一次已经由事务或普通采集处理过的系统剪贴板序列号。
    pub clipboard_handled_seq: Mutex<Option<u32>>,
    pub port: AtomicU32,
    pub token: String,
    pub hook_state: Mutex<HookState>,
    pub ui_child: Mutex<Option<Child>>,
    /// 窗口槽位（`slot`）
    pub bindings: RwLock<HashMap<String, BoundWindow>>,
    /// 剪贴板槽位（`slot`）：进程内保存完整多格式快照，兼容旧版文本槽位。
    pub clip_slots: RwLock<HashMap<String, ClipboardSnapshot>>,
    pub launch_pending: Mutex<Option<(String, u64)>>,
    /// 最近一次 which-key 候选（供窗口打开后补取，避免事件早于窗口创建）
    pub last_candidates: RwLock<Vec<Candidate>>,
    pub last_matched: RwLock<Vec<String>>,
    pub started_at: std::time::Instant,
    pub exit: AtomicBool,
    /// IPC 调试：最近 300 条请求流水（`/qxe/debug/ipc-log`）
    pub ipc_log: Mutex<std::collections::VecDeque<IpcLogEntry>>,
    /// IPC 调试：当前存活的 WebSocket 会话（`/qxe/debug/socket-sessions`）
    pub sessions: Mutex<Vec<SessionInfo>>,
}

impl Ctx {
    pub fn init() -> Result<Arc<Self>> {
        let appdata = std::env::var("APPDATA").context("没有 APPDATA 环境变量")?;
        let data_dir = PathBuf::from(appdata).join(ck_core::APP_DATA_DIR_NAME);
        std::fs::create_dir_all(&data_dir).ok();
        let log_dir = data_dir.join("logs");
        let db_path = data_dir.join(ck_core::DB_FILE);
        let config_path = data_dir.join(ck_core::KEYMAP_FILE);

        let store = Store::open(&db_path).context("打开 sqlite 失败")?;

        if !config_path.exists() {
            std::fs::write(&config_path, ck_core::config::DEFAULT_KEYMAP_JSONC).ok();
            log::info!("生成默认配置: {}", config_path.display());
        }

        crate::schemes::ensure_dirs_parts(&data_dir);
        // 剪贴板图片目录：清掉数据库里已不存在的孤儿文件（历史裁剪以前只删行不删文件）
        crate::clipboard::gc_images(&data_dir, &store);
        let (cfg, errors) = crate::schemes::load_merged_parts(&data_dir, &config_path, &store);
        for e in &errors {
            log::warn!("配置问题 [{}] {}", e.location, e.message);
        }

        let compiled = Compiled::build(&cfg);
        let (tx, _rx) = broadcast::channel(256);
        let (settings, _first_run) = load_settings_ex(&store);
        let token = random_token();

        let ctx = Arc::new(Ctx {
            data_dir: data_dir.clone(),
            config_path: config_path.clone(),
            log_dir,
            db_path,
            store: Mutex::new(store),
            cfg: RwLock::new(Arc::new(cfg)),
            compiled: RwLock::new(compiled),
            settings: RwLock::new(settings),
            events: tx,
            paused: AtomicBool::new(false),
            clipboard_op: Mutex::new(()),
            last_external_hwnd: AtomicIsize::new(0),
            clipboard_return_hwnd: AtomicIsize::new(0),
            clipboard_handled_seq: Mutex::new(None),
            port: AtomicU32::new(0),
            token,
            hook_state: Mutex::new(HookState::default()),
            ui_child: Mutex::new(None),
            bindings: RwLock::new(HashMap::new()),
            clip_slots: RwLock::new(HashMap::new()),
            launch_pending: Mutex::new(None),
            last_candidates: RwLock::new(Vec::new()),
            last_matched: RwLock::new(Vec::new()),
            started_at: std::time::Instant::now(),
            exit: AtomicBool::new(false),
            ipc_log: Mutex::new(std::collections::VecDeque::with_capacity(300)),
            sessions: Mutex::new(Vec::new()),
        });

        if let Some(raw) = ctx.store.lock().get_kv("window_bindings") {
            let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
            let mut map = HashMap::new();
            if let Some(obj) = v.as_object() {
                for (k, val) in obj {
                    if let Some(n) = val.as_i64() {
                        map.insert(
                            k.clone(),
                            BoundWindow { hwnd: n as isize, exe: String::new(), title: String::new() },
                        );
                    } else if let Ok(bw) = serde_json::from_value::<BoundWindow>(val.clone()) {
                        map.insert(k.clone(), bw);
                    }
                }
            }
            *ctx.bindings.write() = map;
        }
        if let Some(raw) = ctx.store.lock().get_kv("clip_slots") {
            if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw) {
                *ctx.clip_slots.write() = map
                    .into_iter()
                    .filter(|(_, text)| !text.is_empty())
                    .map(|(slot, text)| (slot, ClipboardSnapshot::from_text(&text)))
                    .collect();
            }
        }

        {
            let mut s = ctx.settings.write();
            s.meta.time_last_launch = Store::now() / 1000;
            s.meta.launched_times = s.meta.launched_times.saturating_add(1);
            if s.meta.time_first_launch == 0 {
                s.meta.time_first_launch = s.meta.time_last_launch;
            }
            persist_settings(&ctx, &s);
        }
        // 原生 toast 的配色跟应用主题走
        crate::toast::set_light(ctx.resolved_theme() == "light");

        Ok(ctx)
    }

    pub fn config(&self) -> Arc<KeymapConfig> {
        self.cfg.read().clone()
    }

    /// 当前界面语言：只返回 UI 持久化的两种规范值。
    pub fn locale(&self) -> &'static str {
        let locale = self.settings.read().general.locale.clone();
        ck_core::i18n::normalize(&locale)
    }

    /// 翻译用户可见文案；开发者日志不要走这里。
    pub fn tr(&self, source: impl AsRef<str>) -> String {
        ck_core::i18n::translate(self.locale(), source.as_ref())
    }

    /// 翻译整句模板；动态值原样填入，不参与子串替换。
    pub fn tr_format(&self, template: &str, values: &[&str]) -> String {
        ck_core::i18n::translate_format(self.locale(), template, values)
    }

    /// 翻译已经拼好的共享层错误串；只有整体命中已知句子/模板时才翻译。
    pub fn tr_known(&self, source: impl AsRef<str>) -> String {
        ck_core::i18n::translate_known(self.locale(), source.as_ref())
    }

    /// 配置解析错误来自 ck-core/config.rs，在引擎响应边界统一翻译。
    pub fn tr_config_errors(
        &self,
        errors: Vec<ck_core::config::ConfigError>,
    ) -> Vec<ck_core::config::ConfigError> {
        errors
            .into_iter()
            .map(|mut e| {
                e.message = self.tr_known(&e.message);
                if let Some(suggestion) = e.suggestion {
                    e.suggestion = Some(self.tr_known(suggestion));
                }
                e
            })
            .collect()
    }

    pub fn emit(&self, path: &str, data: serde_json::Value) {
        let _ = self.events.send(Event { path: path.to_string(), data });
    }

    pub fn toast(&self, message: impl Into<String>) {
        self.toast_with_duration(message, 2400);
    }

    /// `/qxb/toast/show` 参数含 message + duration。
    /// 优先走原生 toast 窗口，失败则回落 WebView 事件。
    pub fn toast_with_duration(&self, message: impl Into<String>, duration_ms: u64) {
        let msg = message.into();
        log::info!("TOAST show_by_rect: msg={msg}, duration={duration_ms}");
        if crate::toast::show(&msg, duration_ms) {
            return;
        }
        // 原生 toast 不可用时才回落 WebView —— 而且必须是 toast 窗口，
        // 不能顺手把 preferences 拉起来（见 window_action 的注释）。
        self.ensure_ui_with("toast");
        self.emit(
            routes::EVT_TOAST,
            json!({ "message": msg, "duration": duration_ms }),
        );
    }

    pub fn window_action(&self, window: &str, action: &str) {
        log::debug!("窗口动作: {window} -> {action}");
        // hide / close 只是「把已经存在的窗口收起来」，界面进程没在跑就没有任何事要做。
        // 以前这里无条件走 ensure_ui()，界面进程不在就会把 QuickCapsUI.exe 拉起来，
        // 而它启动时的窗口是 preferences：表现为只要松开 CapsLock（哪怕只是
        // Caps+Space 这种普通组合键）主窗口就自己弹出来，还抢走前台焦点。
        if matches!(action, "hide" | "close") {
            if !self.ui_running() {
                return;
            }
        } else {
            self.ensure_ui_with(window);
        }
        self.emit(
            routes::EVT_WINDOW_ACTION,
            json!({ "window": window, "action": action }),
        );
    }

    // ───────────── IPC 调试（request-logs / socket-sessions 的数据源） ─────────────

    /// 记一条请求流水；超过 300 条丢最旧的
    pub fn log_ipc(
        &self,
        path: &str,
        status: &str,
        ms: u64,
        transport: &str,
        detail: impl Into<String>,
    ) {
        let entry = IpcLogEntry {
            at_ms: self.started_at.elapsed().as_millis() as u64,
            path: path.to_string(),
            status: status.to_string(),
            ms,
            transport: transport.to_string(),
            detail: truncate_chars(&detail.into(), 300),
        };
        let mut buf = self.ipc_log.lock();
        if buf.len() >= 300 {
            buf.pop_front();
        }
        buf.push_back(entry);
    }

    pub fn ipc_log_snapshot(&self, limit: usize) -> Vec<IpcLogEntry> {
        let buf = self.ipc_log.lock();
        let skip = buf.len().saturating_sub(limit);
        buf.iter().skip(skip).cloned().collect()
    }

    pub fn session_open(&self, origin: &str, transport: &str) -> u64 {
        let mut list = self.sessions.lock();
        let id = list.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        list.push(SessionInfo {
            id,
            transport: transport.to_string(),
            since_secs: self.started_at.elapsed().as_secs(),
            origin: if origin.is_empty() { "tauri://localhost".into() } else { origin.to_string() },
            requests: 0,
        });
        id
    }

    pub fn session_touch(&self, id: u64) {
        if let Some(s) = self.sessions.lock().iter_mut().find(|s| s.id == id) {
            s.requests += 1;
        }
    }

    pub fn session_close(&self, id: u64) {
        self.sessions.lock().retain(|s| s.id != id);
    }

    pub fn sessions_snapshot(&self) -> Vec<SessionInfo> {
        let now = self.started_at.elapsed().as_secs();
        self.sessions
            .lock()
            .iter()
            .map(|s| SessionInfo { since_secs: now.saturating_sub(s.since_secs), ..s.clone() })
            .collect()
    }

    pub fn reload_config(&self) -> bool {
        if std::fs::read_to_string(&self.config_path)
            .map(|t| t.trim().is_empty())
            .unwrap_or(true)
        {
            log::debug!("配置文件为空（可能正在保存），忽略本次重载");
            return false;
        }
        let (cfg, errors) = crate::schemes::load_merged(self);
        let ok = errors.is_empty();
        // 日志保持原始中文：开发排查时不能被 UI locale 改写。
        if !ok {
            for e in &errors {
                log::warn!("配置错误 [{}] {}", e.location, e.message);
            }
        }
        let errors = self.tr_config_errors(errors);
        if ok {
            // last_good_user_keymap：保留上一份可用配置用于坏配置回滚
            let snapshot = cfg.to_json();
            let mut good = cfg.clone();
            good.last_good_user_keymap = Some(snapshot);
            let compiled = Compiled::build(&good);
            *self.cfg.write() = Arc::new(good.clone());
            *self.compiled.write() = compiled;
            log::info!("配置已重载，层: {}，别名: {:?}", good.layers.len(), good.aliases());
            self.emit(routes::EVT_CONFIG_RELOADED, good.to_json());
        } else {
            // 坏配置不覆盖当前可用配置
            let effective = self.config().to_json();
            self.emit(
                routes::EVT_CONFIG_ERROR,
                json!({ "errors": errors, "effective_config": effective }),
            );
            self.emit(
                routes::EVT_CONFIG_WARNING,
                json!({ "message": self.tr("配置错误，继续使用上一份可用配置") }),
            );
        }
        ok
    }

    pub fn layer_names(&self, exe: &str) -> Vec<String> {
        let cfg = self.config();
        let mut out: Vec<String> = Vec::new();
        for layer in &cfg.layers {
            if !layer.enabled {
                continue;
            }
            if layer.activation.kind == LayerActivationType::AutoApp {
                let hit = layer
                    .activation
                    .apps
                    .iter()
                    .any(|a| exe.contains(a.as_str()));
                if hit {
                    out.push(layer.name.clone());
                }
            }
        }
        let st = self.hook_state.lock();
        for name in st.stack.iter().rev() {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        drop(st);
        if let Some(base) = cfg.layers.iter().find(|l| l.activation.kind == LayerActivationType::Base) {
            if base.enabled && !out.contains(&base.name) {
                out.push(base.name.clone());
            }
        }
        out
    }

    fn layer_index(&self, cfg: &KeymapConfig, name: &str) -> Option<usize> {
        cfg.layers.iter().position(|l| l.name == name || l.id == name)
    }

    /// 单键查表。`alias_active` 表示别名修饰键（caps）正被按住。
    pub fn lookup(
        &self,
        layer_names: &[String],
        vk: u16,
        mods: u8,
        alias_active: bool,
        exe: &str,
    ) -> Option<(String, Binding)> {
        let cfg = self.config();
        let compiled = self.compiled.read();
        let want = if alias_active { mods | MOD_ALIAS } else { mods };
        for name in layer_names {
            let Some(li) = self.layer_index(&cfg, name) else {
                continue;
            };
            let Some(map) = compiled.single.get(li) else {
                continue;
            };
            let Some(idx) = map.get(&(vk, want)).or_else(|| map.get(&(vk, mods))).copied() else {
                continue;
            };
            let Some(entry) = cfg.layers[li].bindings.get(idx) else {
                continue;
            };
            // when 子句：apps 只决定 when.action 是否覆盖，不决定整条绑定是否存在。
            // 不匹配时保留顶层默认动作（showcase 模板就是这个语义）。
            if let Some(w) = &entry.when {
                if w.apps.is_empty() && w.action.is_none() {
                    continue;
                }
            }
            return Some((name.clone(), self.effective_binding(entry, exe)));
        }
        None
    }

    /// when 子句里带 action 时覆盖原动作
    fn effective_binding(
        &self,
        entry: &ck_core::config::BindingEntry,
        exe: &str,
    ) -> Binding {
        if let Some(w) = &entry.when {
            if let Some(a) = &w.action {
                let matched = w.apps.is_empty() || w.apps.iter().any(|x| exe.contains(x.as_str()));
                if matched {
                    return Binding::Action { action: a.clone() };
                }
            }
        }
        entry.binding.clone()
    }

    /// 序列完整匹配
    pub fn match_sequence(
        &self,
        layer_names: &[String],
        buffer: &[Chord],
        exe: &str,
    ) -> Option<(String, Binding, String)> {
        let key: Vec<(u16, u8)> = buffer.iter().map(|c| (c.vk, c.mods)).collect();
        let cfg = self.config();
        let compiled = self.compiled.read();
        for name in layer_names {
            let Some(li) = self.layer_index(&cfg, name) else {
                continue;
            };
            if let Some(list) = compiled.seqs.get(li) {
                for (seq, idx) in list {
                    if seq == &key {
                        let entry = cfg.layers[li].bindings.get(*idx)?;
                        return Some((
                            name.clone(),
                            self.effective_binding(entry, exe),
                            entry.label(),
                        ));
                    }
                }
            }
        }
        None
    }

    /// which-key 候选：以 buffer 为前缀的序列
    pub fn candidates(&self, layer_names: &[String], buffer: &[Chord], exe: &str) -> Vec<Candidate> {
        let _ = exe;
        let key: Vec<(u16, u8)> = buffer.iter().map(|c| (c.vk, c.mods)).collect();
        let cfg = self.config();
        let compiled = self.compiled.read();
        let mut out: Vec<Candidate> = Vec::new();
        for name in layer_names {
            let Some(li) = self.layer_index(&cfg, name) else {
                continue;
            };
            if let Some(map) = compiled.first_chord.get(li) {
                let Some(first) = key.first() else { continue };
                let Some(indices) = map.get(first) else { continue };
                for idx in indices {
                    let Some(entry) = cfg.layers[li].bindings.get(*idx) else {
                        continue;
                    };
                    let seq: Vec<(u16, u8)> = entry.chords.iter().map(|c| (c.vk, c.mods)).collect();
                    if seq.len() < key.len() || seq[..key.len()] != key[..] {
                        continue;
                    }
                    // when.apps 只控制 when.action 覆盖（见 effective_binding），
                    // 不匹配时序列本身仍然有效。
                    let next = entry
                        .chords
                        .get(key.len())
                        .map(|c| c.label())
                        .unwrap_or_default();
                    out.push(Candidate {
                        keys: entry.keys.clone(),
                        label: entry.label(),
                        // 按下这个键之后还需要继续按 → 它是指向更深层的"前缀"\
                        is_prefix: seq.len() > key.len() + 1,
                        next,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.next.cmp(&b.next));
        out.dedup_by(|a, b| a.keys == b.keys);
        out
    }

    pub fn start_which_key(&self, candidates: Vec<Candidate>, buffer: &[Chord]) {
        *self.last_candidates.write() = candidates.clone();
        *self.last_matched.write() = buffer.iter().map(|c| c.label()).collect();
        {
            let mut st = self.hook_state.lock();
            st.which_key = true;
        }
        self.ensure_ui_with("which-key");
        self.emit(
            routes::EVT_WINDOW_ACTION,
            json!({ "window": "which-key", "action": "show" }),
        );
        self.emit(
            routes::EVT_KEY_SEQUENCE,
            json!({
                "matched": buffer.iter().map(|c| c.label()).collect::<Vec<_>>(),
                "candidates": candidates,
                "outcome": "InFlight",
                "timeout_active": true
            }),
        );
    }

    pub fn hide_which_key(&self) {
        let mut st = self.hook_state.lock();
        if !st.which_key {
            return;
        }
        st.which_key = false;
        self.last_candidates.write().clear();
        self.last_matched.write().clear();
        drop(st);
        self.emit(
            routes::EVT_WINDOW_ACTION,
            json!({ "window": "which-key", "action": "hide" }),
        );
        self.emit(
            routes::EVT_KEY_SEQUENCE,
            json!({ "matched": [], "candidates": [], "outcome": "Completed", "timeout_active": false }),
        );
    }

    pub fn layer_on_miss(&self, name: &str) -> Directive {
        self.config()
            .layer(name)
            .map(|l| l.on_miss)
            .unwrap_or(Directive::PassToOs)
    }

    #[allow(dead_code)] // IPC 调试页可能读取；当前由 handle() 直接发 tap
    pub fn alias_tap_action(&self) -> Option<Action> {
        self.config()
            .custom_modifiers
            .values()
            .next()
            .and_then(|m| m.tap.clone())
    }

    /// 保存完整多格式快照到内部槽位。SQLite 只继续持久化文本投影，用于升级兼容；
    /// 二进制快照（图片、HTML、RTF、文件列表等）只留在进程内，不把临时系统句柄落盘。
    pub fn save_clip_snapshot(&self, slot: &str, snapshot: ClipboardSnapshot) {
        self.clip_slots.write().insert(slot.to_string(), snapshot);
        // 只持久化文本槽位；这样旧版本或重启后仍能读到至少文本内容。
        let persisted: HashMap<String, String> = self
            .clip_slots
            .read()
            .iter()
            .filter_map(|(k, v)| v.unicode_text().filter(|t| !t.is_empty()).map(|t| (k.clone(), t)))
            .collect();
        if let Ok(s) = serde_json::to_string(&persisted) {
            self.store.lock().set_kv("clip_slots", &s);
        }
    }

    pub fn read_clip_slot(&self, slot: &str) -> Option<ClipboardSnapshot> {
        self.clip_slots.read().get(slot).cloned()
    }

    fn is_own_window_pid(pid: u32) -> bool {
        pid == std::process::id() || win::process_exe_name(pid) == "quickcapsui.exe"
    }

    /// 鼠标点托盘菜单时前台会切到 QuickCaps 自己的隐藏窗口；持续记住最后一个外部前台窗口，
    /// 这样经托盘打开历史页时仍能把粘贴焦点还给用户之前的应用。
    pub fn note_foreground_window(&self, hwnd: isize) {
        if hwnd != 0 && !Self::is_own_window_pid(win::window_pid(hwnd)) {
            self.last_external_hwnd.store(hwnd, Ordering::Relaxed);
        }
    }

    fn remember_clipboard_return_window(&self) {
        let fg = unsafe { win::GetForegroundWindow() };
        if fg != 0 && !Self::is_own_window_pid(win::window_pid(fg)) {
            self.last_external_hwnd.store(fg, Ordering::Relaxed);
            self.clipboard_return_hwnd.store(fg, Ordering::Relaxed);
            return;
        }
        // 当前已经是我们自己的窗口（托盘/偏好设置）时，回退到最近一个仍有效的外部窗口。
        let last = self.last_external_hwnd.load(Ordering::Relaxed);
        let valid = last != 0
            && unsafe { win::IsWindow(last) } != 0
            && !Self::is_own_window_pid(win::window_pid(last));
        self.clipboard_return_hwnd.store(if valid { last } else { 0 }, Ordering::Relaxed);
    }

    pub fn show_window(&self, window: &str) {
        if window == "clipboard" {
            // 每次打开都无条件重置，绝不沿用上一次未消费的旧目标。
            self.remember_clipboard_return_window();
        }
        self.ensure_ui_with(window);
        self.emit(routes::EVT_SHOW_WINDOW, json!({ "window": window }));
    }

    /// 快捷面板的「显示/收起」：与 [`Self::show_window`] 不同，动作字符串是 `toggle`，
    /// 由界面按「可见且前台 → 隐藏，可见不在前台 → 置前，未显示 → 显示」解析；
    /// 四个面板在界面侧互斥，打开一个会收起其它三个。
    pub fn toggle_window(&self, window: &str) {
        // 界面进程还没起来：走显式 show（启动窗口由 CK_WINDOW 指定），不依赖 toggle 事件及时送达。
        if !self.ui_running() {
            self.show_window(window);
            return;
        }
        if window == "clipboard" {
            // 剪贴板每次尝试打开都重置返回目标，不沿用上一次未消费的旧目标。
            self.remember_clipboard_return_window();
        }
        self.emit(
            routes::EVT_WINDOW_ACTION,
            json!({ "window": window, "action": "toggle" }),
        );
    }

    /// 界面进程是否还活着。顺手把已经退出的子进程句柄清掉，
    /// 这样调用方拿到的是「现在真的有一个 UI 在跑」的答案。
    pub fn ui_running(&self) -> bool {
        let mut slot = self.ui_child.lock();
        match slot.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(None) => true,
                _ => {
                    *slot = None;
                    false
                }
            },
            None => false,
        }
    }

    /// 需要界面进程时才拉起它。`window` 会作为界面进程的启动窗口（CK_WINDOW）：
    /// 只有明确要「打开某个窗口」的调用方才应该走到这里，
    /// 纯背景动作（隐藏窗口 / 原生 toast 已被替代）一律不要碰这个函数。
    pub fn ensure_ui_with(&self, window: &str) {
        // 并发保护：多个线程同时要求界面时只会拉起一个进程
        static SPAWN_LOCK: Mutex<()> = Mutex::new(());
        let _guard = SPAWN_LOCK.lock();

        // 界面进程还活着就直接复用（它自己会在最后一个窗口关闭时退出，
        // try_wait 能看出来，退出后就重新拉一个）
        if self.ui_running() {
            return;
        }
        let Some(exe) = ui_exe_path() else {
            log::warn!("找不到 QuickCapsUI.exe（可用环境变量 CK_UI_PATH 指定）");
            return;
        };
        let mut cmd = std::process::Command::new(&exe);
        // CREATE_NO_WINDOW：即使界面程序是控制台子系统，也不要弹黑框
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.env(ck_core::ipc::env_keys::SOCKET_PORT, self.port.load(Ordering::Relaxed).to_string())
            .env(ck_core::ipc::env_keys::SOCKET_TOKEN, &self.token)
            .env(
                ck_core::ipc::env_keys::APP_DATA_DIR_NAME,
                self.data_dir.to_string_lossy().to_string(),
            )
            .env(ck_core::ipc::env_keys::HOST_APP_VERSION, ck_core::APP_VERSION)
            .env(ck_core::ipc::env_keys::LOCALE, self.locale())
            .env("CK_LOCALE", self.locale())
            .env(ck_core::ipc::env_keys::LOG_LEVEL, "info")
            .env("CK_WINDOW", window)
            .env("CK_THEME", self.resolved_theme());
        match cmd.spawn() {
            Ok(child) => {
                log::info!("已启动界面进程 pid={}", child.id());
                *self.ui_child.lock() = Some(child);
            }
            Err(e) => log::error!("启动界面失败: {e}"),
        }
    }

    /// 解析当前主题：system 时读 Windows 的 AppsUseLightTheme
    pub fn resolved_theme(&self) -> &'static str {
        let pref = self.settings.read().general.theme.clone();
        match pref.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => {
                // HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme
                match crate::win::read_hkcu_dword(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                    "AppsUseLightTheme",
                ) {
                    Some(1) => "light",
                    Some(_) => "dark",
                    None => "dark",
                }
            }
        }
    }

    pub fn persist_bindings(&self) {
        let map = self.bindings.read().clone();
        if let Ok(s) = serde_json::to_string(&map) {
            self.store.lock().set_kv("window_bindings", &s);
        }
        let view: serde_json::Map<String, serde_json::Value> = map
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    json!({
                        "hwnd": v.hwnd,
                        "exe": v.exe,
                        "title": v.title,
                        "alive": unsafe { crate::win::IsWindow(v.hwnd) } != 0
                    }),
                )
            })
            .collect();
        self.emit(routes::EVT_WINDOW_BINDINGS, json!(view));
    }

    pub fn save_settings(&self) {
        let s = self.settings.read().clone();
        persist_settings(self, &s);
    }

    /// 命令面板数据
    pub fn command_list(&self) -> Vec<serde_json::Value> {
        let cfg = self.config();
        let mut out = Vec::new();
        for layer in &cfg.layers {
            if !layer.enabled {
                continue;
            }
            for entry in &layer.bindings {
                out.push(json!({
                    "layer": layer.name,
                    "keys": entry.keys,
                    "action": entry.binding.to_short(),
                    "label": entry.label(),
                }));
            }
        }
        out
    }
}

/// 摘要截断（按字符数，避免中文被切坏）
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn persist_settings(ctx: &Ctx, s: &UserSettings) {
    if let Ok(raw) = serde_json::to_string(s) {
        ctx.store.lock().set_kv("user_settings", &raw);
    }
}

/// 首次运行（kv 里还没有 user_settings）：用安装器写的 Run 键初始化“开机自启”
fn load_settings_ex(store: &Store) -> (UserSettings, bool) {
    match store.get_kv("user_settings") {
        Some(raw) => (
            serde_json::from_str::<UserSettings>(&raw).unwrap_or_default(),
            false,
        ),
        None => {
            let mut s = UserSettings::default();
            let has_run = crate::shell::read_run_key();
            if has_run {
                s.general.is_start_at_login = true;
                log::info!("首次运行：检测到安装器已写入开机自启，同步到设置");
            }
            (s, true)
        }
    }
}

#[allow(dead_code)] // 旧入口，当前统一走 load_settings_ex
fn load_settings(store: &Store) -> UserSettings {
    store
        .get_kv("user_settings")
        .and_then(|raw| serde_json::from_str::<UserSettings>(&raw).ok())
        .unwrap_or_default()
}

/// keymap.jsonc.tmp → rename 的原子写，避免 watcher 读到半截文件
pub fn atomic_write_config(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("jsonc.tmp");
    std::fs::write(&tmp, content)?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    std::fs::rename(&tmp, path)
}

#[allow(dead_code)] // 由 schemes::load_merged_parts 取代
pub fn load_config_file(
    path: &std::path::Path,
) -> (KeymapConfig, Vec<ck_core::config::ConfigError>) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if text.trim().is_empty() {
        let outcome = KeymapConfig::parse(ck_core::config::DEFAULT_KEYMAP_JSONC);
        return (
            outcome.config.unwrap_or_else(|| KeymapConfig {
                schema: None,
                version: "1.0".into(),
                general: Default::default(),
                items: Vec::new(),
                last_good_user_keymap: None,
                custom_modifiers: Default::default(),
                vars: Default::default(),
                layers: Vec::new(),
            }),
            vec![ck_core::config::ConfigError {
                message: "配置文件为空，使用内置方案".into(),
                location: path.display().to_string(),
                code: Some("empty".into()),
                suggestion: None,
            }],
        );
    }
    let outcome = KeymapConfig::parse(&text);
    let cfg = outcome.config.unwrap_or_else(|| KeymapConfig {
        schema: None,
        version: "1.0".into(),
        general: Default::default(),
        items: Vec::new(),
        last_good_user_keymap: None,
        custom_modifiers: Default::default(),
        vars: Default::default(),
        layers: Vec::new(),
    });
    (cfg, outcome.errors)
}

impl Compiled {
    pub fn build(cfg: &KeymapConfig) -> Self {
        let aliases = cfg.aliases();
        let mut single = Vec::with_capacity(cfg.layers.len());
        let mut seqs = Vec::with_capacity(cfg.layers.len());
        let mut first_chord = Vec::with_capacity(cfg.layers.len());

        for layer in &cfg.layers {
            let mut map: HashMap<(u16, u8), usize> = HashMap::new();
            let mut seq_list: Vec<(Vec<(u16, u8)>, usize)> = Vec::new();
            let mut first: HashMap<(u16, u8), Vec<usize>> = HashMap::new();

            for (idx, entry) in layer.bindings.iter().enumerate() {
                // 键位已在解析阶段用 alias 上下文算好 chords
                let chords = &entry.chords;
                if chords.is_empty() {
                    continue;
                }
                if chords.len() == 1 {
                    let c = &chords[0];
                    if c.text.is_none() {
                        map.insert((c.vk, c.mods), idx);
                    }
                } else {
                    let key: Vec<(u16, u8)> = chords.iter().map(|c| (c.vk, c.mods)).collect();
                    first.entry(key[0]).or_default().push(idx);
                    seq_list.push((key, idx));
                }
                let _ = &aliases;
            }
            single.push(map);
            seqs.push(seq_list);
            first_chord.push(first);
        }

        Self { single, seqs, first_chord }
    }

    pub fn item_count(&self) -> usize {
        self.single.iter().map(|m| m.len()).sum::<usize>()
            + self.seqs.iter().map(|v| v.len()).sum::<usize>()
    }
}

fn random_token() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let bytes: [u8; 16] = rng.gen();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn ui_exe_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("CK_UI_PATH") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let cand = dir.join(ck_core::UI_EXE);
    if cand.exists() {
        return Some(cand);
    }
    for rel in ["target/debug/QuickCapsUI.exe", "../target/debug/QuickCapsUI.exe"] {
        let p = dir.join(rel);
        if p.exists() {
            return Some(p);
        }
    }
    None
}
