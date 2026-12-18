//! 手写 Win32 FFI（不依赖 windows crate，避免版本漂移）
// 全大写类型名是 Win32 API 原名，刻意保留以便对照头文件。
#![allow(non_snake_case, non_camel_case_types, dead_code, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicU16, Ordering};

pub type HWND = isize;
pub type HINSTANCE = isize;
pub type HICON = isize;
pub type HMENU = isize;
pub type HANDLE = isize;
pub type HOOKPROC = unsafe extern "system" fn(i32, usize, isize) -> isize;
pub type WNDPROC = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;
pub type WINEVENTPROC = unsafe extern "system" fn(isize, u32, HWND, i32, i32, u32, u32);

pub const WH_KEYBOARD_LL: i32 = 13;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
pub const WM_THEMECHANGED: u32 = 0x031A;
pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
pub const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
pub const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0003;
pub const PBT_APMRESUMESUSPEND: usize = 0x0007;
pub const WM_APP: u32 = 0x8000;
pub const TRAY_CALLBACK_MSG: u32 = WM_APP + 1;

pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const SW_RESTORE: i32 = 9;
pub const SW_SHOW: i32 = 5;
pub const SW_HIDE: i32 = 0;
/// 显示但不激活（托盘隐藏窗口用）
pub const SW_SHOWNA: i32 = 8;

pub const INPUT_KEYBOARD: u32 = 1;
pub const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
pub const KEYEVENTF_KEYUP: u32 = 0x0002;
pub const KEYEVENTF_UNICODE: u32 = 0x0004;

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_DIB: u32 = 8;
pub const CF_DIBV5: u32 = 17;
pub const CF_HDROP: u32 = 15;
pub const GMEM_MOVEABLE: u32 = 0x0002;
pub const GMEM_ZEROINIT: u32 = 0x0040;

pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const ERROR_ALREADY_EXISTS: i32 = 183;

pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;
pub const NIF_SHOWTIP: u32 = 0x0000_0080;
pub const NIM_ADD: u32 = 0x0000_0000;
pub const NIM_MODIFY: u32 = 0x0000_0001;
pub const NIM_DELETE: u32 = 0x0000_0002;
pub const NIM_SETVERSION: u32 = 0x0000_0004;
pub const NOTIFYICON_VERSION_4: u32 = 4;
pub const LR_DEFAULTCOLOR: u32 = 0x0000_0000;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_NULL: u32 = 0x0000;
pub const WM_COMMAND: u32 = 0x0111;
pub const IDI_APPLICATION: usize = 32512;

// 弹菜单：TPM_RETURNCMD 让 TrackPopupMenu 直接返回选中项 id，
// 省掉 WM_COMMAND 往返；TPM_RIGHTBUTTON 允许右键直接选中。
pub const TPM_LEFTALIGN: u32 = 0x0000;
pub const TPM_TOPALIGN: u32 = 0x0000;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;
pub const TPM_NONOTIFY: u32 = 0x0080;
pub const TPM_RETURNCMD: u32 = 0x0100;

pub const MF_STRING: u32 = 0x0000_0000;
pub const MF_SEPARATOR: u32 = 0x0000_0800;
pub const MF_GRAYED: u32 = 0x0000_0001;
pub const MF_CHECKED: u32 = 0x0000_0008;
pub const MF_DEFAULT: u32 = 0x0000_1000;
pub const MF_UNCHECKED: u32 = 0x0000_0000;

/// 任务栏重建广播（explorer 重启 / 崩溃恢复后需要重新 Shell_NotifyIcon(NIM_ADD)）
pub const TASKBAR_CREATED_MSG_NAME: &str = "TaskbarCreated";

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct MONITORINFO {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
}

