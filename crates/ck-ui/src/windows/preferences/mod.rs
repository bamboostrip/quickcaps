//! 偏好设置窗口（Phase 2a）：旧版 `renderPreferences` / `sidebar` / `renderTab` 的移植。
//!
//! 布局：左侧 220px 侧栏（品牌「快键 QuickCaps vX」、六个标签页、状态块）+ 右侧可滚动的主区。
//! 标签页选中是全局信号（[`store::tab`]，关窗再开仍在；`CK_TAB` 可指定初始页），
//! 主区随它整块重画。数据在 [`store`]（全局信号，`follow` 任务随窗口生命周期），
//! 表单件在 [`settings`]，各页在 general / keymap / schemes / advanced / apps / about。
//!
//! 旧版侧栏没有 data-win 链接（速查表 / 键盘图 / 剪贴板 / 命令面板的入口在关于页和托盘），所以这里也不加。
//!
//! 接线同 Phase 1：组件体里 `spawn(store::follow(..))`，任务归窗口所有，窗口关了就停。
pub mod about;
pub mod advanced;
pub mod apps;
pub mod general;
pub mod keymap;
pub mod l10n;
pub mod schemes;
pub mod settings;
pub mod store;

use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::widgets;

/// 侧栏宽度（macOS 设置风格，略宽于旧版）。
const SIDE: f32 = 232.0;

/// `preferences` 窗口的内容。
#[component]
pub fn Preferences() -> impl IntoElement {
    let state = store::state();
    spawn(store::follow(state.clone()));
    shell(state)
}

/// 壳本身（侧栏 + 主区），不接数据；测试注入状态时直接挂它。
fn shell(state: Signal<store::PrefsState>) -> impl IntoElement {
    view()
        .flex_1()
        .flex_row()
        .bg(move || theme().background)
        .text_color(widgets::foreground())
        .child(sidebar(state.clone()))
        .child(main_area(state))
}

/// 侧栏：右边一条浅分隔线，内边距 1.5rem 0.75rem，可滚动。
fn sidebar(state: Signal<store::PrefsState>) -> AnyElement {
    view()
        .w(px(SIDE))
        .h_full()
        .flex_col()
        .bg(widgets::sidebar_bg())
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .pt(px(18.0))
                .pb(px(10.0))
                .child(brand(state.clone())),
        )
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(
                    view()
                        .flex_col()
                        .w_full()
                        .px(px(12.0))
                        .pb(px(10.0))
                        .child(menu_label(l10n::tr("设置")))
                        .child(tabs()),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .pb(px(14.0))
                .child(status(state)),
        )
        .into_element()
}

/// 品牌区（`.cx-brand`）：28px 圆角方块 + 名称 + 版本。
fn brand(state: Signal<store::PrefsState>) -> AnyElement {
    let version = move || {
        state.with(|s| {
            let v = s.env["app_version"].as_str().unwrap_or(ck_core::APP_VERSION);
            format!("v{v}")
        })
    };
    let name = move || {
        crate::locale::signal().get();
        l10n::translate("快键 QuickCaps")
    };
    widgets::brand_row(name, version)
}

