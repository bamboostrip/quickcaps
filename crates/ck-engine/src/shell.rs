//! 托盘图标 + 剪贴板监听 + 配置文件热重载（一个隐藏窗口搞定）
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use ck_core::ipc::routes;
use parking_lot::Mutex;
use serde_json::json;

use crate::state::Ctx;
use crate::win;

const CLASS_NAME: &str = "QuickCapsShellWnd";
const TRAY_ID: u32 = 1;

static SHELL_CTX: OnceLock<Arc<Ctx>> = OnceLock::new();
static SHELL_HWND: Mutex<isize> = Mutex::new(0);
static ICON: Mutex<isize> = Mutex::new(0);
static WIN_EVENT_HOOK: Mutex<isize> = Mutex::new(0);
/// explorer.exe 重启后广播的 "TaskbarCreated" 消息 id（0 表示注册失败）
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// ── 托盘右键菜单项 id（按分组顺序排列） ──
const MENU_OPEN_PREFERENCES: u32 = 100;
const MENU_EDIT_KEYMAP: u32 = 101;
const MENU_CHEAT_SHEET: u32 = 102;
const MENU_CLIPBOARD: u32 = 103;
const MENU_KEYBOARD_MAP: u32 = 104;
const MENU_COMMAND_PAD: u32 = 105;
const MENU_TOGGLE_PAUSE: u32 = 110;
const MENU_START_AT_LOGIN: u32 = 111;
const MENU_OPEN_CONFIG_DIR: u32 = 120;
const MENU_OPEN_LOGS: u32 = 121;
const MENU_IPC_DEBUG: u32 = 122;
const MENU_ABOUT: u32 = 130;
const MENU_QUIT: u32 = 131;

/// 一个托盘菜单项
struct TrayMenuItem {
    id: u32,
    label: String,
    enabled: bool,
    checked: bool,
    separator: bool,
}

impl TrayMenuItem {
    fn item(id: u32, label: impl Into<String>) -> Self {
        Self { id, label: label.into(), enabled: true, checked: false, separator: false }
    }
    fn sep() -> Self {
        Self { id: 0, label: String::new(), enabled: true, checked: false, separator: true }
    }
}