#[repr(C)]
pub struct KBDLLHOOKSTRUCT {
    pub vkCode: u32,
    pub scanCode: u32,
    pub flags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: usize,
    pub lParam: isize,
    pub time: u32,
    pub pt: POINT,
    pub lPrivate: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct GUID {
    pub data: [u8; 16],
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uID: u32,
    pub uFlags: u32,
    pub uCallbackMessage: u32,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: u32,
    pub dwStateMask: u32,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: u32,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: u32,
    pub guidItem: GUID,
    pub hBalloonIcon: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYBDINPUT {
    pub wVk: u16,
    pub wScan: u16,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MOUSEINPUT {
    pub dx: i32,
    pub dy: i32,
    pub mouseData: u32,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
pub union INPUT_UNION {
    pub ki: KEYBDINPUT,
    pub mi: MOUSEINPUT,
}

#[repr(C)]
pub struct INPUT {
    pub type_: u32,
    pub u: INPUT_UNION,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: u32,
    pub lpfnWndProc: Option<WNDPROC>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: isize,
    pub hbrBackground: isize,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[link(name = "user32")]
extern "system" {
    pub fn SetWindowsHookExW(idHook: i32, lpfn: HOOKPROC, hmod: HINSTANCE, dwThreadId: u32) -> isize;
    pub fn UnhookWindowsHookEx(hhk: isize) -> i32;
    pub fn CallNextHookEx(hhk: isize, nCode: i32, wParam: usize, lParam: isize) -> isize;
    pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(msg: *const MSG) -> i32;
    pub fn DispatchMessageW(msg: *const MSG) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn PostThreadMessageW(thread_id: u32, msg: u32, w: usize, l: isize) -> i32;

    pub fn SendInput(n: u32, inputs: *const INPUT, cb: i32) -> u32;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;

    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetClassNameW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    pub fn SetForegroundWindow(hwnd: HWND) -> i32;
pub fn CreateIconFromResourceEx(
        presbits: *const u8,
        dwressize: u32,
        ficon: i32,
        dwver: u32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> isize;
pub fn DestroyIcon(hicon: isize) -> i32;
pub fn PostMessageW(hwnd: HWND, msg: u32, w: usize, l: isize) -> i32;
    pub fn SetWinEventHook(
        event_min: u32,
        event_max: u32,
        hmod: HINSTANCE,
        proc: WINEVENTPROC,
        id_process: u32,
        id_thread: u32,
        flags: u32,
    ) -> isize;
    pub fn UnhookWinEvent(h: isize) -> i32;
    pub fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    pub fn IsWindow(hwnd: HWND) -> i32;
    pub fn IsIconic(hwnd: HWND) -> i32;
    pub fn IsWindowVisible(hwnd: HWND) -> i32;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub fn MonitorFromWindow(hwnd: HWND, flags: u32) -> isize;
    pub fn GetMonitorInfoW(monitor: isize, info: *mut MONITORINFO) -> i32;
    pub fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;

    pub fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: HMENU,
        inst: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    pub fn DestroyWindow(hwnd: HWND) -> i32;
    pub fn DefWindowProcW(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
    pub fn LoadIconW(inst: HINSTANCE, name: usize) -> HICON;


    pub fn EnumClipboardFormats(format: u32) -> u32;
    pub fn OpenClipboard(hwnd: HWND) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn GetClipboardData(fmt: u32) -> HANDLE;
    pub fn SetClipboardData(fmt: u32, mem: HANDLE) -> HANDLE;
    pub fn IsClipboardFormatAvailable(fmt: u32) -> i32;
    pub fn AddClipboardFormatListener(hwnd: HWND) -> i32;
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn GetClipboardOwner() -> HWND;
    pub fn GetClipboardFormatNameW(fmt: u32, buf: *mut u16, max: i32) -> i32;
    pub fn RegisterClipboardFormatW(name: *const u16) -> u32;

    // ── 托盘右键菜单（原生 POPUP 菜单） ──
    pub fn CreatePopupMenu() -> HMENU;
    pub fn DestroyMenu(menu: HMENU) -> i32;
    pub fn AppendMenuW(menu: HMENU, flags: u32, item: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> i32;
    pub fn SetMenuDefaultItem(menu: HMENU, item: u32, by_pos: u32) -> i32;
    pub fn GetCursorPos(pt: *mut POINT) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    pub fn BringWindowToTop(hwnd: HWND) -> i32;
    pub fn SetActiveWindow(hwnd: HWND) -> HWND;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    pub fn LoadLibraryW(name: *const u16) -> HINSTANCE;
    pub fn GetProcAddress(module: HINSTANCE, name: *const u8) -> *const c_void;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GlobalAlloc(flags: u32, bytes: usize) -> HANDLE;
    pub fn GlobalSize(handle: HANDLE) -> usize;
    pub fn GlobalLock(handle: HANDLE) -> *mut c_void;
    pub fn GlobalUnlock(handle: HANDLE) -> i32;
    pub fn GlobalFree(handle: HANDLE) -> HANDLE;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    pub fn QueryFullProcessImageNameW(handle: HANDLE, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    pub fn CloseHandle(handle: HANDLE) -> i32;
    pub fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> HANDLE;
    pub fn GetLastError() -> i32;
    pub fn GetTickCount64() -> u64;
    pub fn GetCurrentThreadId() -> u32;
    pub fn Sleep(ms: u32);
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(action: u32, data: *const NOTIFYICONDATAW) -> i32;
    pub fn ShellExecuteW(
        hwnd: HWND,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> HANDLE;
}

// ───────────────────────── 工具函数 ─────────────────────────

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    from_wide(&buf[..n as usize])
}

pub fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    from_wide(&buf[..n as usize])
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

pub fn process_exe_name(pid: u32) -> String {
    let path = process_exe_path(pid);
    path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase()
}

/// 完整可执行文件路径（用于“窗口已被关掉时重新拉起”）
pub fn process_exe_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        let _ = CloseHandle(h);
        if ok == 0 {
            return String::new();
        }
        from_wide(&buf[..size as usize])
    }
}

fn is_extended(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 | 0x2D | 0x2E | 0x6F | 0x90 | 0x2C | 0x5B | 0x5C | 0x5D | 0xA3 | 0xA5
    )
}

/// 按下 / 抬起单个虚拟键
pub fn send_vk(vk: u16, down: bool) {
    let mut flags = 0u32;
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let input = INPUT {
        type_: INPUT_KEYBOARD,
        u: INPUT_UNION {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk as u32, 0) as u16 },
                dwFlags: flags,
                time: 0,
                dwExtraInfo: crate::MAGIC_EXTRA,
            },
        },
    };
    unsafe {
        let sent = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        if sent != 1 {
            let err = GetLastError();
            log::warn!(
                "SendInput 注入失败: vk=0x{vk:02x} down={down} sent={sent} GetLastError={err}"
            );
        }
    }
}

/// 输入一段文本（走 KEYEVENTF_UNICODE，不受输入法/键盘布局影响）
pub fn type_text(text: &str) {
    for unit in text.encode_utf16() {
        let down = INPUT {
            type_: INPUT_KEYBOARD,
            u: INPUT_UNION {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: crate::MAGIC_EXTRA,
                },
            },
        };
        let up = INPUT {
            type_: INPUT_KEYBOARD,
            u: INPUT_UNION {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: crate::MAGIC_EXTRA,
                },
            },
        };
        unsafe {
            SendInput(1, &down, std::mem::size_of::<INPUT>() as i32);
            SendInput(1, &up, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

pub fn is_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

// 物理修饰键状态由钩子自己维护，绝不读 GetAsyncKeyState：
// GetAsyncKeyState 同时反映 SendInput 注入的状态，`combo()` 合成 Ctrl+C 时会
// 先发修饰键 key-up；此时再去读它就会把"用户仍按住的 Alt"误判成已经松开，
// 于是 chord 少一个 alt、粘贴落错槽位；反过来残留的注入 keydown 又会让系统
// 一直认为 Alt 按下，后续字母变成 Alt+字母快捷键。
const TRACKED_MODS: [u16; 11] = [
    0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C,
];
static PHYSICAL_MOD_BITS: AtomicU16 = AtomicU16::new(0);

fn mod_index(vk: u16) -> Option<u16> {
    TRACKED_MODS.iter().position(|&x| x == vk).map(|i| i as u16)
}

/// 钩子收到的是真实键盘事件（注入事件带 MAGIC_EXTRA，在 hook_proc 开头已过滤）。
pub fn note_physical_modifier(vk: u16, down: bool) {
    let Some(bit_index) = mod_index(vk) else { return };
    let bit = 1u16 << bit_index;
    let mut cur = PHYSICAL_MOD_BITS.load(Ordering::Relaxed);
    loop {
        let next = if down { cur | bit } else { cur & !bit };
        match PHYSICAL_MOD_BITS.compare_exchange_weak(
            cur,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
}

pub fn physical_modifier_down(vk: u16) -> bool {
    mod_index(vk)
        .map(|i| PHYSICAL_MOD_BITS.load(Ordering::Relaxed) & (1u16 << i) != 0)
        .unwrap_or(false)
}

/// release_and_store_modifiers_holding：
/// 记录当前物理按住的修饰键，合成按键前先释放，结束后再恢复。
pub fn modifiers_held() -> Vec<u16> {
    TRACKED_MODS
        .iter()
        .copied()
        .filter(|&vk| physical_modifier_down(vk))
        .collect()
}

pub fn release_modifiers(mods: &[u16]) {
    for &vk in mods {
        send_vk(vk, false);
    }
}

pub fn restore_modifiers(mods: &[u16]) {
    for &vk in mods {
        // 合成期间用户可能已经松开物理键；盲发 key-down 会把 Alt 永久卡住。
        if physical_modifier_down(vk) {
            send_vk(vk, true);
        }
    }
}

/// 兜底：把所有修饰键都发一次 key-up。退出/强制解锁时调用，
/// 防止 SendInput 合成的修饰键因为没有对应 key-up 卡在系统输入状态里。
pub fn release_all_modifiers() {
    for vk in [
        0x10u16, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C,
    ] {
        send_vk(vk, false);
    }
}

/// 让原生菜单跟随应用主题（Windows 10 1809+ 的未文档化 uxtheme 导出）
/// ordinal 135 = SetPreferredAppMode，136 = FlushMenuThemes。
/// 菜单跟随 app 主题，深色下不会突兀。
pub fn set_dark_menus(dark: bool) {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    unsafe {
        let h = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if h == 0 {
            return;
        }
        let set_mode = GetProcAddress(h, 135usize as *const u8);
        let flush = GetProcAddress(h, 136usize as *const u8);
        if !set_mode.is_null() {
            let f: SetPreferredAppMode = std::mem::transmute(set_mode);
            // 2 = ForceDark，3 = ForceLight
            f(if dark { 2 } else { 3 });
        }
        if !flush.is_null() {
            let f: FlushMenuThemes = std::mem::transmute(flush);
            f();
        }
    }
}

/// 把某个窗口强行提到前台：托盘菜单必须能成为前台窗口，
/// 否则点菜单外面时菜单不会自动收起（经典“菜单关不掉”问题）。
pub fn force_foreground(hwnd: HWND) {
    unsafe {
        let fg = GetForegroundWindow();
        let fg_tid = if fg != 0 { GetWindowThreadProcessId(fg, std::ptr::null_mut()) } else { 0 };
        let my_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(my_tid, fg_tid, 1) != 0;
        BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd);
        if ok == 0 {
            // 权限链没接上时再补一次，能成就成，不成就靠菜单自己的输入捕获
            let _ = SetActiveWindow(hwnd);
        }
        if attached {
            AttachThreadInput(my_tid, fg_tid, 0);
        }
    }
}

/// 用系统默认程序打开一个路径（整串当一个参数，路径里有空格也不会被拆坏）
pub fn open_path(path: &str) {
    let p = wide(path.trim_matches('"'));
    let op = wide("open");
    unsafe {
        ShellExecuteW(0, op.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOW);
    }
}

/// 指定程序和参数打开（参数原样传，调用方自己负责引号）
pub fn open_with_args(file: &str, args: &str) {
    let f = wide(file);
    let a = wide(args);
    let op = wide("open");
    unsafe {
        ShellExecuteW(0, op.as_ptr(), f.as_ptr(), a.as_ptr(), std::ptr::null(), SW_SHOW);
    }
}

// ───────────────────────── DPI ─────────────────────────

/// 打开进程级 DPI 感知（Win10 1703+ 用 Per-Monitor V2，老系统回落到 System Aware）。
/// 不做这一步时，托盘菜单坐标和 GDI 画的 toast 在 125% / 150% 缩放下会错位、发虚。
pub fn set_dpi_aware() {
    unsafe {
        let h = LoadLibraryW(wide("user32.dll").as_ptr());
        if h != 0 {
            if let Some(f) = dll_proc(h, "SetProcessDpiAwarenessContext") {
                type FnSet = unsafe extern "system" fn(isize) -> i32;
                let f: FnSet = std::mem::transmute(f);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                if f(-4) != 0 {
                    return;
                }
            }
        }
        let h = LoadLibraryW(wide("user32.dll").as_ptr());
        if h != 0 {
            if let Some(f) = dll_proc(h, "SetProcessDPIAware") {
                type FnSet = unsafe extern "system" fn() -> i32;
                let f: FnSet = std::mem::transmute(f);
                f();
            }
        }
    }
}

/// 取窗口所在显示器的 DPI（拿不到就按 96）
/// 窗口所在显示器的工作区（已扣掉任务栏）。取不到时返回 None。
pub fn work_area_for(hwnd: HWND) -> Option<RECT> {
    const MONITOR_DEFAULTTONEAREST: u32 = 0x0000_0002;
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if mon == 0 {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        Some(info.rcWork)
    }
}

pub fn dpi_for_window(hwnd: HWND) -> u32 {
    unsafe {
        let h = LoadLibraryW(wide("user32.dll").as_ptr());
        if h != 0 {
            if let Some(f) = dll_proc(h, "GetDpiForWindow") {
                type FnGet = unsafe extern "system" fn(HWND) -> u32;
                let f: FnGet = std::mem::transmute(f);
                let dpi = f(hwnd);
                if dpi >= 48 {
                    return dpi;
                }
            }
        }
    }
    96
}

pub fn scale_for(dpi: u32) -> f32 {
    dpi as f32 / 96.0
}

unsafe fn dll_proc(module: HINSTANCE, name: &str) -> Option<*const c_void> {
    let mut buf = name.as_bytes().to_vec();
    buf.push(0);
    let p = GetProcAddress(module, buf.as_ptr());
    if p.is_null() {
        None
    } else {
        Some(p)
    }
}

pub fn shell_execute(cmd: &str) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    // 整串就是一个存在的路径（用户配置里的 "open" 动作常见写法）→ 整体打开
    if std::path::Path::new(trimmed.trim_matches('"')).exists() {
        open_path(trimmed);
        return;
    }
    // 带参数时拆成 file + params（"notepad C:\\a.txt"）
    let (file, params) = match trimmed.find(' ') {
        Some(i) => (&trimmed[..i], trimmed[i + 1..].trim()),
        None => (trimmed, ""),
    };
    open_with_args(file.trim_matches('"'), params);
}

/// 打开剪贴板并重试：其它进程（含输入法、Office）经常短暂占用剪贴板，
/// 一次失败就放弃会丢内容（图片剪贴板尤其明显）。
pub fn open_clipboard_retry() -> bool {
    unsafe {
        for i in 0..12 {
            if OpenClipboard(0) != 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(if i < 4 { 10 } else { 25 }));
        }
    }
    false
}

/// 列出当前剪贴板里可用的标准格式（调试用）
pub fn clipboard_formats() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        if !open_clipboard_retry() {
            return out;
        }
        let mut fmt = 0u32;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            out.push(fmt);
        }
        let _ = CloseClipboard();
    }
    out
}

pub fn clipboard_get_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        if !open_clipboard_retry() {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        if h == 0 {
            let _ = CloseClipboard();
            return None;
        }
        let ptr = GlobalLock(h) as *const u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
            if len > 10_000_000 {
                break;
            }
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(h);
        let _ = CloseClipboard();
        Some(text)
    }
}

