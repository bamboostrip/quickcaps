//! 快键 QuickCaps —— 引擎入口（`QuickCaps.exe`）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod dib;
mod dispatch;
mod features;
mod schemes;
mod hook;
mod logger;
mod server;
mod shell;
mod state;
mod store;
mod sysclip;
mod toast;
mod win;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use ck_core::ipc::routes;

/// 用于标记“这是我们自己注入的按键”，避免钩子自激
pub const MAGIC_EXTRA: usize = 0x43_4B_00_01;

fn main() {
    // 托盘菜单坐标 / 原生 toast 都靠 DPI 感知，必须最先设置
    win::set_dpi_aware();
    let args: Vec<String> = std::env::args().collect();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let data_dir = std::path::PathBuf::from(&appdata).join(ck_core::APP_DATA_DIR_NAME);
    logger::init(
        data_dir.join("logs"),
        &std::env::var("LOG_LEVEL").unwrap_or_else(|_| "info".into()),
    );

    // ── 单实例 ────────────────────────────────────────
    if !acquire_single_instance() {
        log::info!("已有实例在运行，转发请求后退出");
        let action = if args.iter().any(|a| a == "--quit") {
            routes::QUIT
        } else {
            routes::SHOW_WINDOW
        };
        let _ = post_to_running_instance(&data_dir, action);
        return;
    }

    log::info!("================ 快键 QuickCaps 引擎启动 ================");
    log::info!("版本 {} / 数据目录 {}", ck_core::APP_VERSION, data_dir.display());

    let ctx = match state::Ctx::init() {
        Ok(c) => c,
        Err(e) => {
            log::error!("初始化失败: {e}");
            return;
        }
    };

    // 自启动注册
    apply_autostart(&ctx);

    // IPC 服务
    if let Err(e) = server::start(ctx.clone()) {
        log::error!("IPC 服务启动失败: {e}");
    }

    // 键盘钩子
    hook::spawn(ctx.clone());

    // 托盘 + 剪贴板 + 配置监听
    shell::spawn(ctx.clone());

    // 命令行参数
    if args.iter().any(|a| a == "--show") {
        ctx.show_window("preferences");
    }
    if args.iter().any(|a| a == "--cheat-sheet") {
        ctx.show_window("cheat-sheet");
    }

    log::info!("就绪：CapsLock 作为修饰键已启用（托盘可暂停/退出）");

    // 主线程只负责等待退出
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if ctx.exit.load(Ordering::Relaxed) {
            win::release_all_modifiers();
            break;
        }
    }
}

fn acquire_single_instance() -> bool {
    unsafe {
        // 单实例互斥体名
        let name = win::wide("Global\\QuickCaps");
        let handle = win::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle == 0 {
            return true;
        }
        win::GetLastError() != win::ERROR_ALREADY_EXISTS
    }
}

/// 通知已在运行的实例（走本地 HTTP，无需额外依赖）
fn post_to_running_instance(data_dir: &std::path::Path, path: &str) -> std::io::Result<()> {
    use std::io::{Read, Write};
    let raw = std::fs::read_to_string(data_dir.join("socket.json"))?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let port = v["socket_server_port"].as_u64().unwrap_or(0);
    let token = v["socket_server_token"].as_str().unwrap_or("").to_string();
    if port == 0 {
        return Ok(());
    }
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port as u16))?;
    let body = serde_json::json!({ "id": 1, "path": path, "data": { "window": "preferences" } })
        .to_string();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nX-Socket-Token: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(req.as_bytes())?;
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    Ok(())
}

/// 启动时按设置同步一次注册表：用户可能手动删过 Run 项，也可能把程序挪了位置。
/// 与托盘菜单 / 设置页走同一个实现，避免两套写入逻辑行为不一致。
fn apply_autostart(ctx: &Arc<state::Ctx>) {
    let want = ctx.settings.read().general.is_start_at_login;
    if want {
        // 开启时每次都重写：既补上被删的 Run 项，也把程序挪位置后的旧路径纠正过来。
        crate::shell::apply_start_at_login(true);
    } else if crate::shell::read_run_key() {
        // 设置是关，但注册表里还残留 Run 项（例如外部写回）时清掉，避免「关着却自启」。
        crate::shell::apply_start_at_login(false);
    }
}
