//! 12 个窗口的注册表：每个窗口的 NSH `WindowKind` / 默认尺寸 / 属性，以及 show / hide / toggle / close / activate。
//! 语义与旧版 `apply_window_action` 一致：hide / close 绝不隐式建窗；show / toggle / activate 会；
//! 浮层（hud / toast / which-key / cheat-sheet）显示时绝不抢焦点。
//!
//! NSH 窗口模型 v2 的用法：根组件不声明 `window()`（宿主窗口永不显示），所有窗口都用 `open_window()` 开，
//! 自己记一张 id → `WindowRef` 表（核心的 LiveWindows 是私有的），窗口被用户关掉时经 `on_open_change` 摘掉。
//! 注意 `open_window()` 对已打开的同 id 窗口会直接 `focus()`，所以 show 必须先查表、再走 `ref.show()`。
//!
//! kind 的选择（详见 docs/NSH_API_NOTES.md）：
//! - hud / toast → `Overlay`：透明、不进任务栏、不可聚焦、不可激活、AboveDock（Windows 上 topmost）、鼠标穿透；
//! - which-key → `Overlay` + `pointerEvents: BoxNone`：同上，但落在有视图的地方要能点（候选键可点击），
//!   空白处照旧穿透；
//! - cheat-sheet / clipboard / keyboard-map → `Panel`：浮在普通窗口之上、`activate: false`（显示时不激活），
//!   显式 `taskbar: true` 保持旧版「在任务栏有按钮」的行为；
//! - command-pad → `Popup`：无边框、会激活（命令面板要收键盘输入，和旧版一致）；Escape 关，但 **失焦不关**
//!   （`close_on_blur: false`：NSH 的 Popup 默认像菜单一样点到别处就关，旧版面板点别的应用也留着，
//!   只有 Escape 或执行命令才关）；
//! - app-info → `Dialog`：关于框，Escape 关、不进任务栏，浮层级别（旧版 always_on_top）；
//! - preferences / edit-keymap / apps / ipc-debug → `Normal`。
//!
//! 本模块只能在引擎线程（NSH 的 UI 线程）调用：`WindowRef` 和线程局部的表都不是 Send 的。
pub mod app_info;
pub mod apps;
pub mod cheat_sheet;
pub mod clipboard;
pub mod command_pad;
pub mod edit_keymap;
pub mod hud;
pub mod ipc_debug;
pub mod keyboard_map;
pub mod preferences;
pub mod toast;
pub mod which_key;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use tokio::sync::mpsc;

use nsh_core::{
    desktop::{WindowAttributes, WindowKind, WindowLevel, WindowPointerEvents, WindowPosition},
    element::desktop::{Window, WindowRef, open_window, quit, window},
    geometry::{px, size},
    prelude::*,
};

use crate::locale::{self, tr_format};

thread_local! {
    /// 已打开的窗口（引擎线程）：id → WindowRef。
    static OPEN: RefCell<HashMap<String, WindowRef>> = RefCell::new(HashMap::new());
}

/// 一个窗口的出厂设置。
#[derive(Clone, Copy)]
pub struct WindowSpec {
    pub name: &'static str,
    pub kind: WindowKind,
    /// 内容尺寸（逻辑像素 / pt）。
    pub width: f32,
    pub height: f32,
    /// 叠在 kind 默认值之上的属性。
    pub attributes: fn() -> WindowAttributes,
    /// 打开时居中（hud / toast 不居中：位置由引擎之后 set_bounds 决定；which-key 旧版就是居中的）。
    pub center: bool,
}

fn plain() -> WindowAttributes {
    WindowAttributes::default()
}

/// 浮动面板但要在任务栏有按钮（旧版 skip_taskbar = false）。
fn panel_in_taskbar() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.taskbar = Some(true);
    attributes
}

/// 关于框：浮在普通窗口之上（旧版 always_on_top）。
fn about_box() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.level = Some(WindowLevel::Floating);
    attributes
}

/// which-key：透明浮层，但有视图的地方要能点。
fn which_key_box_none() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.pointer_events = Some(WindowPointerEvents::BoxNone);
    attributes
}

