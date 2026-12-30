//! 尚未迁移的各窗口的占位内容（Phase 0）：窗口名 + 当前语言 + 主题 + 窗口 kind + 引擎连接状态。
//! hud / toast / which-key（Phase 1）、cheat-sheet / clipboard / keyboard-map / app-info / apps（Phase 3）
//! 已有真实实现，不再走这里；只剩 command-pad / edit-keymap / ipc-debug。
//! 普通窗口铺主题底色；透明浮层（hud / toast / which-key）根视图不铺底色，只画一张半透明卡片，
//! 这样一眼能看出窗口确实是透明的。
use nsh_base::theme;
use nsh_core::{desktop::WindowKind, prelude::*};

use crate::locale;

pub(crate) fn stub(name: &'static str) -> AnyElement {
    let spec = super::spec(name).unwrap_or_else(|| panic!("未知窗口 {name}"));
    let overlay = matches!(spec.kind, WindowKind::Overlay);
    // 内容每次打开窗口时重做，所以打开那一刻的状态就够了
    let engine = match crate::ipc::handle() {
        Some(h) if h.is_connected() => "已连接",
        Some(_) => "未连接",
        None => "未启动",
    };
    let kind = format!("{:?}", spec.kind);
    let muted = move || theme().muted_foreground;
    let rows = view()
        .items_center()
        .gap(px(10.0))
        .child(
            text(move || super::window_title(name, locale::signal().get().0).to_owned())
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(text(move || format!("window: {name}")).text_color(muted))
        .child(text(move || format!("locale: {}", locale::signal().get().0)).text_color(muted))
        .child(
            text(move || {
                format!(
                    "theme: {} / appearance: {}",
                    crate::theme::preferred(),
                    if dark() { "dark" } else { "light" }
                )
            })
            .text_color(muted),
        )
        .child(text(move || format!("kind: {kind}")).text_color(muted))
        .child(text(move || format!("engine: {engine}")).text_color(muted));
    if overlay {
        view()
            .flex_1()
            // 窗口是 box-none：根视图自己也要 box-none，空白处才把点击让给下面的窗口，
            // 只有卡片（有视图、接收指针的地方）可点
            .pointer_events(PointerEvents::BoxNone)
            .items_center()
            .justify_center()
            .child(
                view()
                    .px(px(24.0))
                    .py(px(16.0))
                    .rounded(px(10.0))
                    .bg(move || theme().background.opacity(0.92))
                    .child(rows),
            )
            .into_element()
    } else {
        view()
            .flex_1()
            .items_center()
            .justify_center()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(rows)
            .into_element()
    }
}
