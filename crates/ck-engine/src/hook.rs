//! 全局键盘钩子 + 别名修饰键（caps→cx）+ which-key 键序列
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ck_core::action::Action;
use ck_core::binding::{Binding, Directive};
use ck_core::ipc::routes;
use ck_core::keys::{Chord, MOD_ALIAS};
use parking_lot::Mutex;
use serde_json::json;

use crate::state::{Ctx, HookState, Pending};
use crate::win;
use crate::MAGIC_EXTRA;

/// 钩子处理锁最多 2s。别名修饰键（CapsLock 等）的按住**没有最长时限**：
/// 只要没收到它的抬起就一直是修饰键，不能按时间强制复位（否则长按后 cx-s 会退回成普通 s）。
const KEYBOARD_LOCK_TIMEOUT_MS: u64 = 2000;

static HOOK_CTX: OnceLock<Arc<Ctx>> = OnceLock::new();
static HOOK_HANDLE: Mutex<isize> = Mutex::new(0);
static HOOK_THREAD_ID: Mutex<u32> = Mutex::new(0);

/// 钩子回调只做状态判断 + 入队；真正动作（SendInput / 剪贴板 / SQLite / 拉 UI）
/// 全部在独立线程执行：hook thread 只跑 InputEngine。
struct QueuedAction {
    ctx: Arc<Ctx>,
    action: Action,
    /// 由「按住」类绑定触发：面板 show 动作按「按住显示」处理，不 toggle。
    hold: bool,
}

static ACTION_TX: Mutex<Option<Sender<QueuedAction>>> = Mutex::new(None);

fn queue_action(ctx: &Arc<Ctx>, action: Action) {
    note_cheat_sheet_origin(ctx, &action, false);
    // 先 clone 出 Sender 再发送，不在锁里做 IPC/剪贴板相关的事。
    let tx = ACTION_TX.lock().clone();
    match tx {
        Some(tx) if tx.send(QueuedAction { ctx: ctx.clone(), action, hold: false }).is_ok() => {
            log::debug!("动作已入队");
        }
        Some(_) => log::error!("动作队列已关闭"),
        None => log::error!("动作队列未初始化，动作被丢弃"),
    }
}

/// 由「按住」类绑定（tap_hold / long_press / complex 的 hold 分支）触发动作。
fn queue_action_hold(ctx: &Arc<Ctx>, action: Action) {
    note_cheat_sheet_origin(ctx, &action, true);
    let tx = ACTION_TX.lock().clone();
    match tx {
        Some(tx) if tx.send(QueuedAction { ctx: ctx.clone(), action, hold: true }).is_ok() => {}
        Some(_) => log::error!("动作队列已关闭"),
        None => log::error!("动作队列未初始化，动作被丢弃"),
    }
}

/// 记下速查表这次是怎么打开的：按住类绑定 → true；直接动作 / 轻按 → false。
/// 松开别名修饰键时只有 true 才会自动收起（见 [`should_hide_cheat_sheet`]）。
fn note_cheat_sheet_origin(ctx: &Arc<Ctx>, action: &Action, hold: bool) {
    let mut st = ctx.hook_state.lock();
    set_cheat_sheet_origin(&mut st, action, hold);
}

fn set_cheat_sheet_origin(st: &mut HookState, action: &Action, hold: bool) {
    if matches!(action, Action::ShowCheatSheet) {
        st.cheat_sheet_hold = hold;
    }
}

/// 松开别名修饰键时是否自动收起速查表：只收起「按住」打开的，且用户开了随 CapsLock 收起、没开常驻。
fn should_hide_cheat_sheet(opened_by_hold: bool, close_on_caps_up: bool, pinned: bool) -> bool {
    opened_by_hold && close_on_caps_up && !pinned
}

fn now_ms() -> u64 {
    unsafe { win::GetTickCount64() }
}

/// 会话重置：清空钩子线程运行时状态。
fn clear_hook_runtime(st: &mut HookState, now: u64) {
    st.caps_down = false;
    st.caps_used = false;
    st.caps_down_at = 0;
    st.alias_vk = 0;
    st.kb_locked = false;
    st.kb_locked_at = 0;
    st.pending.clear();
    st.seq.clear();
    st.which_key = false;
    st.cheat_sheet_hold = false;
    st.swallowed.clear();
    let _ = now;
}