/// 命令面板：Popup 的「失焦即关」是 NSH 给菜单 / 下拉的默认值，旧版面板点别的应用也留着
/// （只有 Escape 或执行命令才关），所以关掉；Escape 仍由 Popup 默认值处理。
fn command_pad_stays_open() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.close_on_blur = Some(false);
    attributes
}

/// 全部窗口。顺序即 `open_names()` 的顺序。
pub const WINDOWS: &[WindowSpec] = &[
    WindowSpec { name: "preferences", kind: WindowKind::Normal, width: 1000.0, height: 700.0, attributes: plain, center: true },
    WindowSpec { name: "cheat-sheet", kind: WindowKind::Panel, width: 860.0, height: 620.0, attributes: panel_in_taskbar, center: true },
    WindowSpec { name: "edit-keymap", kind: WindowKind::Normal, width: 760.0, height: 640.0, attributes: plain, center: true },
    WindowSpec { name: "clipboard", kind: WindowKind::Panel, width: 460.0, height: 560.0, attributes: panel_in_taskbar, center: true },
    WindowSpec { name: "app-info", kind: WindowKind::Dialog, width: 460.0, height: 420.0, attributes: about_box, center: true },
    WindowSpec { name: "hud", kind: WindowKind::Overlay, width: 320.0, height: 72.0, attributes: plain, center: false },
    WindowSpec { name: "toast", kind: WindowKind::Overlay, width: 360.0, height: 84.0, attributes: plain, center: false },
    WindowSpec { name: "keyboard-map", kind: WindowKind::Panel, width: 900.0, height: 560.0, attributes: panel_in_taskbar, center: true },
    WindowSpec { name: "command-pad", kind: WindowKind::Popup, width: 680.0, height: 520.0, attributes: command_pad_stays_open, center: true },
    WindowSpec { name: "ipc-debug", kind: WindowKind::Normal, width: 1080.0, height: 720.0, attributes: plain, center: true },
    WindowSpec { name: "which-key", kind: WindowKind::Overlay, width: 460.0, height: 300.0, attributes: which_key_box_none, center: true },
    WindowSpec { name: "apps", kind: WindowKind::Normal, width: 860.0, height: 660.0, attributes: plain, center: true },
];

/// 窗口 label 同时接受 PascalCase 与 kebab-case，双向兼容（同旧版）。
pub fn canonical_window(name: &str) -> &str {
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

pub fn spec(name: &str) -> Option<&'static WindowSpec> {
    let name = canonical_window(name);
    WINDOWS.iter().find(|w| w.name == name)
}

pub fn open_names() -> Vec<String> {
    OPEN.with(|open| open.borrow().keys().cloned().collect())
}

/// 浮层窗口（HUD / toast / which-key / 速查表）显示时不抢焦点（同旧版）。
pub fn is_overlay(name: &str) -> bool {
    matches!(canonical_window(name), "hud" | "toast" | "which-key" | "cheat-sheet")
}