pub fn spawn(ctx: Arc<Ctx>) {
    let _ = SHELL_CTX.set(ctx.clone());
    std::thread::spawn(move || unsafe {
        let hinst = win::GetModuleHandleW(std::ptr::null());
        let class = win::wide(CLASS_NAME);
        let wc = win::WNDCLASSEXW {
            cbSize: std::mem::size_of::<win::WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: win::LoadIconW(0, win::IDI_APPLICATION),
            hCursor: 0,
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: win::LoadIconW(0, win::IDI_APPLICATION),
        };
        let atom = win::RegisterClassExW(&wc);
        if atom == 0 {
            log::error!("注册托盘窗口类失败");
        }
        // 托盘宿主窗口：放在屏幕外但保持“可见”，这样才能被设为前台窗口，
        // 右键菜单才有可能在点击别处时自动收起（WS_EX_TOOLWINDOW 让它不进 Alt+Tab / 任务栏）
        let hwnd = win::CreateWindowExW(
            win::WS_EX_TOOLWINDOW,
            class.as_ptr(),
            win::wide("QuickCaps").as_ptr(),
            win::WS_POPUP,
            -32000,
            -32000,
            1,
            1,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            log::error!("创建托盘隐藏窗口失败");
            return;
        }
        win::ShowWindow(hwnd, win::SW_SHOWNA);
        *SHELL_HWND.lock() = hwnd;

        // 托盘图标：不再用系统默认的问号图标，自己画一个（浅色/深色任务栏都看得清）
        let icon = make_tray_icon();
        *ICON.lock() = icon;
        // 注册 "TaskbarCreated"，explorer 重启后自行补回图标
        let created_msg = win::RegisterWindowMessageW(win::wide(win::TASKBAR_CREATED_MSG_NAME).as_ptr());
        TASKBAR_CREATED.store(created_msg, Ordering::Relaxed);
        if add_tray_icon(hwnd) {
            // v4 行为：点击事件更可靠，气泡提示也按新规范走
            log::info!("托盘图标已就绪（左键打开偏好设置，右键弹菜单）");
        }

        // 原生 toast 窗口（toast_win.rs）：在 shell 线程创建，共享消息循环。
        if crate::toast::init() {
            log::info!("原生 toast 窗口已就绪");
        } else {
            log::warn!("原生 toast 创建失败，回落到 WebView toast");
        }

        win::AddClipboardFormatListener(hwnd);
        crate::clipboard::spawn_worker(SHELL_CTX.get().cloned().unwrap_or_else(|| unreachable!()));
        log::info!("剪贴板监听已开启");

        // windows_event_observer：前台窗口变化时立即重算 AutoApp 层
        let weh = win::SetWinEventHook(
            win::EVENT_SYSTEM_FOREGROUND,
            win::EVENT_SYSTEM_FOREGROUND,
            0,
            foreground_event_proc,
            0,
            0,
            win::WINEVENT_OUTOFCONTEXT | win::WINEVENT_SKIPOWNPROCESS,
        );
        *WIN_EVENT_HOOK.lock() = weh;
        if weh == 0 {
            log::warn!("SetWinEventHook 失败，AutoApp 层将在下次按键时更新");
        }

        let mut msg: win::MSG = std::mem::zeroed();
        while win::GetMessageW(&mut msg, 0, 0, 0) > 0 {
            win::TranslateMessage(&msg);
            win::DispatchMessageW(&msg);
        }
    });

    // 配置热重载
    let ctx2 = ctx.clone();
    std::thread::spawn(move || watch_config(ctx2));
}

// ───────────────────────── 托盘图标 ─────────────────────────

/// 添加/重建托盘图标（explorer 重启后 "TaskbarCreated" 会再调一次）
fn add_tray_icon(hwnd: isize) -> bool {
    let icon = *ICON.lock();
    let mut nid: win::NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<win::NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = win::NIF_MESSAGE | win::NIF_ICON | win::NIF_TIP | win::NIF_SHOWTIP;
    nid.uCallbackMessage = win::TRAY_CALLBACK_MSG;
    nid.hIcon = icon;
    let tip = win::wide(&tray_tip_text());
    nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
    if unsafe { win::Shell_NotifyIconW(win::NIM_ADD, &nid) } == 0 {
        log::error!("添加托盘图标失败");
        return false;
    }
    nid.uTimeoutOrVersion = win::NOTIFYICON_VERSION_4;
    unsafe {
        win::Shell_NotifyIconW(win::NIM_SETVERSION, &nid);
    }
    true
}

fn tray_tip_text() -> String {
    let Some(ctx) = SHELL_CTX.get() else {
        return "快键 QuickCaps · CapsLock 增强（单击打开设置，右键菜单）".to_string();
    };
    let paused = ctx.paused.load(Ordering::Relaxed);
    if paused {
        ctx.tr("快键 QuickCaps（已暂停）· 右键菜单")
    } else {
        ctx.tr("快键 QuickCaps · CapsLock 增强（单击打开设置，右键菜单）")
    }
}

/// 刷新悬浮提示（暂停状态变化时用）
pub fn refresh_tray_tip() {
    let hwnd = *SHELL_HWND.lock();
    if hwnd == 0 {
        return;
    }
    let mut nid: win::NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<win::NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = win::NIF_TIP | win::NIF_SHOWTIP;
    let tip = win::wide(&tray_tip_text());
    nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
    unsafe {
        win::Shell_NotifyIconW(win::NIM_MODIFY, &nid);
    }
}

// ───────────────────────── 托盘右键菜单 ─────────────────────────

