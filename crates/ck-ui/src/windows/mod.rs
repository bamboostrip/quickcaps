//! 12 个窗口的注册表：每个窗口的 NSH `WindowKind` / 默认尺寸 / 属性，以及 show / hide / toggle / close / activate。
//! 语义与旧版 `apply_window_action` 基本一致：hide / close 绝不隐式建窗；show / toggle / activate 会；
//! 四个快捷面板（速查表 / 键盘图 / 命令面板 / 剪贴板）互斥，且 toggle 按「可见且前台 → 隐藏，
//! 可见但不在前台 → 提到最前，未显示 → 显示」处理；重复 show 已在前台的面板不再重新聚焦或起线程。
//! 浮层（hud / toast / which-key）显示时绝不抢焦点；速查表 / 剪贴板 / 键盘图显示后会聚焦，
//! 这样搜索框能直接输入、Escape 能收到（否则按键落在前台应用里，面板关不掉）。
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
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tokio::sync::mpsc;

use nsh_core::{
    desktop::{
        TitleBarControls, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrameStyle,
        WindowKind, WindowLevel, WindowPointerEvents, WindowPosition,
    },
    element::desktop::{Window, WindowRef, open_window, quit, window},
    geometry::{px, size},
    keymap::When,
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

/// 自绘标题栏的小窗（速查表 / 剪贴板 / 键盘图 / 编辑键位 / 关于）：
/// 去掉系统标题栏与边框，窗口透明，由内层圆角卡片自己画标题和关闭按钮，
/// 避免「系统标题栏 + 内层标题栏」两套关闭按钮重复。
fn inner_chrome() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.frame = Some(WindowFrameStyle::None);
    attributes.transparent = Some(true);
    // 无边框窗口不可拖拽边缘调整大小；这些都是固定布局的小窗，直接关掉缩放和最大化。
    attributes.resizable = Some(false);
    attributes.maximizable = Some(false);
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.controls = TitleBarControls::App;
    attributes.title_bar = Some(bar);
    attributes
}

/// 自绘标题栏 + 任务栏按钮的浮动面板。
fn panel_in_taskbar() -> WindowAttributes {
    let mut attributes = inner_chrome();
    attributes.taskbar = Some(true);
    // Panel 默认 close_on_escape = false；速查表 / 剪贴板 / 键盘图都要能按 Esc 收起。
    attributes.close_on_escape = Some(true);
    attributes
}

/// 编辑键位：普通窗口级别，但自绘标题栏。
fn compact_window() -> WindowAttributes {
    inner_chrome()
}

/// 关于框：浮在普通窗口之上（旧版 always_on_top）+ 自绘标题栏。
fn about_box() -> WindowAttributes {
    let mut attributes = inner_chrome();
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
    // 卡片是圆角的：窗口本身透明，圆角外才不会被系统刷成白底直角（Popup 默认不透明）。
    attributes.transparent = Some(true);
    attributes
}

/// 全部窗口。顺序即 `open_names()` 的顺序。
pub const WINDOWS: &[WindowSpec] = &[
    WindowSpec { name: "preferences", kind: WindowKind::Normal, width: 1000.0, height: 700.0, attributes: plain, center: true },
    WindowSpec { name: "cheat-sheet", kind: WindowKind::Panel, width: 860.0, height: 620.0, attributes: panel_in_taskbar, center: true },
    WindowSpec { name: "edit-keymap", kind: WindowKind::Normal, width: 760.0, height: 640.0, attributes: compact_window, center: true },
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
        "Clipboard" => "clipboard",
        "AppInfo" => "app-info",
        "Hud" => "hud",
        "Toast" => "toast",
        "KeyboardMap" => "keyboard-map",
        "CommandPad" => "command-pad",
        "IpcDebug" => "ipc-debug",
        "Apps" => "apps",
        "WhichKey" => "which-key",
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

/// 浮层窗口（HUD / toast / which-key）显示时不抢焦点（同旧版）。
/// 速查表虽然是 Panel，但和剪贴板 / 键盘图一样要能接收键盘（搜索、Escape），所以不在这里。
pub fn is_overlay(name: &str) -> bool {
    matches!(canonical_window(name), "hud" | "toast" | "which-key")
}

/// 四个互斥的快捷面板：任何时候最多显示其中一个。
pub const PANEL_WINDOWS: &[&str] = &["cheat-sheet", "keyboard-map", "command-pad", "clipboard"];

/// `name` 是否属于四个快捷面板。
pub fn is_panel(name: &str) -> bool {
    PANEL_WINDOWS.contains(&canonical_window(name))
}

/// 面板窗口动作解析后的实际效果（纯逻辑，便于单测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelResolution {
    /// 本来就在前台且要 show：已满足，只需保证别的面板隐藏。
    Noop,
    /// 未显示：创建/显示并聚焦。
    Show,
    /// 已显示但不在前台：提到最前并聚焦，不重新显示/重建。
    Raise,
    /// 已显示且在前台：收起。
    Hide,
}