/// 窗口标题（按语言），同旧版 window_title。
pub fn window_title(name: &str, locale: &str) -> &'static str {
    match (canonical_window(name), locale::is_english(locale)) {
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

/// 每个窗口的内容组件。
fn content(name: &'static str) -> fn() -> AnyElement {
    match name {
        "preferences" => || preferences::preferences().into_element(),
        "cheat-sheet" => || cheat_sheet::cheat_sheet().into_element(),
        "edit-keymap" => || edit_keymap::edit_keymap().into_element(),
        "clipboard" => || clipboard::clipboard().into_element(),
        "app-info" => || app_info::app_info().into_element(),
        "hud" => || hud::hud().into_element(),
        "toast" => || toast::toast().into_element(),
        "keyboard-map" => || keyboard_map::keyboard_map().into_element(),
        "command-pad" => || command_pad::command_pad().into_element(),
        "ipc-debug" => || ipc_debug::ipc_debug().into_element(),
        "which-key" => || which_key::which_key().into_element(),
        "apps" => || apps::apps().into_element(),
        other => panic!("未知窗口 {other}"),
    }
}

/// 用出厂设置造一个 NSH `Window`（标题随语言信号重绘）。
pub fn build(spec: &'static WindowSpec) -> Window {
    let name = spec.name;
    let mut w = window()
        .id(name)
        .kind(spec.kind)
        .title(move || window_title(name, locale::signal().get().0).to_owned())
        .default_size(size(px(spec.width), px(spec.height)))
        .attributes((spec.attributes)())
        // 用户关掉窗口：从表里摘掉，下次 show 才会重新建
        .on_open_change(move |change| {
            if !change.open {
                log::info!("窗口已关闭: {name} ({:?})", change.reason);
                forget(name);
            }
        })
        .content(content(name));
    if spec.center {
        w = w.default_position(WindowPosition::Center);
    }
    w
}

fn open_ref(name: &str) -> Option<WindowRef> {
    OPEN.with(|open| open.borrow().get(name).cloned())
}

fn remember(name: &str, window: WindowRef) {
    OPEN.with(|open| open.borrow_mut().insert(name.to_owned(), window));
}

fn forget(name: &str) {
    OPEN.with(|open| {
        open.borrow_mut().remove(name);
    });
    // 退出模式是 Explicit（lib.rs）：关掉 / 隐藏到没有可见窗口时，由我们自己计时退出
    schedule_idle_quit();
}

/// 一个可见窗口都没有时，多久没动静就退出（`CK_UI_IDLE_SECS` 可改，测试用）。旧版界面是最后一个窗口
/// 关掉立刻退出；这里留几分钟，常用时引擎再要窗口能秒开，空闲时进程照样消失（界面 ~70 MB）。
pub const DEFAULT_IDLE_SECS: u64 = 180;
/// 只剩隐藏的浮层（which-key / toast / hud / 速查表）时，在 [`DEFAULT_IDLE_SECS`] 之后再等多久
/// （`CK_UI_HIDDEN_IDLE_SECS`）。隐藏窗口比空进程留得久一点：下次按前缀键不用重新拉起进程。
pub const DEFAULT_HIDDEN_EXTRA_SECS: u64 = 420;

thread_local! {
    /// 根组件已启动（有 NSH 运行时）：之前不计时——测试里直接调 apply_action 不在引擎线程上。
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// 已经决定退出：之后的请求 / 计时器不再重复 quit（进程级：引擎线程和 headless 测试线程都要能读）。
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 根组件启动时调用，之后的关窗 / 隐藏才会触发空闲计时。
pub fn mark_running() {
    RUNNING.with(|r| r.set(true));
}

/// 空闲判定（纯逻辑）：可见窗口数 / 已打开（含隐藏）窗口数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleDecision {
    /// 有可见窗口：继续留着。
    Keep,
    /// 一个窗口都没有：退出。
    Quit,
    /// 只剩隐藏的：再等一段（[`DEFAULT_HIDDEN_EXTRA_SECS`]）看看有没有窗口要显示。
    WaitForHidden,
}

pub fn decide_idle(visible: usize, open: usize) -> IdleDecision {
    if visible > 0 {
        IdleDecision::Keep
    } else if open == 0 {
        IdleDecision::Quit
    } else {
        IdleDecision::WaitForHidden
    }
}

fn env_secs(name: &str, default: u64) -> Duration {
    Duration::from_secs(std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default))
}

/// 没有任何窗口时的空闲时限。
pub fn idle_secs() -> Duration {
    env_secs("CK_UI_IDLE_SECS", DEFAULT_IDLE_SECS)
}

/// 只剩隐藏窗口时额外等待的时限。
pub fn hidden_extra_secs() -> Duration {
    env_secs("CK_UI_HIDDEN_IDLE_SECS", DEFAULT_HIDDEN_EXTRA_SECS)
}

/// 已打开（含隐藏）的窗口数。
pub fn open_count() -> usize {
    OPEN.with(|open| open.borrow().len())
}

/// 现在在屏幕上的窗口数（平台还没报告状态的按可见算，同 [`is_visible`]）。
pub fn visible_count() -> usize {
    OPEN.with(|open| open.borrow().values().filter(|w| w.state().is_none_or(|s| s.visible)).count())
}

