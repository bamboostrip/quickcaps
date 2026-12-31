//! 「关于」标签页：旧版 `renderAbout` 的移植。界面一行写的是 NSH。
use nsh_base::theme;
use nsh_core::prelude::*;

use super::{
    l10n,
    settings::{self, ButtonKind},
    store::{self, PrefsState},
};

/// 主题循环顺序（关于页按钮）：跟随系统 → 浅色 → 深色 → 跟随系统。
pub const THEME_CYCLE: &[&str] = &["system", "light", "dark"];

/// 循环里的下一个主题；不认识的值从「跟随系统」起。
pub fn next_theme(current: &str) -> &'static str {
    // 不认识的值按 system 算，下一个就是 light
    let index = THEME_CYCLE.iter().position(|t| *t == current).map_or(0, |i| i) + 1;
    THEME_CYCLE[index % THEME_CYCLE.len()]
}

/// 主题偏好 → toast 文案（`主题：跟随系统` / `主题：浅色` / `主题：深色`）。
pub fn theme_label(pref: &str) -> String {
    let name = match crate::theme::parse_pref(pref) {
        "light" => "浅色",
        "dark" => "深色",
        _ => "跟随系统",
    };
    l10n::translate(&format!("主题：{name}"))
}

pub fn tab(state: Signal<PrefsState>) -> AnyElement {
    let version = move || state.with(|s| s.env["app_version"].as_str().unwrap_or("").to_owned());
    let data_dir = move || state.with(|s| s.env["data_dir"].as_str().unwrap_or("-").to_owned());
    let open_sheet = move || {
        if let Err(e) = crate::windows::apply_action("cheat-sheet", "show") {
            log::warn!("打开速查表失败: {e}");
        }
    };
    let cycle_theme = move || {
        let next = next_theme(store::state().with(|s| s.theme()));
        crate::theme::apply(next);
        spawn(async move {
            match store::set_settings(serde_json::json!({ "general": { "theme": next } })).await {
                Ok(_) => settings::toast_raw(&theme_label(next)),
                Err(e) => log::warn!("保存主题失败: {e}"),
            }
        });
    };
    let tr = |source: &'static str| {
        move || {
            crate::locale::signal().get();
            l10n::translate(source)
        }
    };
    view()
        .flex_col()
        .w_full()
        .gap(px(22.0))
        .child(settings::page_title(l10n::tr("关于")))
        .child(
            settings::box_card()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(14.0))
                        .pb(px(14.0))
                        .child(
                            view()
                                .size(px(44.0))
                                .rounded(px(12.0))
                                .bg(move || theme().primary)
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .child(
                                    text("快")
                                        .text_size(px(22.0))
                                        .line_height(px(26.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(move || theme().primary_foreground),
                                ),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    text(move || format!("{} v{}", tr("快键 QuickCaps")(), version()))
                                        .text_size(px(15.0))
                                        .line_height(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(crate::widgets::strong()),
                                )
                                .child(
                                    settings::help_text(l10n::tr("CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板、多方案切换。")),
                                ),
                        ),
                )
                .child(settings::kv_table(
                    76.0,
                    vec![
                        (l10n::tr("引擎").into_reactive(), tr("Rust + Win32 (WH_KEYBOARD_LL / SendInput)").into_reactive()),
                        (l10n::tr("界面").into_reactive(), tr("NSH（Native Shell）纯 Rust").into_reactive()),
                        (l10n::tr("IPC").into_reactive(), tr("axum WebSocket（origin + token）").into_reactive()),
                        (l10n::tr("数据目录").into_reactive(), data_dir.into_reactive()),
                    ],
                ))
                .child(settings::button_group(vec![
                    settings::button(l10n::tr("打开速查表"), ButtonKind::Light, open_sheet),
                    settings::button(l10n::tr("切换明/暗主题"), ButtonKind::Light, cycle_theme),
                ])),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_cycles_system_light_dark() {
        assert_eq!(next_theme("system"), "light");
        assert_eq!(next_theme("light"), "dark");
        assert_eq!(next_theme("dark"), "system");
        assert_eq!(next_theme("weird"), "light", "不认识的值按 system 起");
    }

    #[test]
    fn theme_labels_translate() {
        assert_eq!(theme_label("system"), "主题：跟随系统");
        assert_eq!(l10n::translate_in("en-US", &theme_label("light")), "Theme: Light");
        assert_eq!(l10n::translate_in("en-US", &theme_label("dark")), "Theme: Dark");
        assert_eq!(l10n::translate_in("en-US", &theme_label("system")), "Theme: System");
    }
}