pub fn clipboard_set_text(text: &str) -> bool {
    unsafe {
        if !open_clipboard_retry() {
            return false;
        }
        let _ = EmptyClipboard();
        let data: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = data.len() * 2;
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if mem != 0 {
            let dst = GlobalLock(mem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
                let _ = GlobalUnlock(mem);
                SetClipboardData(CF_UNICODETEXT, mem);
            }
        }
        let _ = CloseClipboard();
        true
    }
}

// ───────────────── 图片剪贴板 ─────────────────

/// 把剪贴板里的 CF_DIB 包装成完整 BMP 文件字节（交给 image crate 解码）
/// 读剪贴板里的 DIB（CF_DIB / CF_DIBV5 都试）并包成 BMP 文件字节。
/// 换算逻辑在 `crate::dib::dib_to_bmp`，那里有单测覆盖调色板 / BI_BITFIELDS / V5 头。
pub fn clipboard_dib_bmp() -> Option<Vec<u8>> {
    for fmt in [CF_DIB, CF_DIBV5] {
        if let Some(dib) = read_clipboard_blob(fmt) {
            match crate::dib::dib_to_bmp(&dib) {
                Some(bmp) => return Some(bmp),
                None => log::debug!("DIB(fmt={fmt}) 头部不可识别，尝试下一种格式"),
            }
        }
    }
    None
}