/// 空闲请求的 channel：发送端留在静态量里，接收端等根组件来取（惰性创建）。
type IdleSlot = Option<(mpsc::UnboundedSender<()>, Option<mpsc::UnboundedReceiver<()>>)>;
static IDLE: parking_lot::Mutex<IdleSlot> = parking_lot::Mutex::new(None);

fn idle_tx() -> mpsc::UnboundedSender<()> {
    IDLE.lock()
        .get_or_insert_with(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            (tx, Some(rx))
        })
        .0
        .clone()
}

/// 取走空闲请求的接收端（只有根组件拿）。先确保 channel 已建：它是惰性创建的，根组件启动时可能还没人发过请求。
pub fn take_idle_requests() -> Option<mpsc::UnboundedReceiver<()>> {
    idle_tx();
    IDLE.lock().as_mut().and_then(|slot| slot.1.take())
}

/// 关掉 / 隐藏窗口后调用。只发一个请求：计时任务必须活在根组件里——窗口 `on_open_change` 回调里 spawn 的
/// 任务归窗口的组件树所有，窗口一销毁任务就被丢掉（实测：计时器永远不到点，而根组件的任务能被引擎事件唤醒）。
fn schedule_idle_quit() {
    if !RUNNING.with(|r| r.get()) || QUITTING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let _ = idle_tx().send(());
}

/// 根组件里跑的空闲计时循环（随应用存活）。每个请求：等 `idle`，判定（见 [`decide_idle`]）；
/// 只剩隐藏窗口就再等 `extra`，期间有窗口显示就作罢，否则 `close_all` 后退出。
/// 计时走 tokio（[`crate::ipc::sleep`]）：oneshot 的 waker 和引擎事件一样能把没窗口的引擎线程叫醒。
/// 计数 / 时长 / 关窗都做成参数，headless 测试用手动时钟和假状态跑完整条路径。
pub async fn idle_loop(
    mut requests: mpsc::UnboundedReceiver<()>,
    sleep: fn(Duration) -> Option<tokio::sync::oneshot::Receiver<()>>,
    durations: impl Fn() -> (Duration, Duration),
    counts: impl Fn() -> (usize, usize),
    close_all: impl Fn(),
) {
    while let Some(()) = requests.recv().await {
        let (idle, extra) = durations();
        log::info!(
            "空闲计时开始: {} 秒后检查（打开 {} / 可见 {}）",
            idle.as_secs(),
            counts().1,
            counts().0
        );
        let Some(ring) = sleep(idle) else {
            return;
        };
        if ring.await.is_err() {
            return;
        }
        let (visible, open) = counts();
        match decide_idle(visible, open) {
            IdleDecision::Keep => {}
            IdleDecision::Quit => quit_now("没有打开的窗口"),
            IdleDecision::WaitForHidden => {
                let Some(ring) = sleep(extra) else {
                    return;
                };
                if ring.await.is_err() {
                    return;
                }
                let (visible, open) = counts();
                if decide_idle(visible, open) == IdleDecision::Keep {
                    continue;
                }
                // 只剩隐藏的：关掉再退。引擎需要时会重新拉起（CK_WINDOW 指定启动窗口）。
                close_all();
                quit_now("只剩隐藏的窗口");
            }
        }
    }
}

/// 已经决定退出（测试用）。
#[cfg(test)]
pub fn quitting() -> bool {
    QUITTING.load(std::sync::atomic::Ordering::Relaxed)
}

fn quit_now(reason: &str) {
    if QUITTING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    log::info!("{reason}，空闲超过时限，退出界面进程");
    quit();
}
/// 已打开窗口的引用（不建窗）。
pub fn opened(name: &str) -> Option<WindowRef> {
    open_ref(canonical_window(name))
}

/// 窗口现在是否在屏幕上（未打开 → false；平台尚未报告状态时按已显示算）。
pub fn is_visible(name: &str) -> bool {
    open_ref(canonical_window(name)).is_some_and(|w| w.state().is_none_or(|s| s.visible))
}