/// 菜单结构：按分组顺序排列，
fn tray_menu_items(ctx: &Arc<Ctx>) -> Vec<TrayMenuItem> {
    let paused = ctx.paused.load(Ordering::Relaxed);
    let tr = |source: &str| ctx.tr(source);
    // 勾选状态跟着 Run 注册表的真实值走，而不是内存里可能已经漂移的旧值。
    // 外部改过注册表 / 设置页刚切过，下一次弹菜单时勾选都能立刻对齐。
    let start_at_login = sync_start_at_login(ctx);
    vec![
        TrayMenuItem::item(MENU_OPEN_PREFERENCES, tr("打开偏好设置")),
        TrayMenuItem::item(MENU_EDIT_KEYMAP, tr("编辑键位")),
        TrayMenuItem::item(MENU_CHEAT_SHEET, tr("快捷键速查表")),
        TrayMenuItem::item(MENU_CLIPBOARD, tr("剪贴板历史")),
        TrayMenuItem::item(MENU_KEYBOARD_MAP, tr("键盘图")),
        TrayMenuItem::item(MENU_COMMAND_PAD, tr("命令面板")),
        TrayMenuItem::sep(),
        TrayMenuItem::item(
            MENU_TOGGLE_PAUSE,
            if paused { tr("恢复 快键 QuickCaps") } else { tr("暂停 快键 QuickCaps") },
        ),
        TrayMenuItem {
            checked: start_at_login,
            ..TrayMenuItem::item(MENU_START_AT_LOGIN, tr("开机自动启动"))
        },
        TrayMenuItem::sep(),
        TrayMenuItem::item(MENU_OPEN_CONFIG_DIR, tr("打开配置目录")),
        TrayMenuItem::item(MENU_OPEN_LOGS, tr("查看日志")),
        TrayMenuItem::item(MENU_IPC_DEBUG, tr("IPC 调试")),
        TrayMenuItem::sep(),
        TrayMenuItem::item(MENU_ABOUT, tr("关于 快键 QuickCaps")),
        TrayMenuItem::item(MENU_QUIT, tr("退出 快键 QuickCaps")),
    ]
}

/// 弹出原生菜单并处理选中项。
/// 注意：TrackPopupMenu 会阻塞当前（shell）线程直到菜单关闭，这是 Windows 的标准用法。
unsafe fn show_tray_menu(ctx: &Arc<Ctx>, hwnd: isize, x: i32, y: i32) {
    let menu = win::CreatePopupMenu();
    if menu == 0 {
        log::error!("创建托盘菜单失败");
        return;
    }
    let items = tray_menu_items(ctx);
    for it in &items {
        if it.separator {
            win::AppendMenuW(menu, win::MF_SEPARATOR, 0, std::ptr::null());
            continue;
        }
        let mut flags = win::MF_STRING;
        if !it.enabled {
            flags |= win::MF_GRAYED;
        }
        if it.checked {
            flags |= win::MF_CHECKED;
        }
        let label = win::wide(&it.label);
        win::AppendMenuW(menu, flags, it.id as usize, label.as_ptr());
    }
    win::SetMenuDefaultItem(menu, MENU_OPEN_PREFERENCES, 0);

    // 取托盘图标处的坐标；v4 回调的 wParam 已带屏幕坐标，异常时回落到鼠标位置
    let (mx, my) = if x != 0 || y != 0 {
        (x, y)
    } else {
        let mut pt = win::POINT::default();
        win::GetCursorPos(&mut pt);
        (pt.x, pt.y)
    };

    // 菜单归位到工作区内侧，避免贴边被裁掉
    let screen_w = win::GetSystemMetrics(0);
    let screen_h = win::GetSystemMetrics(1);
    let menu_x = mx.min(screen_w - 8);
    let menu_y = my.min(screen_h - 8);

    // 关键：先把自己设为前台窗口，菜单失焦时才会自动关闭（点空白处能收起）
    win::set_dark_menus(ctx.resolved_theme() == "dark");
    win::force_foreground(hwnd);
    log::info!("弹出托盘菜单 at ({menu_x},{menu_y})，共 {} 项", items.len());
    let cmd = win::TrackPopupMenu(
        menu,
        win::TPM_RETURNCMD | win::TPM_RIGHTBUTTON,
        menu_x,
        menu_y,
        0,
        hwnd,
        std::ptr::null(),
    );
    win::DestroyMenu(menu);
    // 标准收尾：把一条空消息塞回队列，修复“第一次点别处菜单不消失”
    win::PostMessageW(hwnd, win::WM_NULL, 0, 0);

    if cmd > 0 {
        log::info!("托盘菜单选中: {cmd}");
        handle_tray_command(ctx, cmd as u32);
    }
}

