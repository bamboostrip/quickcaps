//! 快键 QuickCaps —— 界面进程（`QuickCapsUI.exe`），NSH（Native Shell）纯 Rust 实现。
//!
//! 结构：
//! - [`run`]：初始化日志 → 起 IPC 线程 → `nsh_platform_windows::run_app`（在 Windows 上永不返回）
//! - [`App`]：根组件，一个看不见的宿主（NSH 窗口模型 v2：根不声明窗口，宿主窗口永不显示）。
//!   负责在引擎线程上消费引擎事件、打开启动窗口；退出由 `windows` 的空闲计时决定（没有可见窗口几分钟后
//!   退出，同旧版「最后一个窗口关掉就退」只是多留几分钟；引擎需要界面时会再拉起，CK_WINDOW 指定启动窗口）
//! - [`ipc`]：WebSocket 客户端（tokio 独立线程，移植自旧版的 IpcState / connect_loop）
//! - [`locale`]：运行时语言（CK_LOCALE，EVT_LOCALE 在线切换）；[`theme`]：CK_THEME + theme.json
//! - [`windows`]：12 个窗口的 kind / 尺寸表与 show / hide / toggle / close / activate，以及空闲退出
//! - [`engine`]：从界面拉起引擎（偏好设置离线横幅上的「启动引擎」）
//! - [`register_fonts`]：把编译进 exe 的两款字体（正文 quickcaps-funkey、等宽 Source Code Pro）注册给 NSH
//!
//! 引擎契约不变：`SOCKET_PORT` / `SOCKET_TOKEN` / `CK_WINDOW` / `CK_THEME` / `CK_LOCALE`，
//! `/qxe` `/qxb` `/qxf` 路由与 `/qxf/locale` 事件；缺端口时退回 `%APPDATA%\QuickCaps\socket.json`。
//!
//! 线程模型：`run_app` 把应用放在自己的 `nsh-ui` 线程上（即引擎线程），信号、窗口、组件都只在那条线程；
//! tokio 与 WebSocket 在 `ck-ipc` 线程；两边只经 `tokio::sync` 通道说话（它们不依赖 tokio 运行时，
//! 可以在 NSH 的执行器上直接 await）。
pub mod engine;
pub mod ipc;
pub mod locale;
pub mod theme;
pub mod widgets;
pub mod windows;

/// 内嵌备用正文字体：旧版 web 界面的 `quickcaps-funkey.ttf`（4.6 KB，只有拉丁 / 数字）。
/// 现在的 theme.json 正文用系统 UI 字体 Segoe UI / Microsoft YaHei UI；这个字体仍随 exe 注册，供回退使用。
/// 字体内部的族名是 `capslox`（旧版 CSS 的 `quickcaps-funkey` 只是 @font-face 的别名）。
pub const BODY_FONT: &[u8] = include_bytes!("../assets/fonts/quickcaps-funkey.ttf");
/// 内嵌备用等宽字体：Source Code Pro（可变字体 200–900）；theme.json 的 font-mono 现在以 Cascadia Mono 开头。
pub const MONO_FONT: &[u8] = include_bytes!("../assets/fonts/SourceCodePro.ttf");

/// 注册内嵌字体（在引擎线程的 `spawn` 里 await：`register_font` 的回答是字体自己的族名）。失败只记日志。
async fn register_fonts() {
    for (name, data) in [("capslox", BODY_FONT), ("Source Code Pro", MONO_FONT)] {
        match register_font(data).await {
            Ok(family) => log::info!("字体已注册: {family}"),
            Err(e) => log::warn!("字体 {name} 未注册，退回系统字体: {e}"),
        }
    }
}

/// 启动时应用保存的外观偏好（general.theme）。
///
/// 之前只有偏好设置窗口的 store::follow 会读设置并切外观：直接从托盘/快捷键打开速查表、剪贴板等窗口时，
/// 界面会停在启动默认的深色，直到用户打开偏好设置。这里由根组件统一取一次设置并应用。
async fn apply_saved_theme_once() -> bool {
    let Some(handle) = ipc::handle() else {
        return false;
    };
    // 启动路径上别为一个慢请求卡住第一个窗口：最多等 800ms，超时就先开窗、后台重试。
    let fetched = tokio::select! {
        result = handle.request(ck_core::ipc::routes::USER_SETTINGS, serde_json::Value::Null) => result,
        _ = timer(Duration::from_millis(800)) => return false,
    };
    let Ok(settings) = fetched else {
        return false;
    };
    if std::env::var_os("CK_KEEP_THEME").is_none() {
        let pref = settings["general"]["theme"].as_str().unwrap_or("system");
        theme::apply(pref);
    }
    true
}

