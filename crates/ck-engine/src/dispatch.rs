//! 动作执行器 —— 把 `Action` 翻译成 SendInput / 窗口 / 剪贴板槽位操作
use std::sync::Arc;
use std::time::Duration;

use ck_core::action::Action;
use ck_core::keys::{parse_keyset, Chord, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};

use crate::state::Ctx;
use crate::sysclip::ClipboardSnapshot;
use crate::win;

const VK_CTRL: u16 = 0x11;
const VK_SHIFT: u16 = 0x10;
const VK_ALT: u16 = 0x12;
const VK_WIN: u16 = 0x5B;

/// key_sequence 在相邻按键之间留出的处理窗口。
/// 早期用 1~2ms：Windows 输入队列本身保证顺序，但 Electron/Chromium
/// 这类把键盘事件异步转给渲染进程的程序，会把紧挨着的 END 与 SHIFT+HOME
/// 合并成一批处理 —— 表现为 `cx-backspace`（end shift-home backspace）
/// 时灵时不灵：END 没走到行尾，选区就短了一截。
const TAP_GAP_MS: u64 = 6;
/// 修饰键 down 之后到主键 down 之间，给目标应用进入“Shift 已按下”的时间。
const MOD_LEAD_IN_MS: u64 = 8;
/// 序列里相邻 chord 之间的间隔。
const CHORD_GAP_MS: u64 = 6;

/// RAII：无论正常结束还是 panic，都必须把合成按下的键抬起来。
struct KeyUps(Vec<u16>);
impl Drop for KeyUps {
    fn drop(&mut self) {
        for &vk in &self.0 {
            win::send_vk(vk, false);
        }
    }
}

/// restore_modifiers_holding：合成按键结束后恢复用户原本按住的修饰键。
struct RestoreModifiers(Vec<u16>);
impl Drop for RestoreModifiers {
    fn drop(&mut self) {
        win::restore_modifiers(&self.0);
    }
}

fn tap(vk: u16) {
    let _ups = KeyUps(vec![vk]);
    win::send_vk(vk, true);
    std::thread::sleep(Duration::from_millis(TAP_GAP_MS));
    win::send_vk(vk, false);
    std::thread::sleep(Duration::from_millis(TAP_GAP_MS));
}

/// 只发按键，不碰用户物理按住的修饰键；release/restore 由调用方在整段
/// 序列的外层统一做一次。
fn combo_inner(mods: &[u16], vk: u16) {
    let mut ups = mods.to_vec();
    ups.push(vk);
    let _ups = KeyUps(ups);

    for m in mods {
        win::send_vk(*m, true);
    }
    if !mods.is_empty() {
        std::thread::sleep(Duration::from_millis(MOD_LEAD_IN_MS));
    }
    win::send_vk(vk, true);
    std::thread::sleep(Duration::from_millis(TAP_GAP_MS));
    win::send_vk(vk, false);
    std::thread::sleep(Duration::from_millis(TAP_GAP_MS));
}

fn combo(mods: &[u16], vk: u16) {
    // release_and_store_modifiers_holding / restore_modifiers_holding
    let held = win::modifiers_held();
    win::release_modifiers(&held);
    let _restore = RestoreModifiers(held);
    combo_inner(mods, vk);
}

fn mod_vks(mods: u8) -> Vec<u16> {
    let mut v = Vec::new();
    if mods & MOD_CTRL != 0 {
        v.push(VK_CTRL);
    }
    if mods & MOD_SHIFT != 0 {
        v.push(VK_SHIFT);
    }
    if mods & MOD_ALT != 0 {
        v.push(VK_ALT);
    }
    if mods & MOD_WIN != 0 {
        v.push(VK_WIN);
    }
    v
}

pub fn press_chords(chords: &[Chord]) {
    // 整段序列只做一次 release/restore。原来每个 chord 都 release+restore
    // 一遍物理修饰键，`end shift-home backspace` 中间会出现「Shift 抬起又
    // 按下」的抖动，选区因此丢掉；用户自己按着 Shift 时更明显。
    let held = win::modifiers_held();
    win::release_modifiers(&held);
    let _restore = RestoreModifiers(held);

    for (i, c) in chords.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(CHORD_GAP_MS));
        }
        log::trace!(
            "press_chords[{}]: label={} vk=0x{:02x} mods=0x{:02x}",
            i,
            c.label(),
            c.vk,
            c.mods
        );
        if let Some(text) = &c.text {
            win::type_text(text);
            continue;
        }
        combo_inner(&mod_vks(c.mods), c.vk);
    }
}