fn handle_tray_command(ctx: &Arc<Ctx>, id: u32) {
    match id {
        MENU_OPEN_PREFERENCES => ctx.show_window("preferences"),
        MENU_EDIT_KEYMAP => ctx.show_window("edit-keymap"),
        MENU_CHEAT_SHEET => ctx.show_window("cheat-sheet"),
        MENU_CLIPBOARD => ctx.show_window("clipboard"),
        MENU_KEYBOARD_MAP => ctx.show_window("keyboard-map"),
        MENU_COMMAND_PAD => ctx.show_window("command-pad"),
        MENU_TOGGLE_PAUSE => {
            let paused = !ctx.paused.load(Ordering::Relaxed);
            ctx.paused.store(paused, Ordering::Relaxed);
            if paused {
                crate::hook::reset_runtime(ctx);
            }
            ctx.toast(ctx.tr(if paused {
                "快键 QuickCaps 已暂停"
            } else {
                "快键 QuickCaps 已恢复"
            }));
            refresh_tray_tip();
            // 界面上的「暂停/恢复」按钮文案要跟着变
            ctx.emit(ck_core::ipc::routes::EVT_PAUSED, serde_json::json!({ "paused": paused }));
        }
        MENU_START_AT_LOGIN => {
            // 以真实注册表状态为基准取反：菜单打开期间外部改过注册表也不会拨错方向。
            let current = sync_start_at_login(ctx);
            let want = !current;
            let ok = apply_start_at_login(want);
            // 写成功与否以回读注册表为准；失败时 sync 会把内存拨回真实值。
            let actual = sync_start_at_login(ctx);
            let changed = ok && actual == want;
            ctx.toast(ctx.tr(if !changed {
                "开机自启动设置失败：注册表写入被拒绝"
            } else if actual {
                "开机自启动：已开启（下次开机生效）"
            } else {
                "开机自启动：已关闭"
            }));
            // 偏好设置页可能正开着，把开关同步过去
            ctx.emit(
                ck_core::ipc::routes::EVT_USER_SETTINGS,
                serde_json::json!({
                    "general": { "is_start_at_login": actual },
                    "ok": changed,
                }),
            );
        }
        MENU_OPEN_CONFIG_DIR => {
            let dir = ctx
                .config_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| ctx.data_dir.clone());
            win::open_path(&dir.to_string_lossy());
        }
        MENU_OPEN_LOGS => {
            win::open_path(&ctx.log_dir.to_string_lossy());
        }
        MENU_IPC_DEBUG => ctx.show_window("ipc-debug"),
        MENU_ABOUT => ctx.show_window("app-info"),
        MENU_QUIT => exit_engine(ctx),
        other => log::warn!("未知托盘菜单命令: {other}"),
    }
}