/// 键盘锁超时：强制解锁。
fn force_unlock(st: &mut HookState, now: u64) {
    log::warn!("Keyboard lock timeout detected, forcing unlock");
    // 兜底：把可能因为异常路径没抬起来的合成修饰键全部释放
    win::release_all_modifiers();
    clear_hook_runtime(st, now);
}

/// 键盘锁（处理中置位）是否超时。别名修饰键的按住不在此列：
/// 没有时长上限，只等真实 key-up；锁屏/恢复/钩子重挂走各自的状态清理路径。
fn lock_timed_out(kb_locked: bool, elapsed_ms: u64) -> bool {
    kb_locked && elapsed_ms > KEYBOARD_LOCK_TIMEOUT_MS
}

fn current_mods() -> u8 {
    let mut m = 0u8;
    if win::physical_modifier_down(0xA2)
        || win::physical_modifier_down(0xA3)
        || win::physical_modifier_down(0x11)
    {
        m |= ck_core::keys::MOD_CTRL;
    }
    if win::physical_modifier_down(0xA0)
        || win::physical_modifier_down(0xA1)
        || win::physical_modifier_down(0x10)
    {
        m |= ck_core::keys::MOD_SHIFT;
    }
    if win::physical_modifier_down(0xA4)
        || win::physical_modifier_down(0xA5)
        || win::physical_modifier_down(0x12)
    {
        m |= ck_core::keys::MOD_ALT;
    }
    if win::physical_modifier_down(0x5B) || win::physical_modifier_down(0x5C) {
        m |= ck_core::keys::MOD_WIN;
    }
    m
}

/// 暂停/恢复等会话级重置：清掉状态机残留，并补一次全量 key-up，
/// 避免合成修饰键（Alt/Ctrl/Shift）在暂停期间卡在系统输入状态里。
pub fn reset_runtime(ctx: &Arc<Ctx>) {
    clear_hook_runtime(&mut ctx.hook_state.lock(), now_ms());
    win::release_all_modifiers();
}

fn foreground_exe() -> String {
    let hwnd = unsafe { win::GetForegroundWindow() };
    let pid = win::window_pid(hwnd);
    win::process_exe_name(pid)
}

pub fn spawn(ctx: Arc<Ctx>) {
    let _ = HOOK_CTX.set(ctx.clone());

    // ── 动作工作线程 ────────────────────────────────
    // 绝不让 WH_KEYBOARD_LL 回调等待剪贴板 / 数据库 / 子进程。
    let (tx, rx) = mpsc::channel::<QueuedAction>();
    *ACTION_TX.lock() = Some(tx);
    let worker_ctx = ctx.clone();
    let built = std::thread::Builder::new()
        .name("QuickCapsActionWorker".into())
        .spawn(move || {
            log::info!("动作工作线程已就绪");
            while !worker_ctx.exit.load(Ordering::Relaxed) {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(item) => {
                        let id = item.action.id().to_string();
                        log::debug!("worker 收到动作: {id}");
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            if item.hold {
                                crate::dispatch::execute_hold(&item.ctx, &item.action)
                            } else {
                                crate::dispatch::execute(&item.ctx, &item.action)
                            }
                        }));
                        match result {
                            Ok(Ok(())) => log::debug!("动作已执行: {id}"),
                            Ok(Err(e)) => log::warn!("动作执行失败: {id}: {e}"),
                            Err(_) => log::error!("动作线程 panic: {id}"),
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            log::info!("动作工作线程退出");
        });
    if let Err(e) = built {
        log::error!("启动动作工作线程失败: {e}");
    }

    let hook_ctx = ctx.clone();
    std::thread::spawn(move || unsafe {
        *HOOK_THREAD_ID.lock() = win::GetCurrentThreadId();
        // [hook] reinstall：安装失败或消息循环退出后定时重试，不再直接放弃
        while !hook_ctx.exit.load(Ordering::Relaxed) {
            clear_hook_runtime(&mut hook_ctx.hook_state.lock(), now_ms());
            let hmod = win::GetModuleHandleW(std::ptr::null());
            if hmod == 0 {
                log::warn!("[hook] reinstall: GetModuleHandleW failed; retrying next tick");
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            let hook = win::SetWindowsHookExW(win::WH_KEYBOARD_LL, hook_proc, hmod, 0);
            if hook == 0 {
                log::warn!("[hook] reinstall: SetWindowsHookExW failed -> retrying shortly");
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            *HOOK_HANDLE.lock() = hook;
            log::info!("键盘钩子已安装 (WH_KEYBOARD_LL)");

            let mut msg: win::MSG = std::mem::zeroed();
            while win::GetMessageW(&mut msg, 0, 0, 0) > 0 {
                win::TranslateMessage(&msg);
                win::DispatchMessageW(&msg);
            }
            win::UnhookWindowsHookEx(hook);
            *HOOK_HANDLE.lock() = 0;
            clear_hook_runtime(&mut hook_ctx.hook_state.lock(), now_ms());
            log::warn!("[hook] hook lost, reinstalling shortly");
            std::thread::sleep(Duration::from_millis(300));
        }
        log::info!("键盘钩子线程退出");
    });

    let ctx2 = ctx.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(12));
        if ctx2.exit.load(Ordering::Relaxed) {
            break;
        }
        tick(&ctx2);
    });
}