/// 没开就开，开了就返回现有引用（不会 focus）。
pub fn ensure_window(name: &str) -> Result<WindowRef, String> {
    let name = canonical_window(name);
    if let Some(w) = open_ref(name) {
        return Ok(w);
    }
    let spec = spec(name).ok_or_else(|| tr_format("未知窗口 {}", &[name]))?;
    match open_window(build(spec)) {
        Some(w) => {
            log::info!("窗口已创建: {name} ({:?}, {}×{})", spec.kind, spec.width, spec.height);
            remember(name, w.clone());
            Ok(w)
        }
        // open_window 已把原因（能力未授予 / 非桌面）写进日志
        None => Err(tr_format("创建窗口 {} 失败", &[name])),
    }
}

/// 显示（必要时创建），不抢焦点：浮层绝不能把用户正在打字的窗口顶掉。
pub fn show(name: &str) -> Result<(), String> {
    ensure_window(name)?.show();
    Ok(())
}

/// 隐藏；窗口没开过就什么都不做（绝不建窗）。
pub fn hide(name: &str) {
    if let Some(w) = open_ref(canonical_window(name)) {
        w.hide();
    }
    // 隐藏也算空闲的开始（最后一个可见窗口藏起来后计时）
    schedule_idle_quit();
}

/// 关闭；窗口没开过就什么都不做（绝不建窗）。
pub fn close(name: &str) {
    let name = canonical_window(name);
    if let Some(w) = open_ref(name) {
        w.close();
        forget(name);
    }
}

/// 显示并聚焦（必要时创建）。
pub fn activate(name: &str) -> Result<(), String> {
    ensure_window(name)?.focus();
    Ok(())
}

/// 改内容尺寸（`hud_set_size_no_flash`）。
pub fn set_size(name: &str, width: f32, height: f32) -> Result<(), String> {
    use nsh_core::desktop::WindowFrame;
    let w = ensure_window(name)?;
    w.set_bounds(WindowFrame {
        width: Some(px(width)),
        height: Some(px(height)),
        ..WindowFrame::default()
    });
    Ok(())
}

/// 统一执行一次窗口动作（引擎 `/qxf/window/action`、本地按钮都走这里）：
/// hide / close 绝不隐式创建窗口；show / toggle / activate 会创建；浮层永不 focus。
pub fn apply_action(window: &str, action: &str) -> Result<(), String> {
    let name = canonical_window(window);
    match action {
        "hide" => hide(name),
        "close" => close(name),
        "activate" => activate(name)?,
        "show" => {
            let w = ensure_window(name)?;
            w.show();
            if !is_overlay(name) {
                w.focus();
            }
        }
        "toggle" => {
            if is_visible(name) {
                hide(name);
            } else {
                apply_action(name, "show")?;
            }
        }
        other => return Err(tr_format("未知窗口操作 {}", &[other])),
    }
    Ok(())
}

/// 启动窗口：`CK_WINDOW` 环境变量，其次 `--window=<name>`，默认 preferences（同旧版）。
pub fn startup_window() -> String {
    if let Ok(w) = std::env::var("CK_WINDOW") {
        return w;
    }
    std::env::args()
        .find(|a| a.starts_with("--window="))
        .map(|a| a["--window=".len()..].to_owned())
        .unwrap_or_else(|| "preferences".to_owned())
}