fn watch_config(ctx: Arc<Ctx>) {
    use notify::{RecursiveMode, Watcher};
    let path = ctx.config_path.clone();
    let dir = match path.parent() {
        Some(d) => d.to_path_buf(),
        None => return,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = match notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    }) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("配置文件监听不可用: {e}");
            return;
        }
    };
    if let Err(e) = watcher.watch(&dir, RecursiveMode::Recursive) {
        log::warn!("监听配置目录失败: {e}");
        return;
    }
    log::info!("配置热重载已开启（含 schemes/）: {}", path.display());
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(5);
    loop {
        match rx.recv() {
            Ok(Ok(event)) => {
                let hit = event.paths.iter().any(|p| {
                    let name = p.file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    let is_default = name == "keymap.jsonc";
                    let in_schemes = p.parent()
                        .and_then(|d| d.file_name())
                        .map(|d| d.to_string_lossy().eq_ignore_ascii_case("schemes"))
                        .unwrap_or(false);
                    is_default || (in_schemes && name.ends_with(".jsonc"))
                });
                if hit && last.elapsed() > std::time::Duration::from_millis(300) {
                    last = std::time::Instant::now();
                    log::info!("检测到配置方案变化，重新加载");
                    ctx.reload_config();
                }
            }
            Ok(Err(e)) => log::debug!("watch error: {e}"),
            Err(_) => break,
        }
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: isize,
    event: u32,
    hwnd: win::HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if event != win::EVENT_SYSTEM_FOREGROUND {
        return;
    }
    let Some(ctx) = SHELL_CTX.get() else { return; };
    let hwnd = if hwnd == 0 { win::GetForegroundWindow() } else { hwnd };
    ctx.note_foreground_window(hwnd);
    let exe = win::process_exe_name(win::window_pid(hwnd));
    log::debug!("foreground app: {exe}");
    let layers = ctx.layer_names(&exe);
    let cur = layers.first().cloned().unwrap_or_else(|| "base".into());
    ctx.emit(routes::EVT_LAYER_CHANGED, json!({ "layer": cur }));
}

unsafe extern "system" fn wndproc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        win::WM_CLIPBOARDUPDATE => {
            // 只投递给采集线程：GetClipboardData 可能被延迟渲染的所有者永久阻塞，
            // 绝不能在 shell 线程上做（会连托盘一起卡死）
            crate::clipboard::request_capture();
            0
        }
        win::TRAY_CALLBACK_MSG => {
            let event = (l & 0xFFFF) as u32;
            // NOTIFYICON_VERSION_4：屏幕坐标打包在 wParam（LOWORD=x, HIWORD=y）
            let x = (w & 0xFFFF) as i16 as i32;
            let y = ((w >> 16) & 0xFFFF) as i16 as i32;
            match event {
                // 左键单击 / 双击：打开偏好设置
                win::WM_LBUTTONUP | win::WM_LBUTTONDBLCLK => {
                    if let Some(ctx) = SHELL_CTX.get() {
                        log::info!("托盘左键点击 → 打开偏好设置");
                        ctx.show_window("preferences");
                    }
                }
                // 右键：弹出原生菜单。
                // NOTIFYICON_VERSION_4 下一次右键会先送 WM_RBUTTONUP 再送 WM_CONTEXTMENU；
                // 两个都处理会让第二份菜单在 TrackPopupMenu 返回后排进消息队列，
                // 表现为选完一项菜单又自己弹出来（勾选看起来像没刷新）。只认规范里的
                // WM_CONTEXTMENU（键盘菜单键同样会送它），WM_RBUTTONUP 直接忽略。
                win::WM_CONTEXTMENU => {
                    if let Some(ctx) = SHELL_CTX.get() {
                        log::info!("托盘右键点击 → 弹出菜单");
                        show_tray_menu(ctx, hwnd, x, y);
                    }
                }
                _ => {}
            }
            0
        }
        win::WM_THEMECHANGED => {
            let light = win::read_hkcu_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme",
            ).unwrap_or(0) == 1;
            log::info!("theme: {}", if light { "light" } else { "dark" });
            0
        }
        win::WM_POWERBROADCAST => {
            if w == win::PBT_APMRESUMEAUTOMATIC || w == win::PBT_APMRESUMESUSPEND {
                crate::hook::request_reinstall("power");
            }
            0
        }
        win::WM_DESTROY => {
            win::PostQuitMessage(0);
            0
        }
        _ => {
            // explorer.exe 重启后会广播 TaskbarCreated，此时旧图标已失效，需要重新注册
            let created = TASKBAR_CREATED.load(Ordering::Relaxed);
            if created != 0 && msg == created {
                log::info!("收到 TaskbarCreated，重建托盘图标");
                if !add_tray_icon(hwnd) {
                    log::warn!("TaskbarCreated 后重建托盘图标失败");
                }
                return 0;
            }
            win::DefWindowProcW(hwnd, msg, w, l)
        }
    }
}