/// 定时器：长按阈值 / 序列超时
pub fn tick(ctx: &Arc<Ctx>) {
    let now = now_ms();

    // engine timeout polling：只处理钩子回调卡住的锁超时；别名键长按绝不按时间复位。
    let mut forced_unlock = false;
    {
        let mut st = ctx.hook_state.lock();
        if lock_timed_out(st.kb_locked, now.saturating_sub(st.kb_locked_at)) {
            force_unlock(&mut st, now);
            forced_unlock = true;
        }
    }
    if forced_unlock {
        ctx.emit(routes::EVT_KEYSTROKE, json!({ "caps": false, "phase": "up" }));
        ctx.hide_which_key();
    }

    if ctx.paused.load(Ordering::Relaxed) {
        return;
    }
    // 记账表兜底清理：钩子丢过事件时（切窗口/锁屏），超过 5s 的记账作废，
    // 免得后面同键号的抬起被误吞
    {
        let mut st = ctx.hook_state.lock();
        if !st.swallowed.is_empty() {
            st.swallowed.retain(|_, t| now.saturating_sub(*t) < 5000);
        }
    }
    let mut fire: Vec<Action> = Vec::new();
    let mut send_keys: Vec<u16> = Vec::new();

    {
        let mut st = ctx.hook_state.lock();
        let vks: Vec<u16> = st.pending.keys().copied().collect();
        for vk in vks {
            if let Some(p) = st.pending.get_mut(&vk) {
                let elapsed = now.saturating_sub(p.at);
                match &p.binding {
                    Binding::LongPress { long, threshold_ms, .. } => {
                        if !p.fired && elapsed >= *threshold_ms as u64 {
                            fire.push(long.clone());
                            p.fired = true;
                        }
                    }
                    Binding::TapHold { hold, threshold_ms, .. } => {
                        if !p.fired && elapsed >= *threshold_ms as u64 {
                            fire.push(hold.clone());
                            p.fired = true;
                        }
                    }
                    Binding::ModTap { threshold_ms, .. } => {
                        if !p.key_down && elapsed >= *threshold_ms as u64 {
                            send_keys.push(p.vk);
                            p.key_down = true;
                            p.fired = true;
                        }
                    }
                    Binding::Complex { hold, threshold_ms, .. }
                        if !p.fired && elapsed >= *threshold_ms as u64 =>
                    {
                        fire.push(hold.clone());
                        p.fired = true;
                    }
                    _ => {}
                }
            }
        }
    }
    for vk in send_keys {
        win::send_vk(vk, true);
    }
    for a in fire {
        // tick 里触发的都是 tap_hold / long_press / complex 的「按住」分支。
        queue_action_hold(ctx, a);
    }

    // 序列超时
    let timeout = ctx.config().general.key_sequence_timeout_ms as u64;
    let timed_out = {
        let st = ctx.hook_state.lock();
        !st.seq.is_empty() && now.saturating_sub(st.seq_at) > timeout
    };
    if timed_out {
        log::debug!("键序列超时，清空缓冲");
        ctx.hook_state.lock().seq.clear();
        ctx.hide_which_key();
    }
}