/// 取某个剪贴板格式的原始字节（GlobalSize + GlobalLock 拷贝一份再关剪贴板）
fn read_clipboard_blob(fmt: u32) -> Option<Vec<u8>> {
    if unsafe { IsClipboardFormatAvailable(fmt) } == 0 {
        return None;
    }
    if !open_clipboard_retry() {
        return None;
    }
    unsafe {
        let h = GetClipboardData(fmt);
        if h == 0 {
            let _ = CloseClipboard();
            return None;
        }
        let size = GlobalSize(h);
        let ptr = GlobalLock(h) as *const u8;
        let out = if ptr.is_null() || size == 0 {
            None
        } else {
            Some(std::slice::from_raw_parts(ptr, size).to_vec())
        };
        if !ptr.is_null() {
            let _ = GlobalUnlock(h);
        }
        let _ = CloseClipboard();
        out
    }
}

/// 把文件路径列表写进剪贴板（CF_HDROP），在资源管理器里可以直接粘贴回来。
/// 以前「文件」类型的历史只会把路径拼成文本塞回去，粘出来是一串字。
pub fn clipboard_set_files(paths: &[String]) -> bool {
    if paths.is_empty() {
        return false;
    }
    // DROPFILES(20 字节) + 双 null 结尾的 UTF-16 路径串
    let mut names: Vec<u16> = Vec::new();
    for p in paths {
        names.extend(p.encode_utf16());
        names.push(0);
    }
    names.push(0);
    let header = 20usize;
    let total = header + names.len() * 2;
    unsafe {
        if !open_clipboard_retry() {
            return false;
        }
        let _ = EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, total);
        if h == 0 {
            let _ = CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(h) as *mut u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        // DROPFILES { pFiles: u32, pt: POINT, fNC: i32, fWide: i32 }
        let dropfiles = ptr as *mut u32;
        std::ptr::write_unaligned(dropfiles, header as u32);
        std::ptr::write_unaligned(dropfiles.add(1), 0); // pt.x
        std::ptr::write_unaligned(dropfiles.add(2), 0); // pt.y
        std::ptr::write_unaligned(dropfiles.add(3), 0); // fNC
        std::ptr::write_unaligned(dropfiles.add(4), 1); // fWide = TRUE
        std::ptr::copy_nonoverlapping(names.as_ptr() as *const u8, ptr.add(header), names.len() * 2);
        let _ = GlobalUnlock(h);
        let ok = SetClipboardData(CF_HDROP, h) != 0;
        log::debug!("CF_HDROP: total={total} ok={ok}");
        let _ = CloseClipboard();
        ok
    }
}