/// 应用启动时打开启动窗口（浮层不 focus）。
pub fn open_startup(startup: &str) -> Result<(), String> {
    let name = canonical_window(startup);
    if spec(name).is_none() {
        log::warn!("未知启动窗口 {startup}，改开 preferences");
        return apply_action("preferences", "show");
    }
    apply_action(name, "show")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_window_has_a_spec_and_content() {
        for name in [
            "preferences", "cheat-sheet", "edit-keymap", "clipboard", "app-info", "hud", "toast",
            "keyboard-map", "command-pad", "ipc-debug", "which-key", "apps",
        ] {
            assert_eq!(spec(name).unwrap().name, name);
            // 内容函数可调用（不渲染）
            let _: fn() -> AnyElement = content(name);
        }
        assert!(spec("nope").is_none());
    }

    #[test]
    fn pascal_case_labels_are_canonicalized() {
        assert_eq!(canonical_window("CheatSheet"), "cheat-sheet");
        assert_eq!(canonical_window("AppInfo"), "app-info");
        assert_eq!(spec("CommandPad").unwrap().kind, WindowKind::Popup);
    }

    #[test]
    fn command_pad_keeps_open_when_it_loses_focus() {
        // Popup 默认 close on blur（像菜单）；旧版命令面板点别的应用不关 → 显式关掉，Escape 照旧
        let spec = spec("command-pad").unwrap();
        let attrs = WindowAttributes::resolve(spec.kind, &(spec.attributes)());
        assert_eq!(attrs.close_on_blur, Some(false));
        assert_eq!(attrs.close_on_escape, Some(true));
        // 其余窗口不改 Popup 的默认值（没有别的 Popup）
        for other in WINDOWS.iter().filter(|w| w.name != "command-pad") {
            assert_ne!(other.kind, WindowKind::Popup, "{}", other.name);
        }
    }

    #[test]
    fn overlays_are_non_focusing_kinds() {
        for name in ["hud", "toast", "which-key"] {
            assert_eq!(spec(name).unwrap().kind, WindowKind::Overlay, "{name}");
            assert!(is_overlay(name));
        }
        // 速查表是浮动面板，显示时同样不激活
        let attrs = WindowAttributes::resolve(spec("cheat-sheet").unwrap().kind, &(spec("cheat-sheet").unwrap().attributes)());
        assert_eq!(attrs.activate, Some(false));
        assert_eq!(attrs.level, Some(WindowLevel::Floating));
        // which-key 的 box-none 叠在 Overlay 默认值上
        let which = WindowAttributes::resolve(spec("which-key").unwrap().kind, &(spec("which-key").unwrap().attributes)());
        assert_eq!(which.pointer_events, Some(WindowPointerEvents::BoxNone));
        assert_eq!(which.transparent, Some(true));
        assert_eq!(which.focusable, Some(false));
        assert_eq!(which.activate, Some(false));
        assert!(which.passes_pointer());
        // 只有 which-key 居中：hud / toast 的位置留给引擎 / 系统
        assert!(spec("which-key").unwrap().center);
        assert!(!spec("hud").unwrap().center);
        assert!(!spec("toast").unwrap().center);
    }

    #[test]
    fn titles_follow_locale() {
        assert_eq!(window_title("preferences", "zh-CN"), "快键 QuickCaps 偏好设置");
        assert_eq!(window_title("Preferences", "en-US"), "QuickCaps Preferences");
        assert_eq!(window_title("hud", "en-US"), "HUD");
        assert_eq!(window_title("nope", "zh-CN"), "快键 QuickCaps");
    }

    #[test]
    fn idle_decision_follows_visible_then_open_windows() {
        assert_eq!(decide_idle(1, 3), IdleDecision::Keep, "有可见窗口就留着");
        assert_eq!(decide_idle(0, 0), IdleDecision::Quit, "一个窗口都没有就退");
        assert_eq!(decide_idle(0, 2), IdleDecision::WaitForHidden, "只剩隐藏的浮层再等等");
        if std::env::var("CK_UI_IDLE_SECS").is_err() {
            assert_eq!(idle_secs(), Duration::from_secs(DEFAULT_IDLE_SECS));
        }
        if std::env::var("CK_UI_HIDDEN_IDLE_SECS").is_err() {
            assert_eq!(hidden_extra_secs(), Duration::from_secs(DEFAULT_HIDDEN_EXTRA_SECS));
        }
    }


    #[test]
    fn unknown_actions_are_refused() {
        assert_eq!(
            apply_action("hud", "explode").unwrap_err(),
            "未知窗口操作 explode"
        );
        // hide / close 对没开过的窗口什么都不做，也不报错
        assert_eq!(apply_action("hud", "hide"), Ok(()));
        assert_eq!(apply_action("toast", "close"), Ok(()));
        assert!(open_names().is_empty(), "hide/close 绝不建窗");
    }
}

