//! 原生 toast 窗口 —— Win32 分层窗口（WS_EX_LAYERED | WS_EX_NOACTIVATE）+ GDI 绘制，
//! 贴当前显示器右下角显示；不经过 WebView，在 shell 线程的消息循环中驱动。
//!
//! 对外路由：`/qxb/toast/show` / `/qxb/toast/hide`。

use crate::win;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;

const CLASS_NAME: &str = "QuickCapsToastWnd";
/// 自定义消息：显示 toast（wParam=duration_ms）
pub const WM_TOAST_SHOW: u32 = win::WM_APP + 2;
/// 自定义消息：隐藏 toast
pub const WM_TOAST_HIDE: u32 = win::WM_APP + 3;

static TOAST_HWND: Mutex<isize> = Mutex::new(0);
static TOAST_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static TOAST_GEN: AtomicU64 = AtomicU64::new(0);
/// 跟随应用主题（以前读的是引擎进程里的 CK_THEME 环境变量，那个变量只传给界面进程，
/// 引擎自己永远是深色 → 浅色主题下 toast 还是黑的）
static TOAST_LIGHT: AtomicBool = AtomicBool::new(false);
/// 缓存的 GDI 字体（DPI 变化时重建）
static TOAST_FONT: Mutex<(u32, isize)> = Mutex::new((0, 0));

pub fn set_light(light: bool) {
    TOAST_LIGHT.store(light, Ordering::Relaxed);
}

fn text_slot() -> &'static Mutex<String> {
    TOAST_TEXT.get_or_init(|| Mutex::new(String::new()))
}

/// 显示原生 toast。可从任意线程调用：文本写入共享槽，再 PostMessage 给 shell 线程。
/// 用一个轻量定时线程在 duration 后发隐藏消息（比 Win32 SetTimer 更可控）。
pub fn show(message: &str, duration_ms: u64) -> bool {
    *text_slot().lock() = message.to_string();
    let hwnd = *TOAST_HWND.lock();
    if hwnd == 0 {
        return false;
    }
    let gen = TOAST_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    let ok = unsafe { win::PostMessageW(hwnd, WM_TOAST_SHOW, 0, 0) };
    if ok != 0 && duration_ms > 0 {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(duration_ms));
            // 只隐藏最新一次 toast，避免旧定时器误关新消息
            if TOAST_GEN.load(Ordering::Relaxed) == gen {
                hide();
            }
        });
    }
    ok != 0
}

/// 隐藏原生 toast。
pub fn hide() -> bool {
    let hwnd = *TOAST_HWND.lock();
    if hwnd == 0 {
        return false;
    }
    unsafe { win::PostMessageW(hwnd, WM_TOAST_HIDE, 0, 0) != 0 }
}

/// 在 shell 线程注册窗口类并创建 toast 窗口（不显示）。
/// 返回 false 表示创建失败，调用方应回落到 WebView toast。
pub unsafe fn init() -> bool {
    let hinst = win::GetModuleHandleW(std::ptr::null());
    let class = win::wide(CLASS_NAME);
    let wc = win::WNDCLASSEXW {
        cbSize: std::mem::size_of::<win::WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: 0,
        hCursor: 0,
        hbrBackground: 0,
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
        hIconSm: 0,
    };
    if win::RegisterClassExW(&wc) == 0 {
        return false;
    }
    // WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST
    const EX_STYLE: u32 = 0x0008_0000 | 0x0000_0080 | 0x0800_0000 | 0x0000_0008;
    let hwnd = win::CreateWindowExW(
        EX_STYLE,
        class.as_ptr(),
        win::wide("QuickCaps Toast").as_ptr(),
        win::WS_POPUP,
        0,
        0,
        420,
        72,
        0,
        0,
        hinst,
        std::ptr::null_mut(),
    );
    if hwnd == 0 {
        return false;
    }
    // 整体不透明度 92%，不抢焦点
    let _ = set_layered_opacity(hwnd, 235);
    *TOAST_HWND.lock() = hwnd;
    true
}

unsafe extern "system" fn wndproc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_TOAST_SHOW => {
            show_by_rect(hwnd);
            0
        }
        WM_TOAST_HIDE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_PAINT => {
            paint(hwnd);
            0
        }
        win::WM_DESTROY => 0,
        _ => win::DefWindowProcW(hwnd, msg, w, l),
    }
}

/// `show_by_rect`：贴前台窗口所在显示器的右下角（任务栏上方）显示。
unsafe fn show_by_rect(hwnd: isize) {
    let fg = win::GetForegroundWindow();
    // 按显示器 DPI 缩放尺寸与间距，125%/150% 下不会变小或错位
    let dpi = if fg != 0 { win::dpi_for_window(fg) } else { win::dpi_for_window(hwnd) };
    let msg = text_slot().lock().clone();
    let (w, h) = measure(&msg, dpi);
    let margin = (24.0 * win::scale_for(dpi)) as i32;
    // 右下角是系统通知的惯用位置：比「前台窗口底部居中」醒目，也不会被
    // 铺满全屏的窗口（编辑器 / 浏览器）压住而看不见。
    let anchor = if fg != 0 { fg } else { hwnd };
    if let Some(work) = win::work_area_for(anchor) {
        let x = work.right - w - margin;
        let y = work.bottom - h - margin;
        // SWP_NOACTIVATE(0x0010) | SWP_SHOWWINDOW(0x0040)，after=-1 即 HWND_TOPMOST
        win::SetWindowPos(hwnd, -1, x, y, w, h, 0x0010 | 0x0040);
    }
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    InvalidateRect(hwnd, std::ptr::null(), 1);
    UpdateWindow(hwnd);
}