fn valid_layer(ctx: &Arc<Ctx>, name: &str, op: &str) -> bool {
    if ctx.config().layer(name).is_some() {
        true
    } else {
        log::warn!("LayerManager::{op}: unknown layer id {name}");
        false
    }
}

fn repeat(n: u32, f: impl Fn()) {
    for _ in 0..n.max(1) {
        f();
    }
}

/// 原版粘贴分支使用 Shift+Insert。纯文本粘贴通过只写入 Unicode 文本快照来保证，
/// 两条路径使用同一按键，避免 Ctrl+V 与物理修饰键/终端快捷键冲突。
pub(crate) fn send_clipboard_paste_keys(_plain: bool) {
    const VK_INSERT: u16 = 0x2D;
    combo(&[VK_SHIFT], VK_INSERT);
}

/// 复制/剪切内部槽位的事务：临时让目标应用写系统剪贴板，读走新快照后还原原剪贴板。
fn copy_selection_to_slot(ctx: &Arc<Ctx>, slot: &str, cut: bool) -> Result<(), String> {
    let vk = if cut { 0x58 } else { 0x43 }; // X / C
    let result = crate::clipboard::transact(ctx, |tx| {
        let before = crate::clipboard::clipboard_sequence();
        let target_pid = unsafe { win::window_pid(win::GetForegroundWindow()) };
        combo(&[VK_CTRL], vk);
        let (snapshot, result_seq) = crate::clipboard::wait_for_copy_result(
            before,
            target_pid,
            crate::clipboard::copy_timeout(),
        )?;
        tx.note_sequence(result_seq, &snapshot);
        if snapshot.is_empty() {
            return Err(ctx.tr("目标程序没有提供可复制的剪贴板内容").into());
        }
        // 用户主动复制/剪切的结果仍应进入剪贴板历史；它是业务结果，不是需要屏蔽的回声。
        crate::clipboard::push_history_snapshot(ctx, &snapshot, true);
        Ok::<ClipboardSnapshot, crate::clipboard::ClipboardOpError>(snapshot)
    });
    match result {
        Ok(snapshot) => {
            let text = snapshot.unicode_text().unwrap_or_default();
            let nformats = snapshot.formats.len();
            ctx.save_clip_snapshot(slot, snapshot);
            if !text.is_empty() {
                let count = text.chars().count().to_string();
                ctx.toast(ctx.tr_format(
                    "已复制到槽位 {}（{} 字）",
                    &[slot, count.as_str()],
                ));
            } else {
                let count = nformats.to_string();
                ctx.toast(ctx.tr_format(
                    "已复制到槽位 {}（{} 种格式）",
                    &[slot, count.as_str()],
                ));
            }
            Ok(())
        }
        Err(e) => {
            log::warn!("{}槽位 {slot} 失败: {e}", if cut { "剪切到" } else { "复制到" });
            let verb = ctx.tr(if cut { "剪切到" } else { "复制到" });
            let detail = ctx.tr_known(&e);
            ctx.toast(ctx.tr_format(
                "{}槽位 {} 失败：{}",
                &[verb.as_str(), slot, detail.as_str()],
            ));
            Err(e)
        }
    }
}

/// 按住类绑定（tap_hold / long_press / complex 的 hold 分支）触发的动作：
/// 四个快捷面板的 show 动作在这些绑定里是「按住显示」（松开别名键由 hook 收起），
/// 不能走普通按键的 toggle，否则已打开时会反而收起。其余动作同 [`execute`]。
pub fn execute_hold(ctx: &Arc<Ctx>, action: &Action) -> Result<(), String> {
    match action {
        Action::ShowCheatSheet => ctx.show_window("cheat-sheet"),
        Action::ShowKeyboardMap => ctx.show_window("keyboard-map"),
        Action::ShowCommandPad => ctx.show_window("command-pad"),
        Action::ExtraClipboardPaste | Action::ExtraClipboardPastePlainText => ctx.show_window("clipboard"),
        _ => return execute(ctx, action),
    }
    Ok(())
}