/// 把 RGBA 写进剪贴板（CF_DIB，32 位自下而上 BGRA）
pub fn clipboard_set_image_rgba(w: u32, h: u32, rgba: &[u8]) -> bool {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return false;
    }
    unsafe {
        if !open_clipboard_retry() {
            return false;
        }
        let _ = EmptyClipboard();
        let header = 40usize;
        let pixels = (w * h * 4) as usize;
        let total = header + pixels;
        let mem = GlobalAlloc(GMEM_MOVEABLE, total);
        if mem == 0 {
            let _ = CloseClipboard();
            return false;
        }
        let base = GlobalLock(mem) as *mut u8;
        if base.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        let mut bih = [0u8; 40];
        bih[0..4].copy_from_slice(&40u32.to_le_bytes());
        bih[4..8].copy_from_slice(&(w as i32).to_le_bytes());
        bih[8..12].copy_from_slice(&(h as i32).to_le_bytes());
        bih[12..14].copy_from_slice(&1u16.to_le_bytes());
        bih[14..16].copy_from_slice(&32u16.to_le_bytes());
        bih[20..24].copy_from_slice(&(pixels as u32).to_le_bytes());
        std::ptr::copy_nonoverlapping(bih.as_ptr(), base, 40);
        // RGBA → BGRA，并按行倒序（DIB 是 bottom-up）
        let dst = base.add(40);
        for y in 0..h as usize {
            let src_row = &rgba[(h as usize - 1 - y) * w as usize * 4..];
            let row = dst.add(y * w as usize * 4);
            for x in 0..w as usize {
                let s = &src_row[x * 4..x * 4 + 4];
                *row.add(x * 4) = s[2];
                *row.add(x * 4 + 1) = s[1];
                *row.add(x * 4 + 2) = s[0];
                *row.add(x * 4 + 3) = s[3];
            }
        }
        let _ = GlobalUnlock(mem);
        SetClipboardData(CF_DIB, mem);
        let _ = CloseClipboard();
        true
    }
}