unsafe extern "system" fn hook_proc(code: i32, w: usize, l: isize) -> isize {
    if code < 0 {
        return win::CallNextHookEx(0, code, w, l);
    }
    let kb = &*(l as *const win::KBDLLHOOKSTRUCT);
    if kb.dwExtraInfo == MAGIC_EXTRA {
        return win::CallNextHookEx(0, code, w, l);
    }
    let Some(ctx) = HOOK_CTX.get() else {
        return win::CallNextHookEx(0, code, w, l);
    };

    // keyboard lock：进入回调加锁，异常/超时强制解锁，避免状态机重入后卡死
    let now = now_ms();
    {
        let mut st = ctx.hook_state.lock();
        if st.kb_locked {
            if now.saturating_sub(st.kb_locked_at) > KEYBOARD_LOCK_TIMEOUT_MS {
                force_unlock(&mut st, now);
            } else {
                log::debug!("skip cause already locked");
                return win::CallNextHookEx(0, code, w, l);
            }
        }
        st.kb_locked = true;
        st.kb_locked_at = now;
    }

    let down = w == win::WM_KEYDOWN as usize || w == win::WM_SYSKEYDOWN as usize;
    let vk = kb.vkCode as u16;
    if is_modifier_vk(vk) {
        win::note_physical_modifier(vk, down);
        // 用户在别名修饰键按住时又按了 Alt/Shift/Ctrl：算作"已使用"，
        // 松开别名键时不要误触发轻按动作（toggle CapsLock）。
        if down {
            let mut st = ctx.hook_state.lock();
            if st.caps_down {
                st.caps_used = true;
            }
        }
    }
    log::debug!("key {} vk=0x{vk:02x}", if down { "down" } else { "up" });

    if ctx.hook_state.lock().recording {
        // 录制时 CapsLock（别名修饰键）要当成修饰键处理：吞掉它本身，
        // 后续键带上 MOD_ALIAS，这样录出来的是可直接写进 keymap 的 `cx-x`。
        if ctx.config().alias_for_vk(vk).is_some() {
            let mut st = ctx.hook_state.lock();
            st.caps_down = down;
            // 记录/刷新按下时刻（松开时按住的时长用于判定轻按）
            st.caps_down_at = if down { now_ms() } else { 0 };
            st.alias_vk = if down { vk } else { 0 };
            st.kb_locked = false;
            st.kb_locked_at = 0;
            return 1;
        }
        if down && !is_modifier_vk(vk) {
            let alias_active = ctx.hook_state.lock().caps_down;
            let mut mods = current_mods();
            if alias_active {
                mods |= MOD_ALIAS;
            }
            let mut st = ctx.hook_state.lock();
            st.recorded.push(Chord { mods, vk, text: None });
            let list: Vec<String> = st.recorded.iter().map(|c| c.label()).collect();
            drop(st);
            ctx.emit(
                routes::EVT_RECORDING,
                json!({ "keys": list.join(" "), "count": list.len() }),
            );
        }
        let mut st = ctx.hook_state.lock();
        st.kb_locked = false;
        st.kb_locked_at = 0;
        return win::CallNextHookEx(0, code, w, l);
    }

    // 钩子回调里绝不能把 panic 漏出去（会打断消息循环，之后键盘就再也收不到事件）
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(ctx, vk, down)));
    {
        let mut st = ctx.hook_state.lock();
        st.kb_locked = false;
        st.kb_locked_at = 0;
    }
    match result {
        Ok(true) => 1,
        Ok(false) => win::CallNextHookEx(0, code, w, l),
        Err(e) => {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "未知 panic".into());
            log::error!("钩子回调 panic: {msg}");
            win::CallNextHookEx(0, code, w, l)
        }
    }
}

fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// 返回 true 表示吞掉按键
fn handle(ctx: &Arc<Ctx>, vk: u16, down: bool) -> bool {
    if ctx.paused.load(Ordering::Relaxed) {
        return false;
    }
    // 别名修饰键本体（caps）在上面已单独吞掉；其余物理修饰键必须原样透传。
    // 吞掉 WM_SYSKEYUP/KEYUP 会让系统保留 combo() 恢复时注入的 key-down，
    // 表现为之后打字全部变成 Alt+字母快捷键（CapsLock+Alt+C/V 后最常见）。
    if is_modifier_vk(vk) {
        return false;
    }
    let cfg = ctx.config();
    let tap_ms = cfg.general.tap_timeout_ms;

    // ── custom_modifiers 别名修饰键本体（默认 caps，也可配 tab 等）──
    if let Some(cm) = cfg.alias_for_vk(vk) {
        if down {
            let mut st = ctx.hook_state.lock();
            if st.caps_down {
                return true;
            }
            st.caps_down = true;
            st.caps_down_at = now_ms();
            st.caps_used = false;
            st.alias_vk = vk;
            st.cheat_sheet_hold = false;
            drop(st);
            ctx.emit(routes::EVT_KEYSTROKE, json!({ "caps": true, "phase": "down", "alias": cm.alias }));
            return true;
        }
        let (used, held, opened_by_hold) = {
            let mut st = ctx.hook_state.lock();
            let used = st.caps_used;
            let held = now_ms().saturating_sub(st.caps_down_at);
            let opened_by_hold = st.cheat_sheet_hold;
            st.caps_down = false;
            st.caps_used = false;
            st.alias_vk = 0;
            st.cheat_sheet_hold = false;
            // 注意：不清空 seq —— 嵌套序列是「cx-m 松开 caps 再按 j」
            (used, held, opened_by_hold)
        };
        if !used && held < tap_ms as u64 {
            log::info!("别名修饰键 {} 轻按（held={held}ms）", cm.alias);
            if let Some(a) = cm.tap.clone() {
                queue_action(ctx, a);
            }
        }
        ctx.emit(routes::EVT_KEYSTROKE, json!({ "caps": true, "phase": "up", "alias": cm.alias }));
        {
            let cs = &ctx.settings.read().cheat_sheet;
            if should_hide_cheat_sheet(opened_by_hold, cs.is_close_on_caps_up, cs.is_window_pined) {
                ctx.window_action("cheat-sheet", "hide");
            }
        }
        return true;
    }

    let (alias_active, seq_len) = {
        let st = ctx.hook_state.lock();
        (st.caps_down, st.seq.len())
    };
    log::debug!("handle vk=0x{vk:02x} alias={alias_active} seq_len={seq_len}");

    // ── 抬起：只处理「按下时被吞掉」的键，保证按下/抬起对称 ──
    // 以前 alias_active 时无条件吞掉所有 key-up，导致别名键按住时按了未绑定的键，
    // 那个键会永远卡在按下状态（系统里一直 repeat）。这里改成看记账表。
    if !down {
        // 时序类绑定（tap_hold / long_press / mod_tap / complex）要在抬起时结算
        if let Some((binding, layer)) = {
            let st = ctx.hook_state.lock();
            st.pending.get(&vk).map(|p| (p.binding.clone(), p.layer.clone()))
        } {
            let swallow = run_binding(ctx, binding, layer, vk, false, alias_active);
            ctx.hook_state.lock().swallowed.remove(&vk);
            return swallow;
        }
        let swallowed_before = {
            let mut st = ctx.hook_state.lock();
            st.swallowed.remove(&vk).is_some()
        };
        // 序列缓冲里的键：按下被吞了 → 抬起也吞；否则原样透传
        if swallowed_before {
            return true;
        }
        return false;
    }

    let mods = current_mods();
    let exe = foreground_exe();
    let layers = ctx.layer_names(&exe);
    // 别名（caps）按住时，逻辑上等价于按住了一个修饰键
    let chord = Chord {
        mods: if alias_active { mods | MOD_ALIAS } else { mods },
        vk,
        text: None,
    };

    // ── 序列：别名按住时可能开启序列；缓冲非空时继续匹配续接键 ──
    let has_buffer = {
        let st = ctx.hook_state.lock();
        !st.seq.is_empty()
    };
    // 下面每条分支都会给 swallow 赋值后再使用，不需要占位初值。
    let swallow;
    if alias_active || has_buffer {
        let mut buf = {
            let st = ctx.hook_state.lock();
            st.seq.clone()
        };
        buf.push(chord.clone());

        let cands = ctx.candidates(&layers, &buf, &exe);
        if !cands.is_empty() {
            log::debug!("序列候选 {} 个，缓冲 {:?}", cands.len(), buf.iter().map(|c| c.label()).collect::<Vec<_>>());
            ctx.hook_state.lock().caps_used = true;
            if let Some((layer, binding, label)) = ctx.match_sequence(&layers, &buf, &exe) {
                ctx.hook_state.lock().seq.clear();
                ctx.hide_which_key();
                log::info!("序列动作: {label} (层 {layer})");
                swallow = run_binding(ctx, binding, layer, vk, true, alias_active);
            } else {
                // 只是前缀：记录并弹 which-key
                {
                    let mut st = ctx.hook_state.lock();
                    st.seq = buf.clone();
                    st.seq_at = now_ms();
                }
                ctx.start_which_key(cands, &buf);
                swallow = true;
            }
            if alias_active {
                ctx.hook_state.lock().caps_used = true;
            }
            record_swallow(ctx, vk, swallow);
            return swallow;
        }

        // 不匹配：清空缓冲，退回单键处理
        if has_buffer {
            ctx.hook_state.lock().seq.clear();
            ctx.hide_which_key();
        }
    }

    // ── 单键 ─────────────────────────────────────────
    if let Some((layer, binding)) = ctx.lookup(&layers, vk, mods, alias_active, &exe) {
        if alias_active {
            ctx.hook_state.lock().caps_used = true;
        }
        swallow = run_binding(ctx, binding, layer, vk, true, alias_active);
        record_swallow(ctx, vk, swallow);
        return swallow;
    }

    // 未命中：栈顶层的 on_miss 对普通键和别名键都生效
    // （manual 层设 block 时，未映射键必须被吞掉）
    if alias_active {
        ctx.hook_state.lock().caps_used = true;
    }
    let top = layers.first().cloned().unwrap_or_default();
    swallow = matches!(ctx.layer_on_miss(&top), Directive::Block);
    record_swallow(ctx, vk, swallow);
    swallow
}