/// 生成一个 32x32 的托盘图标（蓝色圆角键帽 + 白色 "C" + 闪电），与 assets/quickcaps-tray.svg 保持一致
fn make_tray_icon() -> isize {
    const S: usize = 32;
    // BGRA 像素
    let mut px = vec![0u8; S * S * 4];
    let put = |px: &mut Vec<u8>, x: usize, y: usize, b: u8, g: u8, r: u8, a: u8| {
        let i = (y * S + x) * 4;
        px[i] = b;
        px[i + 1] = g;
        px[i + 2] = r;
        px[i + 3] = a;
    };
    let radius = 7.0f32;
    let cx = S as f32 / 2.0;
    let cy = S as f32 / 2.0;
    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // 圆角矩形距离
            let dx = (fx - cx).abs() - (S as f32 / 2.0 - radius);
            let dy = (fy - cy).abs() - (S as f32 / 2.0 - radius);
            let d = if dx > 0.0 && dy > 0.0 {
                (dx * dx + dy * dy).sqrt() - radius
            } else {
                dx.max(dy) - radius
            };
            if d > 0.0 {
                continue;
            }
            // #2563EB → #60A5FA 的斜向渐变
            let t = (fx / S as f32) * 0.55 + (fy / S as f32) * 0.45;
            let r = (37.0 + (96.0 - 37.0) * t) as u8;
            let g = (99.0 + (165.0 - 99.0) * t) as u8;
            let b = (235.0 + (250.0 - 235.0) * t) as u8;
            put(&mut px, x, y, b, g, r, 255);
        }
    }
    // 中间画白色 "C"：右侧留开口，闪电纵向贯穿并压在 C 上
    let stroke = 2.75f32;
    let ccx = 16.0f32;
    let ccy = 16.0f32;
    let cr = 7.75f32;
    let bolt = [
        (17.75f32, 8.25f32),
        (13.25, 16.0),
        (16.5, 16.0),
        (15.0, 23.75),
        (20.0, 14.75),
        (16.75, 14.75),
        (19.0, 8.25),
    ];
    let in_bolt = |px: f32, py: f32| -> bool {
        let mut inside = false;
        let mut j = bolt.len() - 1;
        for i in 0..bolt.len() {
            let (xi, yi) = bolt[i];
            let (xj, yj) = bolt[j];
            if ((yi > py) != (yj > py))
                && px < (xj - xi) * (py - yi) / (yj - yi) + xi
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    };
    for y in 0..S {
        for x in 0..S {
            let qx = x as f32 + 0.5;
            let qy = y as f32 + 0.5;
            let dx = qx - ccx;
            let dy = qy - ccy;
            let dist = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx).to_degrees().abs();
            let in_c = (dist - cr).abs() <= stroke / 2.0 && angle > 42.0;
            if !in_c && !in_bolt(qx, qy) {
                continue;
            }
            put(&mut px, x, y, 255, 255, 255, 255);
        }
    }

    // RT_ICON 格式：BITMAPINFOHEADER + XOR 位图 + AND 掩码
    let xor_len = S * S * 4;
    let and_stride = S.div_ceil(32) * 4;
    let and_len = and_stride * S;
    let mut dib = vec![0u8; 40 + xor_len + and_len];
    let put_u32 = |b: &mut [u8], off: usize, v: u32| {
        b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    };
    put_u32(&mut dib, 0, 40);
    put_u32(&mut dib, 4, S as u32);
    put_u32(&mut dib, 8, (S * 2) as u32);
    put_u32(&mut dib, 12, 1);
    put_u32(&mut dib, 14, 32);
    put_u32(&mut dib, 20, (xor_len + and_len) as u32);
    // DIB 的 XOR 位是自下而上的；这里反转行序，避免托盘图标上下颠倒。
    for y in 0..S {
        let src = S - 1 - y;
        let dst = 40 + y * S * 4;
        let from = src * S * 4;
        dib[dst..dst + S * 4].copy_from_slice(&px[from..from + S * 4]);
    }

    let hicon = unsafe {
        win::CreateIconFromResourceEx(
            dib.as_ptr(),
            dib.len() as u32,
            1,
            0x0003_0000,
            S as i32,
            S as i32,
            win::LR_DEFAULTCOLOR,
        )
    };
    if hicon == 0 {
        log::warn!("自绘托盘图标失败，回退到系统图标");
        unsafe { win::LoadIconW(0, win::IDI_APPLICATION) }
    } else {
        hicon
    }
}