/// 解析面板动作。`visible` / `focused` 是动作前的窗口状态。
/// - `toggle`：可见且前台 → 隐藏；可见不在前台 → 置前；未显示 → 显示。
/// - `show` / `activate`：只显示/置前，不因已在前台而隐藏。
pub fn resolve_panel_action(action: &str, visible: bool, focused: bool) -> Option<PanelResolution> {
    match action {
        "toggle" => Some(if visible {
            if focused { PanelResolution::Hide } else { PanelResolution::Raise }
        } else {
            PanelResolution::Show
        }),
        "show" => Some(if !visible {
            PanelResolution::Show
        } else if focused {
            PanelResolution::Noop
        } else {
            PanelResolution::Raise
        }),
        "activate" => Some(if visible { PanelResolution::Raise } else { PanelResolution::Show }),
        _ => None,
    }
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
            if change.open {
                schedule_round_region(name);
                schedule_force_foreground(name);
            } else {
                log::info!("窗口已关闭: {name} ({:?})", change.reason);
                forget(name);
            }
        })
        .content(content(name));
    if spec.center {
        w = w.default_position(WindowPosition::Center);
    } else if spec.name == "toast" {
        // 引擎的原生 toast 走右下角；回落到界面 toast 时也放在右下角，而不是平台默认的左上角 (7,0)。
        w = w.default_position(toast_position());
    }
    w
}

/// 回落 toast 的默认位置：主显示器工作区右下角，留 16pt 边距（逻辑像素）。
#[cfg(windows)]
fn toast_position() -> WindowPosition {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut rect = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            (&mut rect as *mut RECT).cast(),
            0,
        )
    };
    let dpi = unsafe { GetDpiForSystem() };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    if ok == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return WindowPosition::Center;
    }
    let right = rect.right as f32 / scale;
    let bottom = rect.bottom as f32 / scale;
    WindowPosition::At(Point::new(
        px((right - 360.0 - 16.0).max(0.0)),
        px((bottom - 84.0 - 16.0).max(0.0)),
    ))
}

#[cfg(not(windows))]
fn toast_position() -> WindowPosition {
    WindowPosition::Center
}

/// 小窗窗口区域圆角半径（pt）：略小于卡片圆角（14），让窗口裁剪切在卡片圆角边框的外侧，
/// 既保留卡片边框的抗锯齿，又把窗口本身的直角底裁掉。
const WINDOW_RADIUS: f32 = 12.0;

#[cfg(windows)]
thread_local! {
    /// 最近一次给窗口设置的圆角区域 (像素宽, 像素高, 半径)。
    static ROUND_REGIONS: RefCell<HashMap<String, (i32, i32, i32)>> = RefCell::new(HashMap::new());
}

/// 把自绘标题栏小窗的窗口区域裁成圆角。
///
/// 透明合成能露出圆角外的桌面，但少数渲染/回退环境里窗口仍会刷出矩形底色；用
/// SetWindowRgn 按卡片圆角直接裁窗口，从根上不会再露出直角。只在窗口打开、再次显示
/// 或像素尺寸/DPI 变化时重设，拖拽移动期间不会反复设置。
fn inner_chrome_window(name: &str) -> bool {
    matches!(
        canonical_window(name),
        "cheat-sheet" | "clipboard" | "keyboard-map" | "command-pad" | "edit-keymap" | "app-info"
    )
}

/// 这些面板显示后必须拿到前台键盘焦点：搜索框要能直接输入，Esc / 方向键要能收到。
fn focuses_on_show(name: &str) -> bool {
    matches!(
        canonical_window(name),
        "cheat-sheet" | "keyboard-map" | "clipboard" | "command-pad"
    )
}