/// 记录「这个物理键的按下事件被吞了」，抬起时据此对称处理
fn record_swallow(ctx: &Arc<Ctx>, vk: u16, swallow: bool) {
    let mut st = ctx.hook_state.lock();
    if swallow {
        st.swallowed.insert(vk, now_ms());
    } else {
        st.swallowed.remove(&vk);
    }
}

/// 执行绑定，返回“是否吞掉按键”
fn run_binding(
    ctx: &Arc<Ctx>,
    binding: Binding,
    layer: String,
    vk: u16,
    down: bool,
    _alias: bool,
) -> bool {
    match binding {
        Binding::Directive { directive } => match directive {
            Directive::Block => true,
            Directive::Continue | Directive::PassToOs => false,
        },
        Binding::Action { action } => {
            if down {
                log::info!("动作派发: {} (层 {layer})", action.id());
                queue_action(ctx, action);
            }
            true
        }
        Binding::TapHold { tap, hold, threshold_ms } => {
            if down {
                ctx.hook_state.lock().pending.insert(vk, Pending {
                    vk,
                    at: now_ms(),
                    binding: Binding::TapHold { tap, hold, threshold_ms },
                    layer,
                    fired: false,
                    key_down: false,
                });
            } else if let Some(p) = ctx.hook_state.lock().pending.remove(&vk) {
                if !p.fired {
                    if let Binding::TapHold { tap, .. } = p.binding {
                        if !matches!(tap, Action::Noop) {
                            queue_action(ctx, tap);
                        }
                    }
                }
            }
            true
        }
        Binding::LongPress { short, long, threshold_ms } => {
            if down {
                ctx.hook_state.lock().pending.insert(vk, Pending {
                    vk,
                    at: now_ms(),
                    binding: Binding::LongPress { short, long, threshold_ms },
                    layer,
                    fired: false,
                    key_down: false,
                });
            } else if let Some(p) = ctx.hook_state.lock().pending.remove(&vk) {
                if !p.fired {
                    if let Binding::LongPress { short, .. } = p.binding {
                        if !matches!(short, Action::Noop) {
                            queue_action(ctx, short);
                        }
                    }
                }
            }
            true
        }
        Binding::ModTap { tap, threshold_ms } => {
            if down {
                ctx.hook_state.lock().pending.insert(vk, Pending {
                    vk,
                    at: now_ms(),
                    binding: Binding::ModTap { tap, threshold_ms },
                    layer,
                    fired: false,
                    key_down: false,
                });
            } else if let Some(p) = ctx.hook_state.lock().pending.remove(&vk) {
                if p.key_down {
                    win::send_vk(vk, false);
                } else if !matches!(tap, Action::Noop) {
                    queue_action(ctx, tap);
                }
            }
            true
        }
        Binding::Complex { tap, hold, double_tap, threshold_ms } => {
            if down {
                let now = now_ms();
                let is_double = {
                    let st = ctx.hook_state.lock();
                    matches!(st.last_tap, Some((k, t)) if k == vk && now.saturating_sub(t) < 400)
                };
                if is_double {
                    let mut st = ctx.hook_state.lock();
                    st.last_tap = None;
                    st.pending.remove(&vk);
                    drop(st);
                    if !matches!(double_tap, Action::Noop) {
                        queue_action(ctx, double_tap);
                    }
                    return true;
                }
                let mut st = ctx.hook_state.lock();
                st.last_tap = Some((vk, now));
                st.pending.insert(vk, Pending {
                    vk,
                    at: now,
                    binding: Binding::Complex { tap, hold, double_tap, threshold_ms },
                    layer,
                    fired: false,
                    key_down: false,
                });
            } else if let Some(p) = ctx.hook_state.lock().pending.remove(&vk) {
                // Complex 的第三次分支：未触发 hold、也不是双击 => 单次轻按
                if !p.fired && !matches!(tap, Action::Noop) {
                    queue_action(ctx, tap);
                }
            }
            true
        }
    }
}