pub fn exit_engine(ctx: &Arc<Ctx>) {
    log::info!("退出 快键 QuickCaps");
    // 退出前恢复修饰键，避免 SendInput 合成的 Ctrl/Alt/Shift 卡在系统里
    win::release_all_modifiers();
    let weh = *WIN_EVENT_HOOK.lock();
    if weh != 0 {
        unsafe { win::UnhookWinEvent(weh); }
    }
    ctx.exit.store(true, Ordering::Relaxed);
    unsafe {
        let hwnd = *SHELL_HWND.lock();
        if hwnd != 0 {
            let mut nid: win::NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<win::NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_ID;
            win::Shell_NotifyIconW(win::NIM_DELETE, &nid);
        }
    }
    if let Some(child) = ctx.ui_child.lock().as_mut() {
        let _ = child.kill();
    }
    std::process::exit(0);
}

/// 读 HKCU\...\Run 里是否已经有 QuickCaps 这一项（安装器可能已经写了）
pub fn read_run_key() -> bool {
    crate::win::read_hkcu_string(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "QuickCaps",
    )
    .map(|v| !v.is_empty())
    .unwrap_or(false)
}

/// 把内存里的开机自启开关同步成 Run 注册表的真实状态。
/// 返回同步后的真实状态；只有发生漂移时才写库并通知界面。
fn sync_start_at_login(ctx: &Arc<Ctx>) -> bool {
    let actual = read_run_key();
    let changed = {
        let mut s = ctx.settings.write();
        if s.general.is_start_at_login == actual {
            false
        } else {
            s.general.is_start_at_login = actual;
            true
        }
    };
    if changed {
        ctx.save_settings();
        ctx.emit(
            ck_core::ipc::routes::EVT_USER_SETTINGS,
            json!({ "general": { "is_start_at_login": actual } }),
        );
    }
    actual
}

/// 运行中切换开机自启（`SettingsSetStartAtLogin` 事件）。
/// 写入值为当前 exe 的完整路径，带引号以兼容带空格的安装目录。
/// 返回是否真的写成功 —— 调用方据此决定提示文案与是否回滚开关。
pub fn apply_start_at_login(enabled: bool) -> bool {
    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let value = if enabled {
        std::env::current_exe()
            .ok()
            .map(|p| format!("\"{}\"", p.to_string_lossy()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    // 取不到自身路径就不要写空值，否则每次开机都会去执行一条空命令
    if enabled && value.is_empty() {
        log::warn!("SettingsSetStartAtLogin -> 取不到自身 exe 路径，放弃写入");
        return false;
    }
    let ok = crate::win::write_hkcu_string(RUN_KEY, "QuickCaps", &value);
    log::info!("SettingsSetStartAtLogin -> {} ({})", enabled, if ok { "ok" } else { "fail" });
    ok
}