/// 主入口
pub fn execute(ctx: &Arc<Ctx>, action: &Action) -> Result<(), String> {
    use Action::*;
    match action {
        Noop | Hidden => {}

        // ── 界面 ──────────────────────────────────────
        ShowPreferences => ctx.show_window("preferences"),
        ShowCheatSheet => ctx.toggle_window("cheat-sheet"),
        EditKeymap => ctx.show_window("edit-keymap"),
        ShowAppInfo => ctx.show_window("app-info"),
        ShowKeyboardMap => ctx.toggle_window("keyboard-map"),
        ShowCommandPad => ctx.toggle_window("command-pad"),
        ToggleCapsLock => tap(0x14),

        // ── 输入 ──────────────────────────────────────
        SendInput { keys } => {
            let chords = parse_keyset(keys).map_err(|e| {
                let detail = ctx.tr_known(&e);
                ctx.tr_format("键序列错误: {}", &[detail.as_str()])
            })?;
            press_chords(&chords);
        }
        Hotstring { text } => win::type_text(text),

        // ── 剪贴板槽位 ────────────────────────────────
        // 原版是“内部快照 + 临时借用系统剪贴板 + 还原”；这里全部走 clipboard::transact，
        // 不在动作分支里直接留下系统剪贴板内容。
        ClipboardCopy { slot } => copy_selection_to_slot(ctx, slot, false)?,
        ClipboardCut { slot } => copy_selection_to_slot(ctx, slot, true)?,
        ClipboardPaste { slot } => {
            let Some(snapshot) = ctx.read_clip_slot(slot) else {
                let msg = ctx.tr_format("槽位 {} 还没有内容", &[slot.as_str()]);
                ctx.toast(&msg);
                return Err(msg);
            };
            if let Err(e) = crate::clipboard::paste_snapshot(ctx, &snapshot, false) {
                let detail = ctx.tr_known(&e);
                ctx.toast(ctx.tr_format(
                    "粘贴槽位 {} 失败：{}",
                    &[slot.as_str(), detail.as_str()],
                ));
                return Err(e);
            }
        }
        ClipboardPastePlain { slot } => {
            let Some(snapshot) = ctx.read_clip_slot(slot) else {
                let msg = ctx.tr_format("槽位 {} 还没有内容", &[slot.as_str()]);
                ctx.toast(&msg);
                return Err(msg);
            };
            if let Err(e) = crate::clipboard::paste_snapshot(ctx, &snapshot, true) {
                let detail = ctx.tr_known(&e);
                ctx.toast(ctx.tr_format(
                    "粘贴槽位 {} 失败：{}",
                    &[slot.as_str(), detail.as_str()],
                ));
                return Err(e);
            }
        }

        // ── 窗口槽位 ──────────────────────────────────
        BindWindow { slot } => {
            let hwnd = unsafe { win::GetForegroundWindow() };
            if hwnd == 0 {
                ctx.toast(ctx.tr("绑定失败：没有前台窗口"));
                return Ok(());
            }
            let title = win::window_title(hwnd);
            let pid = win::window_pid(hwnd);
            let exe = win::process_exe_path(pid);
            ctx.bindings.write().insert(
                slot.clone(),
                crate::state::BoundWindow { hwnd, exe, title: title.clone() },
            );
            ctx.persist_bindings();
            let display_title = if title.is_empty() { ctx.tr("未命名窗口") } else { title };
            ctx.toast(ctx.tr_format(
                "已把 `{}` 绑定到槽位 {}",
                &[display_title.as_str(), slot.as_str()],
            ));
        }
        ActivateWindow { slot } => {
            let bound = ctx.bindings.read().get(slot).cloned();
            let Some(bound) = bound else {
                ctx.toast(ctx.tr_format("槽位 {} 还没有绑定窗口", &[slot.as_str()]));
                return Ok(());
            };
            let alive = unsafe { win::IsWindow(bound.hwnd) } != 0;
            if alive {
                unsafe {
                    if win::IsIconic(bound.hwnd) != 0 {
                        win::ShowWindow(bound.hwnd, win::SW_RESTORE);
                    }
                }
                // 后台进程直接 SetForegroundWindow 会被系统拒绝，走 attach 输入队列的兜底
                win::force_foreground(bound.hwnd);
                let title = win::window_title(bound.hwnd);
                if !title.is_empty() && title != bound.title {
                    if let Some(b) = ctx.bindings.write().get_mut(slot) {
                        b.title = title;
                    }
                }
                return Ok(());
            }
            if bound.exe.is_empty() {
                ctx.toast(ctx.tr_format("槽位 {} 绑定的窗口已关闭", &[slot.as_str()]));
                return Ok(());
            }
            let need_confirm = !ctx.settings.read().window_binding.is_launch_app_without_confirmation;
            if need_confirm {
                let now = unsafe { win::GetTickCount64() };
                let mut last = ctx.launch_pending.lock();
                let again = matches!(last.as_ref(), Some((k, t)) if k == slot && now.saturating_sub(*t) < 3000);
                if !again {
                    *last = Some((slot.clone(), now));
                    drop(last);
                    let name = bound.exe.rsplit(['\\', '/']).next().unwrap_or(&bound.exe);
                    ctx.toast(ctx.tr_format("再按一次 {} 启动 {}", &[slot.as_str(), name]));
                    return Ok(());
                }
                *last = None;
            }
            log::info!("重新启动: {}", bound.exe);
            win::open_path(&bound.exe);
            // rebinded a new window：启动后按 exe 轮询前台窗口并回写 hwnd
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(100));
                let hwnd = unsafe { win::GetForegroundWindow() };
                if hwnd == 0 {
                    continue;
                }
                let exe = win::process_exe_path(win::window_pid(hwnd));
                if !exe.is_empty() && exe.eq_ignore_ascii_case(&bound.exe) {
                    let title = win::window_title(hwnd);
                    if let Some(b) = ctx.bindings.write().get_mut(slot) {
                        b.hwnd = hwnd;
                        b.exe = exe;
                        b.title = title.clone();
                    }
                    ctx.persist_bindings();
                    log::info!("rebinded a new window -> {hwnd} {title}");
                    ctx.toast(ctx.tr_format(
                        "已重新绑定 `{}` 到槽位 {}",
                        &[title.as_str(), slot.as_str()],
                    ));
                    break;
                }
            }
        }

        // ── 层 ────────────────────────────────────────
        LayerPush { layer } => {
            if !valid_layer(ctx, layer, "push") { return Ok(()); }
            let mut st = ctx.hook_state.lock();
            if !st.stack.contains(layer) {
                st.stack.push(layer.clone());
            }
            drop(st);
            ctx.emit(ck_core::ipc::routes::EVT_LAYER_CHANGED, serde_json::json!({ "layer": layer }));
            ctx.toast(ctx.tr_format("进入层 {}", &[layer.as_str()]));
        }
        LayerPop => {
            let mut st = ctx.hook_state.lock();
            st.stack.pop();
            let cur = st.stack.last().cloned().unwrap_or_else(|| "base".into());
            drop(st);
            ctx.emit(ck_core::ipc::routes::EVT_LAYER_CHANGED, serde_json::json!({ "layer": cur }));
        }
        LayerToggle { layer } => {
            if !valid_layer(ctx, layer, "toggle") { return Ok(()); }
            let mut st = ctx.hook_state.lock();
            if let Some(pos) = st.stack.iter().position(|l| l == layer) {
                st.stack.remove(pos);
            } else {
                st.stack.push(layer.clone());
            }
            let cur = st.stack.last().cloned().unwrap_or_else(|| "base".into());
            drop(st);
            ctx.emit(ck_core::ipc::routes::EVT_LAYER_CHANGED, serde_json::json!({ "layer": cur }));
        }
        LayerSwap { layer } => {
            if !valid_layer(ctx, layer, "swap") { return Ok(()); }
            let mut st = ctx.hook_state.lock();
            // 真 swap：把目标层与栈顶交换，其余层保留；没有该层才压栈。
            if let Some(pos) = st.stack.iter().rposition(|l| l == layer) {
                let last = st.stack.len() - 1;
                if pos != last {
                    st.stack.swap(pos, last);
                }
            } else {
                st.stack.push(layer.clone());
            }
            let cur = st.stack.last().cloned().unwrap_or_else(|| layer.clone());
            drop(st);
            ctx.emit(ck_core::ipc::routes::EVT_LAYER_CHANGED, serde_json::json!({ "layer": cur }));
        }
        ActionSequence { actions } => {
            for a in actions {
                execute(ctx, a)?;
            }
        }
        Shell { command } => {
            log::info!("运行: {command}");
            win::shell_execute(command);
        }
        Open { resource_path } => {
            log::info!("打开: {resource_path}");
            win::shell_execute(resource_path);
        }
        WrapSelectedTextWithChars { chars } => {
            let mut it = chars.chars();
            let open = it.next().map(|c| c.to_string()).unwrap_or_default();
            let close: String = it.collect();
            // copy 选区只是内部中间步骤：不写入历史；事务结束后原系统剪贴板（含富格式）完整还原。
            let selected = crate::clipboard::transact(ctx, |tx| {
                let before = crate::clipboard::clipboard_sequence();
                let target_pid = unsafe { win::window_pid(win::GetForegroundWindow()) };
                combo(&[VK_CTRL], 0x43);
                match crate::clipboard::wait_for_copy_result(
                    before,
                    target_pid,
                    crate::clipboard::copy_timeout(),
                ) {
                    Ok((snapshot, result_seq)) => {
                        tx.note_sequence(result_seq, &snapshot);
                        match snapshot.unicode_text() {
                            Some(text) => Ok::<String, crate::clipboard::ClipboardOpError>(text),
                            None => Err(ctx.tr("复制的选区不含可包裹的文本，已取消操作").into()),
                        }
                    }
                    // 已发出 Ctrl+C 且到超时系统剪贴板都没变：确认是空选区，才允许插入空包裹符。
                    Err(e) if !e.keep_current && e.message.starts_with("等待复制结果超时") => {
                        if crate::clipboard::clipboard_sequence() == before {
                            Ok(String::new())
                        } else {
                            // 超时边界上剪贴板刚好被改写：无法确认是空选区，也不能把新内容还原掉。
                            let detail = ctx.tr_known(&e.message);
                            Err(crate::clipboard::ClipboardOpError::keep_current(
                                ctx.tr_format(
                                    "{}；此时剪贴板已被改写，已保留当前内容",
                                    &[detail.as_str()],
                                ),
                            ))
                        }
                    }
                    // 事务被提前取消（GDI 不可还原/剪贴板被占用）或第三方改写：绝不能输入，
                    // 否则原选区仍选中，type_text 会把用户文本替换成空括号。
                    Err(e) => Err(e),
                }
            })?;
            win::type_text(&open);
            if !selected.is_empty() {
                win::type_text(&selected);
            }
            win::type_text(&close);
        }

        // ── 旧版 v2 动作（仍然支持）─────────────────────
        MoveUp { n } => repeat(*n, || tap(0x26)),
        MoveDown { n } => repeat(*n, || tap(0x28)),
        MoveLeft { n } => repeat(*n, || tap(0x25)),
        MoveRight { n } => repeat(*n, || tap(0x27)),
        MoveLeftWords { n } => repeat(*n, || combo(&[VK_CTRL], 0x25)),
        MoveRightWords { n } => repeat(*n, || combo(&[VK_CTRL], 0x27)),
        MoveToLineBeginning => tap(0x24),
        MoveToLineEnd => tap(0x23),
        MoveToPageBeginning => combo(&[VK_CTRL], 0x24),
        MoveToPageEnd => combo(&[VK_CTRL], 0x23),
        SelectUp { n } => repeat(*n, || combo(&[VK_SHIFT], 0x26)),
        SelectDown { n } => repeat(*n, || combo(&[VK_SHIFT], 0x28)),
        SelectLeft { n } => repeat(*n, || combo(&[VK_SHIFT], 0x25)),
        SelectRight { n } => repeat(*n, || combo(&[VK_SHIFT], 0x27)),
        SelectLeftWords { n } => repeat(*n, || combo(&[VK_CTRL, VK_SHIFT], 0x25)),
        SelectRightWords { n } => repeat(*n, || combo(&[VK_CTRL, VK_SHIFT], 0x27)),
        SelectToLineBeginning => combo(&[VK_SHIFT], 0x24),
        SelectToLineEnd => combo(&[VK_SHIFT], 0x23),
        SelectToPageBeginning => combo(&[VK_CTRL, VK_SHIFT], 0x24),
        SelectToPageEnd => combo(&[VK_CTRL, VK_SHIFT], 0x23),
        SelectCurrentWord => combo(&[VK_CTRL, VK_SHIFT], 0x27),
        SelectCurrentLine => {
            tap(0x24);
            combo(&[VK_SHIFT], 0x23);
        }
        ForwardDelete => tap(0x2E),
        DeleteWordForward => combo(&[VK_CTRL], 0x2E),
        DeleteWord => combo(&[VK_CTRL], 0x08),
        DeleteToLineBeginning => {
            combo(&[VK_SHIFT], 0x24);
            tap(0x2E);
        }
        DeleteToLineEnd => {
            combo(&[VK_SHIFT], 0x23);
            tap(0x2E);
        }
        DeleteToPageBeginning => {
            combo(&[VK_CTRL, VK_SHIFT], 0x24);
            tap(0x2E);
        }
        DeleteToPageEnd => {
            combo(&[VK_CTRL, VK_SHIFT], 0x23);
            tap(0x2E);
        }
        DeleteLine => {
            tap(0x24);
            combo(&[VK_SHIFT], 0x23);
            tap(0x2E);
        }
        DeleteAll => {
            combo(&[VK_CTRL], 0x41);
            tap(0x2E);
        }
        InsertLineBelow => {
            tap(0x23);
            tap(0x0D);
        }
        ExtraClipboardCopy => combo(&[VK_CTRL], 0x43),
        ExtraClipboardCut => combo(&[VK_CTRL], 0x58),
        ExtraClipboardPaste => ctx.toggle_window("clipboard"),
        ExtraClipboardPastePlainText => ctx.toggle_window("clipboard"),
    }
    Ok(())
}