/// 电源恢复/会话解锁后请求钩子线程重挂。
pub fn request_reinstall(reason: &str) {
    let tid = *HOOK_THREAD_ID.lock();
    if tid != 0 {
        log::warn!("[power] resume ({reason}) reinstalling keyboard hook");
        unsafe {
            win::PostThreadMessageW(tid, win::WM_QUIT, 0, 0);
        }
    }
}

/// 主动请求退出钩子线程
#[allow(dead_code)] // 退出走 request_reinstall / main 的 UnhookWindowsHookEx
pub fn stop() {
    let h = *HOOK_HANDLE.lock();
    if h != 0 {
        unsafe {
            win::UnhookWindowsHookEx(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        lock_timed_out, set_cheat_sheet_origin, should_hide_cheat_sheet, KEYBOARD_LOCK_TIMEOUT_MS,
    };
    use crate::state::HookState;
    use ck_core::action::Action;

    #[test]
    fn only_hold_opened_cheat_sheet_closes_with_caps() {
        // 直接动作（cx-f1 = show_cheat_sheet）或轻按打开：松开 CapsLock 不收起
        assert!(!should_hide_cheat_sheet(false, true, false));
        // 按住类绑定（tap_hold/long_press/complex 的 hold）打开：按用户设置收起
        assert!(should_hide_cheat_sheet(true, true, false));
        // 用户关了「随 CapsLock 收起」或开了「常驻」：都不收起
        assert!(!should_hide_cheat_sheet(true, false, false));
        assert!(!should_hide_cheat_sheet(true, true, true));
    }

    #[test]
    fn only_show_cheat_sheet_records_its_origin() {
        let mut st = HookState::default();
        set_cheat_sheet_origin(&mut st, &Action::ShowCheatSheet, true);
        assert!(st.cheat_sheet_hold, "按住类绑定打开 → true");
        set_cheat_sheet_origin(&mut st, &Action::ShowCheatSheet, false);
        assert!(!st.cheat_sheet_hold, "直接动作 / 轻按打开 → false");
        set_cheat_sheet_origin(&mut st, &Action::ShowCheatSheet, true);
        set_cheat_sheet_origin(&mut st, &Action::Noop, false);
        assert!(st.cheat_sheet_hold, "别的动作不改速查表的来源标记");
    }

    #[test]
    fn only_the_hook_processing_lock_is_time_limited() {
        // 别名键按住多久都不触发时间复位（没有 CAPS_HOLD_TIMEOUT 了）：只有回调锁超时才强制解锁。
        assert!(!lock_timed_out(false, 0));
        assert!(!lock_timed_out(false, 60_000));
        assert!(!lock_timed_out(true, KEYBOARD_LOCK_TIMEOUT_MS));
        assert!(lock_timed_out(true, KEYBOARD_LOCK_TIMEOUT_MS + 1));
    }
}