/// 面板显示后强制置前（后台线程补一次）。
///
/// NSH 的 `WindowRef::focus()` 只调用 `SetForegroundWindow`；UI 进程是引擎刚拉起的后台进程，
/// Windows 前台锁会拒绝它（实测首次 `show-window` 后 `GetForegroundWindow()` 仍不是面板，
/// 于是 Esc 落在别的应用里）。这里照 `ck-engine` 的 `force_foreground` 做法：
/// 临时 AttachThreadInput 到当前前台线程再 SetForegroundWindow，成功后 Detach。
fn schedule_force_foreground(name: &'static str) {
    if !focuses_on_show(name) {
        return;
    }
    // 同一窗口一次只允许一个置前线程：反复 show / toggle 时不再堆积 OS 线程
    // （原先每次 show 都 spawn 一个，快速连按会把 UI 线程拖死）。
    static IN_FLIGHT: once_cell::sync::Lazy<parking_lot::Mutex<HashSet<&'static str>>> =
        once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(HashSet::new()));
    if !IN_FLIGHT.lock().insert(name) {
        return;
    }
    struct ClearOnExit(&'static str);
    impl Drop for ClearOnExit {
        fn drop(&mut self) {
            IN_FLIGHT.lock().remove(self.0);
        }
    }
    std::thread::spawn(move || {
        let _clear = ClearOnExit(name);
        // UI 进程刚被拉起时窗口要过一会儿才可见：最多等 3 秒。
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(30));
            if force_foreground_named(name) {
                break;
            }
        }
    });
}

#[cfg(windows)]
fn force_foreground_named(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, SetForegroundWindow,
    };

    struct Ctx<'a> {
        pid: u32,
        titles: &'a [String],
        hwnd: HWND,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != ctx.pid || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut buf = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        if ctx.titles.iter().any(|t| t == &title) {
            ctx.hwnd = hwnd;
            return 0;
        }
        1
    }

    let titles = vec![
        window_title(name, "zh-CN").to_owned(),
        window_title(name, "en-US").to_owned(),
    ];
    let mut ctx = Ctx { pid: std::process::id(), titles: &titles, hwnd: std::ptr::null_mut() };
    unsafe {
        EnumWindows(Some(visit), &mut ctx as *mut Ctx as LPARAM);
        if ctx.hwnd.is_null() {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg == ctx.hwnd {
            return true;
        }
        let fg_tid = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let my_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(my_tid, fg_tid, 1) != 0;
        BringWindowToTop(ctx.hwnd);
        let ok = SetForegroundWindow(ctx.hwnd);
        if ok == 0 {
            let _ = SetActiveWindow(ctx.hwnd);
        }
        if attached {
            AttachThreadInput(my_tid, fg_tid, 0);
        }
        ok != 0 || GetForegroundWindow() == ctx.hwnd
    }
}

#[cfg(not(windows))]
fn force_foreground_named(_name: &str) -> bool {
    true
}

/// 小窗刚显示时原生窗口可能还没建好：后台短轮询补设圆角区域（每 40ms 一次，最多 1 秒）。
fn schedule_round_region(name: &'static str) {
    if !inner_chrome_window(name) {
        return;
    }
    // 同一窗口一次只允许一个圆角线程：反复显示/隐藏不再堆积线程。
    static IN_FLIGHT: once_cell::sync::Lazy<parking_lot::Mutex<HashSet<&'static str>>> =
        once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(HashSet::new()));
    if !IN_FLIGHT.lock().insert(name) {
        return;
    }
    struct ClearOnExit(&'static str);
    impl Drop for ClearOnExit {
        fn drop(&mut self) {
            IN_FLIGHT.lock().remove(self.0);
        }
    }
    std::thread::spawn(move || {
        let _clear = ClearOnExit(name);
        for _ in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            if apply_round_region(name) {
                break;
            }
        }
    });
}