/// GDI 绘制圆角背景 + 文本（跟随应用主题与 DPI）
unsafe fn paint(hwnd: isize) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc == 0 {
        return;
    }
    let light = is_light_theme();
    let bg = if light { 0xF2F2F2u32 } else { 0x242424u32 };
    let fg = if light { 0x1A1A1Au32 } else { 0xF5F5F5u32 };
    let brush = CreateSolidBrush(bg);
    let old_brush = SelectObject(hdc, brush);
    let mut r: win::RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut r);
    let radius = ((r.bottom - r.top) as f32 * 0.22) as i32;
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, old_brush);
    DeleteObject(brush);

    // 字体：Microsoft YaHei UI 10pt，按 DPI 缩放；DC 默认字体是宋体会显得很旧
    let dpi = win::dpi_for_window(hwnd);
    let font = toast_font(dpi);
    let old_font = if font != 0 { SelectObject(hdc, font) } else { 0 };

    SetBkMode(hdc, 1 /* TRANSPARENT */);
    SetTextColor(hdc, fg);
    let msg = text_slot().lock().clone();
    let wide = win::wide(&msg);
    let pad = (16.0 * win::scale_for(dpi)) as i32;
    let mut tr = r;
    tr.left += pad;
    tr.right -= pad;
    // DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS
    DrawTextW(hdc, wide.as_ptr(), -1, &mut tr, 0x0001 | 0x0004 | 0x0020 | 0x0000_8000);
    if old_font != 0 {
        SelectObject(hdc, old_font);
    }
    EndPaint(hwnd, &ps);
}

/// 按真实字体宽高度量文本，窗口宽度 = 文本宽 + 内边距（限制在 200~760px）
pub fn measure(message: &str, dpi: u32) -> (i32, i32) {
    let s = win::scale_for(dpi);
    let text_w = unsafe { text_pixel_width(message, dpi) };
    // 度量值按 1.12 放宽 + 左右各 32px 内边距，避免文字贴边（中英混排时 GDI 略有偏差）
    let w = ((text_w as f32) * 1.12 + 64.0 * s).clamp(220.0 * s, 780.0 * s) as i32;
    let h = (52.0 * s) as i32;
    (w, h)
}

unsafe fn text_pixel_width(message: &str, dpi: u32) -> i32 {
    let hdc = GetDC(0);
    if hdc == 0 {
        return (message.chars().count() as i32) * ((9 * dpi as i32) / 72).max(8);
    }
    let font = toast_font(dpi);
    let old = if font != 0 { SelectObject(hdc, font) } else { 0 };
    let wide = win::wide(message);
    let mut size = SIZE { cx: 0, cy: 0 };
    let ok = GetTextExtentPoint32W(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut size);
    if old != 0 {
        SelectObject(hdc, old);
    }
    ReleaseDC(0, hdc);
    if ok == 0 || size.cx <= 0 {
        (message.chars().count() as i32) * 9
    } else {
        size.cx
    }
}

/// 缓存一个 "Microsoft YaHei UI 10pt" 字体，DPI 变了就重建
unsafe fn toast_font(dpi: u32) -> isize {
    let mut cache = TOAST_FONT.lock();
    if cache.0 == dpi && cache.1 != 0 {
        return cache.1;
    }
    if cache.1 != 0 {
        DeleteObject(cache.1);
    }
    let height = -((10 * dpi as i32) / 72);
    let face = win::wide("Microsoft YaHei UI");
    // FW_NORMAL=400, DEFAULT_CHARSET=1, OUT_TT_PRECIS=4, CLIP_DEFAULT_PRECIS=2, CLEARTYPE_QUALITY=5
    let font = CreateFontW(
        height,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        4,
        2,
        5,
        0,
        face.as_ptr(),
    );
    *cache = (dpi, font);
    font
}

fn is_light_theme() -> bool {
    TOAST_LIGHT.load(Ordering::Relaxed)
}

const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const WM_PAINT: u32 = 0x000F;

#[link(name = "user32")]
extern "system" {
    fn InvalidateRect(hwnd: isize, rect: *const win::RECT, erase: i32) -> i32;
    fn UpdateWindow(hwnd: isize) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn GetClientRect(hwnd: isize, rect: *mut win::RECT) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn BeginPaint(hwnd: isize, ps: *mut PAINTSTRUCT) -> isize;
    fn EndPaint(hwnd: isize, ps: *const PAINTSTRUCT) -> i32;
    fn CreateSolidBrush(color: u32) -> isize;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        char_set: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> isize;
    fn SelectObject(hdc: isize, obj: isize) -> isize;
    fn DeleteObject(obj: isize) -> i32;
    fn RoundRect(hdc: isize, left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> i32;
    fn SetBkMode(hdc: isize, mode: i32) -> i32;
    fn SetTextColor(hdc: isize, color: u32) -> u32;
    fn DrawTextW(hdc: isize, text: *const u16, len: i32, rect: *mut win::RECT, flags: u32) -> i32;
    fn GetTextExtentPoint32W(hdc: isize, text: *const u16, len: i32, size: *mut SIZE) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
    fn SetLayeredWindowAttributes(hwnd: isize, cr_key: u32, alpha: u8, flags: u32) -> i32;
}

// Win32 结构名与字段名刻意保持原样，便于对照头文件。
#[allow(clippy::upper_case_acronyms)]
#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

unsafe fn set_layered_opacity(hwnd: isize, alpha: u8) -> i32 {
    // LWA_ALPHA = 0x02
    SetLayeredWindowAttributes(hwnd, 0, alpha, 0x02)
}

#[allow(clippy::upper_case_acronyms, non_snake_case)]
#[repr(C)]
struct PAINTSTRUCT {
    hdc: isize,
    fErase: i32,
    rcPaint: win::RECT,
    fRestore: i32,
    fIncUpdate: i32,
    rgbReserved: [u8; 32],
}