/// 读取剪贴板里复制的文件路径（CF_HDROP）
pub fn clipboard_files() -> Vec<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return Vec::new();
        }
        if !open_clipboard_retry() {
            return Vec::new();
        }
        let h = GetClipboardData(CF_HDROP);
        if h == 0 {
            let _ = CloseClipboard();
            return Vec::new();
        }
        let size = GlobalSize(h);
        let ptr = GlobalLock(h) as *const u8;
        if ptr.is_null() || size < 20 {
            let _ = CloseClipboard();
            return Vec::new();
        }
        let buf = std::slice::from_raw_parts(ptr, size);
        let mut off = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        let mut files = Vec::new();
        while off + 1 < buf.len() {
            let start = off;
            let mut end = off;
            while end + 1 < buf.len() && !(buf[end] == 0 && buf[end + 1] == 0) {
                end += 2;
            }
            if end == start {
                break;
            }
            // as_chunks 要 Rust 1.88+，这里保留 chunks_exact 兼容更低的 MSRV。
            #[allow(clippy::chunks_exact_to_as_chunks)]
            let units: Vec<u16> = buf[start..end]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            files.push(String::from_utf16_lossy(&units));
            off = end + 2;
            if files.len() > 64 {
                break;
            }
        }
        let _ = GlobalUnlock(h);
        let _ = CloseClipboard();
        files
    }
}