#[cfg(windows)]
fn apply_round_region(name: &str) -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    };

    struct Ctx<'a> {
        pid: u32,
        titles: &'a [String],
        radius_pt: f32,
        found: std::cell::Cell<bool>,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &*(lparam as *const Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != ctx.pid {
            return 1;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        if !ctx.titles.iter().any(|t| t == &title) {
            return 1;
        }
        ctx.found.set(true);
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let r = ((ctx.radius_pt * scale).round() as i32).clamp(0, w.min(h) / 2);
        let same = ROUND_REGIONS.with(|regions| regions.borrow().get(&title).copied() == Some((w, h, r)));
        if !same {
            let region = unsafe { CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2) };
            if !region.is_null() {
                let ok = unsafe { SetWindowRgn(hwnd, region, 1) };
                if ok == 0 {
                    unsafe { DeleteObject(region as *mut c_void) };
                } else {
                    ROUND_REGIONS.with(|regions| {
                        regions.borrow_mut().insert(title.clone(), (w, h, r));
                    });
                }
            }
        }
        0
    }

    let pid = std::process::id();
    let titles = vec![
        window_title(name, "zh-CN").to_owned(),
        window_title(name, "en-US").to_owned(),
    ];
    let ctx = Ctx { pid, titles: &titles, radius_pt: WINDOW_RADIUS, found: std::cell::Cell::new(false) };
    unsafe {
        EnumWindows(Some(visit), &ctx as *const Ctx as LPARAM);
    }
    ctx.found.get()
}

