//! 应用规则独立窗口（Normal）：旧版 `renderApps`（`appsHtml(true)` + `appsWire(root, true)`）的移植。
//!
//! 内容 = 顶部「← 返回偏好设置」按钮 + 偏好设置里「应用规则」标签页的主体（[`super::preferences::apps::tab()`]，
//! 表单 / 规则表 / 它自己的拉取任务都在那边）。旧版独立窗口要先 `loadAll()` 再画表单（层名下拉要 `/qxe/config`），
//! 这里同样先起偏好设置的状态任务（[`super::preferences::store::follow`]：加载、配置重载重拉、断线重连重拉）。
//! 「返回偏好设置」= 显示偏好设置窗口 + 藏起本窗口（旧版 `winAction('preferences', 'show')` 然后 `winAction(VIEW, 'hide')`）。
use nsh_core::prelude::*;

use crate::widgets;
use crate::windows::preferences::{
    apps as tab,
    l10n,
    settings::{self, ButtonKind},
    store,
};

/// 「返回偏好设置」：显示偏好设置窗口，再藏起应用规则窗口。
pub fn back() {
    if let Err(e) = super::apply_action("preferences", "show") {
        log::warn!("打开偏好设置失败: {e}");
    }
    super::hide("apps");
}

/// `apps` 窗口的内容：起偏好设置的状态任务（层名），再画主体。
#[component]
pub fn Apps() -> impl IntoElement {
    let state = store::state();
    spawn(store::follow(state));
    content()
}

/// 窗口主体：返回按钮 + 「应用规则」标签页（测试里注入状态后直接挂这个）。
pub fn content() -> AnyElement {
    scroll()
        .flex_1()
        .h_full()
        .bg(move || nsh_base::theme().background)
        .text_color(widgets::foreground())
        .px(px(28.0))
        .py(px(24.0))
        .child(
            view()
                .flex_col()
                .w_full()
                .max_w(px(820.0))
                .self_center()
                .gap(px(14.0))
                .child(back_button())
                .child(tab::tab()),
        )
        .into_element()
}

/// 「返回偏好设置」：左箭头图标 + 文案。
fn back_button() -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .child(settings::button_icon(
            l10n::tr("返回偏好设置"),
            ButtonKind::Light,
            widgets::ICON_CHEVRON_LEFT,
            back,
        ))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::theme;
    use serde_json::json;

    /// 注入通道：headless 下把偏好设置状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<store::PrefsState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedAppsWindow() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(prefs) = injected {
            store::state().set(prefs);
            tab::state().set(tab::AppState { loaded: true, rows: vec![], error: None });
        }
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(crate::widgets::foreground())
            .child(content())
    }

    #[test]
    fn apps_window_shows_back_button_and_the_rules_tab_headless() {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<store::PrefsState>();
        *INJECT.lock() = Some(rx);
        let mut prefs = store::PrefsState::default();
        prefs.online = true;
        prefs.apply_loaded(
            json!({ "config_path": "C:/x/keymap.jsonc" }),
            json!({ "layers": [ { "name": "quickcaps_1_0_win" }, { "id": "nav" } ] }),
            "{}".to_owned(),
            json!({ "valid": true, "errors": [], "layer_count": 2, "item_count": 0 }),
            json!({ "general": { "theme": "dark", "locale": "zh-CN" } }),
        );
        tx.send(prefs).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedAppsWindow>());
        config.viewport = size(px(860.0), px(660.0));
        let mut app = nsh_testing::Headless::start(config).expect("headless 启动");
        app.wait_for("返回偏好设置").expect("返回按钮");
        let texts = app.screen().texts().join(" | ");
        for expected in ["应用规则", "写进 keymap.jsonc：层用 ", "新增规则", "作用对象", "还没有规则"] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        // 按返回：headless 下窗口打不开（只记日志），但不能 panic；本窗口没开过，hide 什么都不做
        app.press("返回偏好设置").expect("按返回");
        assert!(super::super::open_names().is_empty());
    }
}