/// 菜单分组标题（`.menu-label`：.75rem、text-mute）。
fn menu_label(label: impl Fn() -> String + 'static) -> AnyElement {
    text(label)
        .text_size(px(11.0))
        .line_height(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(widgets::mute())
        .px(px(10.0))
        .pt(px(10.0))
        .pb(px(6.0))
        .into_element()
}

/// 六个标签页（顺序同旧版）：`.menu-list a` 内边距 .5em .75em、圆角 4，选中项 muted 底、text-strong。
fn tabs() -> AnyElement {
    let current = store::tab();
    view()
        .flex_col()
        .gap(px(2.0))
        .children(store::TABS.iter().map(|id| {
            let current = current.clone();
            tab_item(id, move || current.with(|t| t.0) == *id)
        }))
        .into_element()
}

fn tab_item(id: &'static str, active: impl Fn() -> bool + 'static) -> AnyElement {
    let active = Rc::new(active);
    let active_icon = active.clone();
    let active_text = active.clone();
    let active_bg = active.clone();
    view()
        .w_full()
        .flex_row()
        .items_center()
        .h(px(36.0))
        .gap(px(10.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .cursor(Cursor::Pointer)
        .bg(move || if active_bg() { widgets::sidebar_active()() } else { widgets::sidebar_bg()() })
        .hover(|s| s.bg(widgets::sidebar_hover()()))
        .on_press(move || store::tab().set(store::Tab(id)))
        .child(
            widgets::icon(tab_icon(id), 15.0)
                .text_color(move || if active_icon() { theme().primary } else { theme().muted_foreground }),
        )
        .child(
            text(l10n::tr(tab_label(id)))
                .text_size(px(13.5))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || if active_text() { widgets::strong()() } else { widgets::foreground()() }),
        )
        .into_element()
}

/// 标签页图标（线性 SVG）。
fn tab_icon(id: &str) -> &'static str {
    match id {
        "general" => widgets::ICON_SLIDERS,
        "keymap" => widgets::ICON_KEYBOARD,
        "schemes" => widgets::ICON_LAYERS,
        "advanced" => widgets::ICON_SLIDERS_VERTICAL,
        "apps" => widgets::ICON_GRID,
        _ => widgets::ICON_INFO,
    }
}

/// 标签 id → 源文案。
fn tab_label(id: &str) -> &'static str {
    match id {
        "general" => "通用",
        "keymap" => "键位",
        "schemes" => "方案",
        "advanced" => "高级",
        "apps" => "应用规则",
        _ => "关于",
    }
}

/// 选中标签页的标题文案（各页 `h1`，方案页旧版叫「键位方案」）。
pub fn tab_title(id: &str) -> &'static str {
    if id == "schemes" { "键位方案" } else { tab_label(id) }
}