#[cfg(not(windows))]
fn apply_round_region(_name: &str) -> bool {
    true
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
        // 合并已排队的请求：以最后（最新）一次窗口活动为准重新计时。
        while requests.try_recv().is_ok() {}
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
        // 等待期间又有窗口显示/隐藏/关闭：旧计时作废，从头再等一个完整时限。
        if requests.try_recv().is_ok() {
            continue;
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
                if requests.try_recv().is_ok() {
                    continue;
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

/// 窗口现在是否持有键盘焦点（未打开 / 平台尚未报告 → false）。
pub fn is_focused(name: &str) -> bool {
    open_ref(canonical_window(name))
        .and_then(|w| w.state())
        .is_some_and(|s| s.focused)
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
            // 小窗的圆角区域在首次显示和像素尺寸/DPI 变化（换显示器）时重设。
            if inner_chrome_window(spec.name) {
                let wname = spec.name;
                w.on_display_change(move |_| {
                    schedule_round_region(wname);
                });
            }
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
    let name = canonical_window(name);
    if name == "command-pad" && !is_visible(name) {
        command_pad::capture_prev("command-pad");
    }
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
/// 四个快捷面板互斥；面板的 toggle / show / activate 走 [`resolve_panel_action`]。
pub fn apply_action(window: &str, action: &str) -> Result<(), String> {
    let name = canonical_window(window);
    // 隐藏 / 关闭：面板不在这里解析 toggle，避免 command-pad 的 hide_pad → apply_action(hide) 递归。
    match action {
        "hide" => {
            if name == "command-pad" {
                command_pad::forget_prev();
            }
            hide(name);
            return Ok(());
        }
        "close" => {
            if name == "command-pad" {
                command_pad::forget_prev();
            }
            close(name);
            return Ok(());
        }
        _ => {}
    }
    if is_panel(name) {
        if let Some(resolution) = resolve_panel_action(action, is_visible(name), is_focused(name)) {
            return apply_panel(name, resolution);
        }
    }
    match action {
        "activate" => activate(name)?,
        "show" => show_non_panel(name)?,
        "toggle" => {
            if is_visible(name) {
                hide(name);
            } else {
                show_non_panel(name)?;
            }
        }
        other => return Err(tr_format("未知窗口操作 {}", &[other])),
    }
    Ok(())
}

/// 面板的显示/置前/隐藏（见 [`resolve_panel_action`]）。
fn apply_panel(name: &str, resolution: PanelResolution) -> Result<(), String> {
    let name = spec(name)
        .map(|s| s.name)
        .ok_or_else(|| tr_format("未知窗口 {}", &[name]))?;
    match resolution {
        PanelResolution::Hide => {
            if name == "command-pad" {
                // 与 Escape / 关闭按钮同一路径：还原前窗焦点并清空搜索词。
                command_pad::hide_pad();
            } else {
                hide(name);
            }
            Ok(())
        }
        PanelResolution::Noop => {
            hide_other_panels(name);
            Ok(())
        }
        PanelResolution::Show | PanelResolution::Raise => {
            // 命令面板从隐藏状态显示时，先记下当前持焦点的 QuickCaps 窗口（要在隐藏别的面板之前）。
            if name == "command-pad" && !is_visible(name) {
                command_pad::capture_prev("command-pad");
            }
            // 四个快捷面板互斥：先收起其它面板，再显示/置前目标。
            hide_other_panels(name);
            let w = ensure_window(name)?;
            if resolution == PanelResolution::Show {
                w.show();
                schedule_round_region(name);
            }
            w.focus();
            schedule_force_foreground(name);
            Ok(())
        }
    }
}

/// 收起除 `keep` 以外的可见面板（互斥）。
fn hide_other_panels(keep: &str) {
    for &other in PANEL_WINDOWS {
        if other == keep || !is_visible(other) {
            continue;
        }
        if other == "command-pad" {
            // 被别的面板顶掉时不还原前窗焦点（否则会把刚隐藏的面板又 focus 回来）。
            command_pad::forget_prev();
        }
        hide(other);
    }
}

/// 非面板窗口的 show：没显示才 show + 重设圆角；已显示但没焦点才 focus。
/// 已在前台时什么都不做——反复调用不会重复聚焦或创建置前线程。
fn show_non_panel(name: &str) -> Result<(), String> {
    let name = spec(name)
        .map(|s| s.name)
        .ok_or_else(|| tr_format("未知窗口 {}", &[name]))?;
    let visible = is_visible(name);
    let focused = is_focused(name);
    let w = ensure_window(name)?;
    if !visible {
        w.show();
        schedule_round_region(name);
    }
    if !is_overlay(name) && (!visible || !focused) {
        w.focus();
        schedule_force_foreground(name);
    }
    Ok(())
}

/// 让 `name` 窗口在按 Escape 时隐藏（不是销毁：下次 show 复用）。
///
/// 用应用键位表 + `When::Always`：搜索框聚焦时 Escape 会被原生 Input 吃掉，
/// 窗口级的 closeOnEscape 收不到；Always 的绑定早于输入框处理，和命令面板同一套做法。
pub fn bind_escape_to_hide(name: &'static str) {
    let keys = KeyOptions { when: When::Always, ..KeyOptions::default() };
    on_key_with("escape", keys, move |_: &str| {
        log::info!("Escape 隐藏窗口: {name}");
        hide(name);
    });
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
        assert_eq!(canonical_window("Clipboard"), "clipboard");
        assert_eq!(canonical_window("KeyboardMap"), "keyboard-map");
        assert_eq!(canonical_window("IpcDebug"), "ipc-debug");
        assert_eq!(canonical_window("Apps"), "apps");
        assert_eq!(canonical_window("WhichKey"), "which-key");
        assert_eq!(spec("CommandPad").unwrap().kind, WindowKind::Popup);
        assert_eq!(spec("Apps").unwrap().name, "apps");
    }

    #[test]
    fn command_pad_keeps_open_when_it_loses_focus() {
        // Popup 默认 close on blur（像菜单）；旧版命令面板点别的应用不关 → 显式关掉，Escape 照旧
        let spec = spec("command-pad").unwrap();
        let attrs = WindowAttributes::resolve(spec.kind, &(spec.attributes)());
        assert_eq!(attrs.close_on_blur, Some(false));
        assert_eq!(attrs.close_on_escape, Some(true));
        // 卡片圆角外不能露出窗口白底直角：Popup 要透明，并参与窗口区域裁剪
        assert_eq!(attrs.transparent, Some(true));
        assert!(inner_chrome_window("command-pad"));
        // 其余窗口不改 Popup 的默认值（没有别的 Popup）
        for other in WINDOWS.iter().filter(|w| w.name != "command-pad") {
            assert_ne!(other.kind, WindowKind::Popup, "{}", other.name);
        }
    }

    #[test]
    fn panels_close_on_escape() {
        // Panel 的默认 close_on_escape 是 false；速查表 / 剪贴板 / 键盘图显式打开
        for name in ["cheat-sheet", "clipboard", "keyboard-map"] {
            let spec = spec(name).unwrap();
            let attrs = WindowAttributes::resolve(spec.kind, &(spec.attributes)());
            assert_eq!(attrs.close_on_escape, Some(true), "{name}");
        }
    }

    #[test]
    fn keyboard_panels_take_focus_but_overlays_do_not() {
        for name in ["cheat-sheet", "keyboard-map", "clipboard", "command-pad"] {
            assert!(focuses_on_show(name), "{name}");
        }
        for name in ["hud", "toast", "which-key", "preferences"] {
            assert!(!focuses_on_show(name), "{name}");
        }
    }

    #[test]
    fn panel_toggle_hides_only_when_foreground_else_raises() {
        // 再按一次：不在前台 → 先提到最前；已在前台 → 隐藏。
        assert_eq!(resolve_panel_action("toggle", false, false), Some(PanelResolution::Show));
        assert_eq!(resolve_panel_action("toggle", true, false), Some(PanelResolution::Raise));
        assert_eq!(resolve_panel_action("toggle", true, true), Some(PanelResolution::Hide));
        // 显式 show / activate 永远不隐藏：已在前台就是 Noop。
        assert_eq!(resolve_panel_action("show", false, false), Some(PanelResolution::Show));
        assert_eq!(resolve_panel_action("show", true, false), Some(PanelResolution::Raise));
        assert_eq!(resolve_panel_action("show", true, true), Some(PanelResolution::Noop));
        assert_eq!(resolve_panel_action("activate", true, true), Some(PanelResolution::Raise));
        assert_eq!(resolve_panel_action("hide", true, true), None);
        assert_eq!(resolve_panel_action("close", true, true), None);
    }

    #[test]
    fn four_quick_panels_are_mutually_exclusive_members() {
        for name in ["cheat-sheet", "keyboard-map", "command-pad", "clipboard"] {
            assert!(is_panel(name), "{name}");
        }
        for name in ["preferences", "edit-keymap", "app-info", "hud", "toast", "which-key", "apps", "ipc-debug"] {
            assert!(!is_panel(name), "{name}");
        }
        assert!(is_panel("CheatSheet") && is_panel("CommandPad") && is_panel("Clipboard") && is_panel("KeyboardMap"));
    }

    #[test]
    fn mini_windows_draw_their_own_title_bar_without_a_system_frame() {
        // 速查表 / 剪贴板 / 键盘图 / 编辑键位 / 关于：只保留内层标题与关闭按钮，窗口本身无系统标题栏。
        for name in ["cheat-sheet", "clipboard", "keyboard-map", "edit-keymap", "app-info"] {
            let spec = spec(name).unwrap();
            let attrs = WindowAttributes::resolve(spec.kind, &(spec.attributes)());
            assert_eq!(attrs.frame, Some(WindowFrameStyle::None), "{name}");
            assert_eq!(attrs.transparent, Some(true), "{name}");
            assert_eq!(attrs.resizable, Some(false), "{name}");
            let bar = attrs.title_bar.expect("title_bar");
            assert_eq!(bar.style, TitleBarStyle::Hidden, "{name}");
            assert_eq!(bar.controls, TitleBarControls::App, "{name}");
        }
        // 偏好设置 / 应用规则 / IPC 调试保留系统标题栏（页面里没有第二个关闭按钮）。
        for name in ["preferences", "apps", "ipc-debug"] {
            let spec = spec(name).unwrap();
            let attrs = WindowAttributes::resolve(spec.kind, &(spec.attributes)());
            assert_eq!(attrs.frame, Some(WindowFrameStyle::Default), "{name}");
            assert_eq!(attrs.title_bar.map(|b| b.style), Some(TitleBarStyle::Default), "{name}");
        }
    }

    #[test]
    fn overlays_are_non_focusing_kinds() {
        for name in ["hud", "toast", "which-key"] {
            assert_eq!(spec(name).unwrap().kind, WindowKind::Overlay, "{name}");
            assert!(is_overlay(name));
        }
        // 速查表是浮动面板（Panel 默认 activate:false），但显示后由 apply_action 显式 focus：
        // 搜索框要能直接输入，Escape 也要能收到
        let attrs = WindowAttributes::resolve(spec("cheat-sheet").unwrap().kind, &(spec("cheat-sheet").unwrap().attributes)());
        assert_eq!(attrs.activate, Some(false));
        assert_eq!(attrs.level, Some(WindowLevel::Floating));
        assert!(!is_overlay("cheat-sheet"));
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