/// 空闲退出循环的 headless 测试：手动时钟推时间，原子量代替真实窗口状态，一个测试顺序跑三个场景
/// （headless 引擎在自己的线程上跑，thread_local 测试线程读不到；进程级状态并行会互相干扰）。
#[cfg(test)]
mod idle_tests {
    use super::*;
    use nsh_core::time::Clock;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    static VISIBLE: AtomicUsize = AtomicUsize::new(0);
    static OPEN_COUNT: AtomicUsize = AtomicUsize::new(0);
    static CLOSED_ALL: AtomicBool = AtomicBool::new(false);

    /// 测试里的计时：NSH 的 timer（headless 手动时钟靠 run_for 推进）。
    fn headless_sleep(after: Duration) -> Option<tokio::sync::oneshot::Receiver<()>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        spawn(async move {
            timer(after).await;
            let _ = tx.send(());
        });
        Some(rx)
    }

    /// 根组件：起循环（自己的 channel，不碰进程级的那个），再模拟一次「窗口被关掉 / 隐藏」的请求。
    #[component]
    pub fn IdleHost() -> impl IntoElement {
        let (tx, rx) = mpsc::unbounded_channel::<()>();
        spawn(idle_loop(
            rx,
            headless_sleep,
            || (Duration::from_secs(3), Duration::from_secs(4)),
            || (VISIBLE.load(Ordering::Relaxed), OPEN_COUNT.load(Ordering::Relaxed)),
            || CLOSED_ALL.store(true, Ordering::Relaxed),
        ));
        let _ = tx.send(());
        view()
    }

    fn reset(visible: usize, open: usize) -> nsh_testing::Headless {
        QUITTING.store(false, Ordering::Relaxed);
        CLOSED_ALL.store(false, Ordering::Relaxed);
        VISIBLE.store(visible, Ordering::Relaxed);
        OPEN_COUNT.store(open, Ordering::Relaxed);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<IdleHost>());
        config.clock = Clock::manual(std::time::SystemTime::now()).with_frames();
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    // 任务首次被轮询的时刻 r 不固定（挂载时或第一次 run_for 末尾，r ∈ [0, 2]）：idle 在 r+3 ∈ [3, 5] 到点，
    // extra 在 r+7 ∈ [7, 9] 到点。断言只卡在这些区间之外。
    #[test]
    fn idle_loop_quits_waits_or_keeps_by_window_state_headless() {
        // 1. 一个窗口都没有：时限前不退，过后退，不用关窗口
        let mut app = reset(0, 0);
        app.run_for(Duration::from_secs(2)).expect("推进 2 秒");
        assert!(!quitting(), "还没到 3 秒时限");
        app.run_for(Duration::from_secs(10)).expect("推过时限");
        assert!(quitting(), "没有窗口：到点退出");
        assert!(!CLOSED_ALL.load(Ordering::Relaxed), "没有窗口就不用关");
        drop(app);

        // 2. 只剩隐藏窗口：进入额外等待不退；过了 extra 才关掉它们并退出
        let mut app = reset(0, 1);
        app.run_for(Duration::from_secs(2)).expect("推进 2 秒");
        app.run_for(Duration::from_secs(4)).expect("推进到 6 秒：已进入额外等待，还没到 extra");
        assert!(!quitting(), "只剩隐藏窗口：额外等待中，不退");
        assert!(!CLOSED_ALL.load(Ordering::Relaxed), "还没关窗口");
        app.run_for(Duration::from_secs(5)).expect("推到 11 秒：过了 extra");
        assert!(quitting(), "额外等待到点退出");
        assert!(CLOSED_ALL.load(Ordering::Relaxed), "退出前关掉隐藏的窗口");
        drop(app);

        // 3. 额外等待期间有窗口显示出来：作罢
        let mut app = reset(0, 1);
        app.run_for(Duration::from_secs(2)).expect("推进 2 秒");
        app.run_for(Duration::from_secs(4)).expect("推进到 6 秒：已进入额外等待");
        assert!(!quitting());
        VISIBLE.store(1, Ordering::Relaxed);
        app.run_for(Duration::from_secs(5)).expect("推过 extra");
        assert!(!quitting(), "有窗口可见就不退");
        assert!(!CLOSED_ALL.load(Ordering::Relaxed), "也不关窗口");
    }
}