/// 读取 HKCU 下的 DWORD 值（读不到返回 None）
pub fn read_hkcu_dword(subkey: &str, value: &str) -> Option<u32> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let wide = |x: &str| -> Vec<u16> {
        OsStr::new(x).encode_wide().chain(std::iter::once(0)).collect()
    };
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut core::ffi::c_void,
            len: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let sk = wide(subkey);
    let vl = wide(value);
    let mut data: u32 = 0;
    let mut len: u32 = 4;
    let mut ty: u32 = 0;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sk.as_ptr(),
            vl.as_ptr(),
            RRF_RT_REG_DWORD,
            &mut ty,
            &mut data as *mut u32 as *mut core::ffi::c_void,
            &mut len,
        )
    };
    if rc == 0 {
        Some(data)
    } else {
        None
    }
}

/// 读取 HKCU 下的 REG_SZ 值
pub fn read_hkcu_string(subkey: &str, value: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let wide = |x: &str| -> Vec<u16> {
        OsStr::new(x).encode_wide().chain(std::iter::once(0)).collect()
    };
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut core::ffi::c_void,
            len: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    let sk = wide(subkey);
    let vl = wide(value);
    let mut buf = vec![0u16; 1024];
    let mut len: u32 = (buf.len() * 2) as u32;
    let mut ty: u32 = 0;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sk.as_ptr(),
            vl.as_ptr(),
            RRF_RT_REG_SZ,
            &mut ty,
            buf.as_mut_ptr() as *mut core::ffi::c_void,
            &mut len,
        )
    };
    if rc == 0 {
        let n = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n]))
    } else {
        None
    }
}

/// 写 HKCU\subkey 的 REG_SZ 值；value 为空时删除该值（用于取消开机自启）。
/// `SettingsSetStartAtLogin` 的注册表写入。
pub fn write_hkcu_string(subkey: &str, value: &str, data: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let wide = |x: &str| -> Vec<u16> {
        OsStr::new(x).encode_wide().chain(std::iter::once(0)).collect()
    };
    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyW(hkey: isize, subkey: *const u16, result: *mut isize) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            value: *const u16,
            reserved: u32,
            ty: u32,
            data: *const u8,
            len: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: isize, value: *const u16) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
    const REG_SZ: u32 = 1;
    let sk = wide(subkey);
    let vl = wide(value);
    let mut key: isize = 0;
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, sk.as_ptr(), &mut key) } != 0 {
        return false;
    }
    let ok = if data.is_empty() {
        (unsafe { RegDeleteValueW(key, vl.as_ptr()) }) == 0
            || read_hkcu_string(subkey, value).is_none()
    } else {
        let bytes: Vec<u8> = wide(data)
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        (unsafe {
            RegSetValueExW(
                key,
                vl.as_ptr(),
                0,
                REG_SZ,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        }) == 0
    };
    unsafe { RegCloseKey(key) };
    ok
}