async fn apply_saved_theme() {
    while !apply_saved_theme_once().await {
        timer(Duration::from_millis(700)).await;
    }
}

use std::time::Duration;

use nsh_core::{
    access::{Capabilities, WindowsGrant},
    desktop::QuitMode,
    element::desktop::set_quit_mode,
    prelude::*,
};
use nsh_platform_windows as platform;

/// 本 crate 的 UI set（nsh.json `"rust": "."`）：注册根组件，供 `nsh run` / `nsh test` 挂载。
#[native_module("quickcaps/ui")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// 应用根组件：不声明窗口，只做接线。
#[component]
pub fn App() -> impl IntoElement {
    // 退出模式 Explicit：NSH 在 Windows 上默认「最后一个窗口关掉就退」，我们改成空闲计时（windows::schedule_idle_quit）：
    // 没有可见窗口几分钟后退出，只剩隐藏浮层再多等几分钟。旧版界面是关掉立刻退出，引擎的 ensure_ui_with
    // 靠 try_wait 发现界面退出了再按需拉起（启动窗口由 CK_WINDOW 指定）——这里只是把「立刻」放宽，语义不变。
    set_quit_mode(QuitMode::Explicit);
    windows::mark_running();
    // 引擎事件 → 窗口动作 / 语言切换，在引擎线程上执行（spawn 的 future 跑在引擎线程）。
    // 窗口显隐必须在 Rust 侧先处理一遍：所有窗口都隐藏时页面不会被节流，但 NSH 这边没有
    // 「页面 JS」可依靠，所以这里就是唯一处理点。
    if let Some(events) = ipc::take_engine_events() {
        spawn(async move {
            let mut events = events;
            while let Some(event) = events.recv().await {
                match event {
                    ipc::EngineEvent::WindowAction { window, action } => {
                        match windows::apply_action(&window, &action) {
                            Ok(()) => log::info!("引擎要求显示窗口: {window} ({action})"),
                            Err(e) => log::warn!("窗口动作失败: {window} ({action}): {e}"),
                        }
                    }
                    ipc::EngineEvent::Locale(locale) => {
                        locale::apply(locale);
                    }
                    ipc::EngineEvent::Toast { message, duration } => {
                        // toast 窗口此刻可能还没开：这里统一写文案、开窗（不抢焦点）、排自动隐藏
                        log::info!("引擎 toast: {message}");
                        windows::toast::show(message, duration);
                    }
                }
            }
            log::warn!("引擎事件通道已关闭");
        });
    }
    // 空闲退出计时（随应用存活；窗口自己的任务会随窗口销毁被丢掉）
    if let Some(requests) = windows::take_idle_requests() {
        spawn(windows::idle_loop(
            requests,
            ipc::sleep,
            || (windows::idle_secs(), windows::hidden_extra_secs()),
            || (windows::visible_count(), windows::open_count()),
            || {
                for name in windows::open_names() {
                    windows::close(&name);
                }
            },
        ));
    }
    // toast 自动隐藏的计时归根组件所有（触发 toast 的窗口关掉也不会丢计时）。
    if let Some(requests) = windows::toast::take_requests() {
        spawn(windows::toast::run_requests(requests));
    }
    // 启动窗口：CK_WINDOW / --window=<name>，默认 preferences；浮层不抢焦点。
    // 放到任务里开：open_window 会写信号，在组件体里写会让响应图在渲染中重跑（NSH 会警告）。
    let startup = windows::startup_window();
    spawn(async move {
        // 先注册内嵌字体再开第一个窗口：第一帧就是正文字体，不先闪一下系统字体
        register_fonts().await;
        // 先尝试应用保存的外观偏好，让第一个窗口的第一帧就是正确的浅/深色；
        // 引擎还没连上时请求会快速失败，改由后台任务重试，不耽误离线横幅出现。
        if !apply_saved_theme_once().await {
            spawn(apply_saved_theme());
        }
        if let Err(e) = windows::open_startup(&startup) {
            log::error!("打开启动窗口 {startup} 失败: {e}");
        }
    });
    // 根视图什么都不画：宿主窗口本来就不显示
    view()
}