/// 状态块：引擎已连接 / 未连接 标签 + 当前层标签。
fn status(state: Signal<store::PrefsState>) -> AnyElement {
    let online = move || state.with(|s| s.online && s.error.is_none());
    let layer = move || state.with(|s| s.layer.clone());
    view()
        .flex_col()
        .w_full()
        .gap(px(7.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(widgets::border_light())
        .bg(move || theme().card)
        .px(px(12.0))
        .py(px(10.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    view()
                        .size(px(8.0))
                        .rounded(px(4.0))
                        .bg(move || if online() { widgets::success()() } else { theme().destructive }),
                )
                .child(
                    text(move || if online() { l10n::translate("引擎已连接") } else { l10n::translate("未连接") })
                        .text_size(px(12.5))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || if online() { widgets::strong()() } else { theme().destructive }),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(widgets::icon(widgets::ICON_LAYERS, 12.0).text_color(widgets::mute()))
                .child(
                    widgets::mono(move || l10n::translate(&layer()))
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .text_color(widgets::mute())
                        .flex_1()
                        .truncate(),
                ),
        )
        .into_element()
}

/// 主区（`.layout__main`：内边距 1.5rem，可滚动）：加载提示 / 错误横幅 + 选中页。
fn main_area(state: Signal<store::PrefsState>) -> AnyElement {
    scroll()
        .flex_1()
        .h_full()
        .px(px(28.0))
        .py(px(24.0))
        .child(
            view()
                .flex_col()
                .w_full()
                .max_w(px(820.0))
                .self_center()
                .child(load_notice(state.clone()))
                .child(dynamic(tab_body)),
        )
        .into_element()
}

/// 没加载完显示「加载中…」，加载失败显示红色横幅 + 「启动引擎」按钮（旧版只有一句报错）。
fn load_notice(state: Signal<store::PrefsState>) -> AnyElement {
    let starting = signal(false);
    dynamic(move || {
        state.with(|s| match (&s.error, s.loaded) {
            (Some(err), _) => offline_banner(err.clone(), starting),
            (None, false) => widgets::empty_hint(l10n::tr("加载中…")).into_element(),
            (None, true) => view().into_element(),
        })
    })
}

/// 离线横幅：原因 + 「启动引擎」。引擎和界面是两个进程（钩子 / 托盘必须和界面隔离），所以界面不自己变成引擎，
/// 只把同目录的 QuickCaps.exe 叫起来（`engine::spawn`），之后靠 ipc 的重连循环自动连上、横幅随 load_all 消失。
fn offline_banner(err: String, starting: Signal<bool>) -> AnyElement {
    let action = when(
        move || starting.get(),
        move || {
            text(l10n::tr("正在连接引擎…"))
                .text_size(px(12.0))
                .text_color(move || theme().destructive)
                .into_element()
        },
    )
    .otherwise(move || {
        settings::button(l10n::tr("启动引擎"), settings::ButtonKind::Primary, move || {
            starting.set(true);
            spawn(async move {
                // engine::spawn 会同步跑 tasklist（几十到几百毫秒），放到工作线程，别卡住界面线程。
                match blocking(crate::engine::spawn).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => {
                        starting.set(false);
                        settings::alert_raw(e).await;
                    }
                    Err(e) => {
                        starting.set(false);
                        settings::alert_raw(l10n::tr_format("启动引擎失败: {}", &[&e.to_string()])).await;
                    }
                }
            });
        })
    });
    // 横幅和下面的页面标题留一点空隙
    view()
        .w_full()
        .child(settings::danger_banner_with_action(err, Some(action.into_element())))
        .pb(px(8.4))
        .into_element()
}

/// 选中页的主体；切换标签时整块重画（各页内部的草稿信号随之重建，同旧版 innerHTML 重做）。
fn tab_body() -> AnyElement {
    let state = store::state();
    match store::tab().get().0 {
        "general" => general::tab(state),
        "keymap" => keymap::tab(),
        "schemes" => schemes::tab(),
        "advanced" => advanced::tab(),
        "apps" => apps::tab(),
        _ => about::tab(state),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_follow_legacy_order_and_titles() {
        assert_eq!(store::TABS, ["general", "keymap", "schemes", "advanced", "apps", "about"]);
        assert_eq!(tab_label("general"), "通用");
        assert_eq!(tab_label("apps"), "应用规则");
        assert_eq!(tab_title("schemes"), "键位方案");
        assert_eq!(tab_title("about"), "关于");
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    type Injected = (store::PrefsState, Option<&'static str>, Option<schemes::SchemeState>);
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Injected>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedPreferences() -> impl IntoElement {
        // 不挂 follow（它会在没有 IPC 句柄时写一条未连接错误）。注入的消息在 Headless::start 前就已入队，
        // 这里同步取出、在建视图之前写进信号：壳里的 text 闭包是构建时取值的，之后再 set 不会重绘
        // （headless 的时钟是手动的，wait_for 也不会等任务被轮询）。在组件体里写信号 NSH 会记一条
        // debug 日志，但 headless 下这是把测试线程的数据送进引擎线程最可靠的办法。
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some((prefs, tab, schemes)) = injected {
                    store::state().set(prefs);
                    if let Some(schemes) = schemes {
                        schemes::state().set(schemes);
                    }
                    if let Some(tab) = tab {
                        store::tab().set(store::Tab(tab));
                    }
        }
        shell(store::state())
    }

    /// 一份「已连上引擎、设置齐全」的状态。
    fn loaded_prefs() -> store::PrefsState {
        let mut s = store::PrefsState::default();
        s.online = true;
        s.apply_loaded(
            serde_json::json!({
                "app_version": "1.2.3",
                "data_dir": "C:/Users/me/AppData/Roaming/QuickCaps",
                "config_path": "C:/Users/me/AppData/Roaming/QuickCaps/keymap.jsonc",
                "socket_port": 52341,
                "paused": false,
                "uptime_secs": 120,
                "locale": "zh-CN"
            }),
            serde_json::Value::Null,
            String::new(),
            serde_json::json!({ "valid": true, "errors": [], "layer_count": 5, "item_count": 300 }),
            serde_json::json!({
                "general": { "is_start_at_login": true, "theme": "dark", "locale": "zh-CN" },
                "clipboard": { "max_history_size": 200, "thumbnail_width": 160, "thumbnail_height": 120 },
                "cheat_sheet": { "is_close_on_caps_up": true, "is_window_pined": false },
                "window_binding": { "is_launch_app_without_confirmation": false }
            }),
        );
        s.layer = "nav".into();
        s
    }

    fn mount(injected: Injected) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Injected>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedPreferences>());
        // 与真实窗口同尺寸：侧栏 220 + 主区，行标签不会被尾部控件挤成零宽
        config.viewport = size(px(1000.0), px(700.0));
        nsh_testing::Headless::start(config)
        .expect("headless 启动")
    }

    fn scheme(name: &str, builtin: bool, valid: bool, errors: u32, layers: u32, bindings: u32) -> schemes::Scheme {
        schemes::Scheme {
            name: name.into(),
            path: format!("C:/x/schemes/{name}.jsonc"),
            builtin,
            valid,
            errors,
            layers,
            bindings,
        }
    }

    /// 三个 headless 场景放在一个测试里：它们共用 INJECT，并行会互相吃掉对方的接收端。
    #[test]
    fn shell_renders_sidebar_status_and_tabs_headless() {
        // 1. 通用页：侧栏六个标签、状态标签、版本、五张卡的字段都在
        let mut app = mount((loaded_prefs(), Some("general"), None));
        app.wait_for("引擎已连接").expect("状态标签");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "快键 QuickCaps", "v1.2.3", "设置", "状态", "通用", "键位", "方案", "高级", "应用规则", "关于", "nav",
            "外观", "主题", "跟随系统", "浅色", "深色", "语言", "中文", "English",
            "开机自动启动", "窗口关闭时直接重开程序", "速查表随 CapsLock 收起", "速查表常驻",
            "历史条数上限", "缩略图尺寸", "保存", "运行状态", "52341", "C:/Users/me/AppData/Roaming/QuickCaps/keymap.jsonc",
            "300", "暂停 快键 QuickCaps", "退出 快键 QuickCaps",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!texts.contains("加载中…"), "{texts}");
        assert!(!texts.contains("未连接"), "{texts}");
        drop(app);

    // 2. 关于页：界面一行是 NSH
        let mut app = mount((loaded_prefs(), Some("about"), None));
        app.wait_for("切换明/暗主题").expect("关于页按钮");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("Rust + Win32 (WH_KEYBOARD_LL / SendInput)"), "{texts}");
        assert!(texts.contains("NSH（Native Shell）纯 Rust"), "{texts}");
        assert!(texts.contains("axum WebSocket（origin + token）"), "{texts}");
        assert!(texts.contains("打开速查表"), "{texts}");
        assert!(texts.contains("快键 QuickCaps v1.2.3"), "{texts}");
        assert!(!texts.contains("Tauri"), "{texts}");
        drop(app);

        // 3. 方案页：两行方案（内置 / 自定义），有效与 N 个问题，统计，删除只在非内置行
        let schemes = schemes::SchemeState {
            loaded: true,
            schemes: vec![scheme("default", true, true, 0, 3, 40), scheme("vim", false, false, 2, 1, 5)],
            active: vec!["default".into()],
            dir: "C:/x/schemes".into(),
            error: None,
        };
        let mut app = mount((loaded_prefs(), Some("schemes"), Some(schemes)));
        app.wait_for("vim").expect("方案行");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "键位方案", "当前生效", "勾选即切换，多个方案会合并", "default", "内置", "C:/x/schemes/vim.jsonc",
            "有效", "2 个问题", "3 层 / 40 条绑定", "1 层 / 5 条绑定", "合并规则", "custom_modifiers", "vars",
            "新建方案", "名称", "模板", "复制当前默认方案", "创建", "打开方案目录",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert_eq!(texts.matches("删除").count(), 1, "只有非内置行有删除按钮: {texts}");
        assert!(!texts.contains("读取方案列表失败"), "{texts}");
        drop(app);

        // 4. 没连上引擎：未连接 + 错误横幅，页面照样能看
        let mut offline = store::PrefsState::default();
        offline.error = Some("尚未连接到引擎（QuickCaps.exe 是否在运行？）".into());
        let mut app = mount((offline, Some("advanced"), None));
        app.wait_for("未连接").expect("未连接标签");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("尚未连接到引擎"), "{texts}");
        assert!(texts.contains("启动引擎"), "离线横幅要有启动引擎按钮: {texts}");
        assert!(!texts.contains("正在连接引擎…"), "{texts}");
        assert!(texts.contains("序列与时间参数"), "高级页没连上引擎也能画: {texts}");
    }
}