/// 能力声明。纯 Rust 应用不声明时等于 `Capabilities::all()`，但 all() **不含** overlay
/// （透明 / 点击穿透窗口要显式 opt-in，否则 open_window 直接拒绝并只记一条日志）。
fn capabilities() -> Capabilities {
    let mut capabilities = Capabilities::all();
    // non_exhaustive 结构跨 crate 不能用字面量（连 ..default() 也不行）：先 default 再赋值
    let mut grant = WindowsGrant::default();
    grant.overlay = true;
    capabilities.windows = Some(grant);
    capabilities
}

/// UI 进程日志：%APPDATA%\QuickCaps\logs\ui.log（同旧版），同时写 stderr。
fn init_log() {
    struct F(std::sync::Mutex<Option<std::fs::File>>);
    static FILE: once_cell::sync::Lazy<F> = once_cell::sync::Lazy::new(|| {
        let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
            .join(ck_core::APP_DATA_DIR_NAME)
            .join("logs");
        std::fs::create_dir_all(&dir).ok();
        F(std::sync::Mutex::new(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("ui.log"))
                .ok(),
        ))
    });
    struct L;
    impl log::Log for L {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            use std::io::Write;
            let line = format!(
                "{} {:5} [{}] {}\n",
                chrono::Local::now().format("%H:%M:%S%.3f"),
                r.level(),
                r.target(),
                r.args()
            );
            eprintln!("{line}");
            if let Some(f) = FILE.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                let _ = f.write_all(line.as_bytes());
                let _ = f.flush();
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: L = L;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
}

/// 启动界面进程。在 Windows 上一旦 UI 线程跑起来就不会返回（run_app 直接结束进程），
/// 所以清理要放 `on_app_quit`，而不是 `main` 末尾的 Drop。
pub fn run() -> std::process::ExitCode {
    init_log();
    let startup = windows::startup_window();
    log::info!("QuickCaps UI 启动（NSH），启动窗口: {startup}，主题: {}", theme::preferred());

    // IPC 后台线程：必须在 run_app 之前起
    ipc::start();

    let theme = theme::load().unwrap_or_else(|e| {
        log::error!("theme.json 无效: {e:?}，退回 NSH 默认主题");
        nsh_base::Theme::default()
    });
    let app_id = "com.cjk.quickcaps-ui";
    let root = platform::Root::of::<App>()
        .tokens(theme.into_tokens())
        .app_id(app_id)
        .appearance(theme::appearance())
        .capabilities(capabilities());
    platform::run_app(
        platform::AppSource::Rust(root),
        platform::AppOptions {
            title: "QuickCaps".to_owned(),
            app_id: app_id.to_owned(),
            size: (1000, 700),
            appearance: theme::appearance(),
            // 图标已由 build.rs 嵌进 exe（RT_GROUP_ICON id 1），这里不必再给 .ico 路径
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_grant_overlays() {
        let caps = capabilities();
        let grant = caps.windows.expect("windows granted");
        assert!(grant.overlay, "overlay 必须 opt-in，否则 hud/toast 打不开");
    }

    #[test]
    fn root_mounts_headless() {
        // 隐形宿主根：headless 下窗口打不开（open_window 返回 None 并记日志），但不能 panic
        let app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            platform::Root::of::<App>(),
        ))
        .expect("headless 启动");
        let _ = app.screen();
    }

    #[test]
    fn embedded_fonts_are_named_by_the_theme() {
        // 两款都是 TrueType（sfnt 版本 0x00010000）。注册回答的族名是字体内部名（ui.log「字体已注册: capslox」
        // /「Source Code Pro」；旧版 CSS 的 quickcaps-funkey 只是别名）；theme.json 的两个字体栈以它们开头，
        // 后面的系统字体补缺的字形。
        for data in [BODY_FONT, MONO_FONT] {
            assert_eq!(&data[..4], &[0, 1, 0, 0], "TrueType 1.0");
        }
        let theme = theme::load().expect("theme.json 有效");
        let sans = theme.font_sans.as_deref().unwrap_or_default();
        let mono = theme.font_mono.as_deref().unwrap_or_default();
        // 正文用 Windows 系统 UI 字体（接近 SF Pro 的干净观感），等宽用 Cascadia Mono。
        assert!(sans.starts_with("Segoe UI, "), "font-sans: {sans:?}");
        assert!(mono.starts_with("Cascadia Mono, "), "font-mono: {mono:?}");
        assert!(sans.contains("Microsoft YaHei UI") && mono.contains("Microsoft YaHei UI"), "中文要有系统字体兜底");
    }
}
