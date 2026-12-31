//! 「通用」标签页：旧版 `renderGeneral` 的移植。
//!
//! 五张卡：外观（主题 / 语言分段选择）、启动（开机自启 / 窗口关闭时直接重开）、快捷键行为（速查表两个开关）、
//! 剪贴板（三个数字 + 保存）、运行状态（端口 / 目录 / 配置 / 运行时长 + 暂停 / 退出）。
//! 主题：点选即 `theme::apply` 原地切外观，再 `set_settings({general:{theme}})`；
//! 语言：乐观切换（先 `locale::apply`），失败回滚并 toast（同旧版）。
use nsh_core::prelude::*;

use super::{l10n, settings::{self, ButtonKind}, store::{self, PrefsState}};

/// 本页主体：h1 + 五张卡（`.box:not(:last-child)` 间距 1.5rem）。
pub fn tab(state: Signal<PrefsState>) -> AnyElement {
    view()
        .flex_col()
        .w_full()
        .gap(px(22.0))
        .child(settings::page_title(l10n::tr("通用")))
        .child(appearance(state.clone()))
        .child(startup(state.clone()))
        .child(behavior(state.clone()))
        .child(clipboard(state.clone()))
        .child(runtime(state))
        .into_element()
}

/// 主题分段：跟随系统 / 浅色 / 深色。选中值来自设置（没加载时用 CK_THEME）。
pub const THEMES: &[(&str, &str)] = &[("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")];
/// 语言分段。
pub const LOCALES: &[(&str, &str)] = &[("zh-CN", "中文"), ("en-US", "English")];

fn appearance(state: Signal<PrefsState>) -> AnyElement {
    let theme_sel = {
        let state = state.clone();
        move || state.with(|s| s.theme()).to_owned()
    };
    let pick_theme = move |value: &'static str| {
        // 先切外观（立即生效、不等引擎），再落盘；失败只记日志（旧版 .catch(() => {})）
        crate::theme::apply(value);
        spawn(async move {
            if let Err(e) = store::set_settings(serde_json::json!({ "general": { "theme": value } })).await {
                log::warn!("保存主题失败: {e}");
            }
        });
    };
    let locale_sel = {
        let state = state.clone();
        move || state.with(|s| s.locale()).to_owned()
    };
    let pick_locale = move |value: &'static str| {
        // 乐观切换：只改界面；失败回滚并提示（引擎确认后 EVT_LOCALE 还会再 apply 一次，幂等）
        let previous = crate::locale::current();
        crate::locale::apply(value);
        spawn(async move {
            if let Err(e) = store::set_settings(serde_json::json!({ "general": { "locale": value } })).await {
                crate::locale::apply(previous);
                settings::toast_raw(&l10n::tr_format("语言切换失败: {}", &[&e]));
            }
        });
    };
    settings::section(
        l10n::tr("外观"),
        settings::rows(vec![
            settings::row(
                l10n::tr("主题"),
                Some(settings::help_text(l10n::tr("跟随系统会随 Windows 的浅色/深色设置自动切换"))),
                settings::segmented(THEMES, theme_sel, pick_theme),
            ),
            settings::row(
                l10n::tr("语言"),
                Some(settings::help_text(l10n::tr("界面语言会同步到所有窗口"))),
                settings::segmented(LOCALES, locale_sel, pick_locale),
            ),
        ]),
    )
}

fn startup(state: Signal<PrefsState>) -> AnyElement {
    let _ = state;
    settings::section(
        l10n::tr("启动"),
        settings::rows(vec![
            settings::toggle_row(
                "general",
                "is_start_at_login",
                l10n::tr("开机自动启动"),
                l10n::tr("写入 HKCU\\...\\Run，随 Windows 启动"),
            ),
            settings::toggle_row(
                "window_binding",
                "is_launch_app_without_confirmation",
                l10n::tr("窗口关闭时直接重开程序"),
                l10n::tr("开启后直接重开；关闭时需要连按两次"),
            ),
        ]),
    )
}

fn behavior(state: Signal<PrefsState>) -> AnyElement {
    let _ = state;
    settings::section(
        l10n::tr("快捷键行为"),
        settings::rows(vec![
            settings::toggle_row(
                "cheat_sheet",
                "is_close_on_caps_up",
                l10n::tr("速查表随 CapsLock 收起"),
                l10n::tr("按住类绑定打开速查表时，松开别名修饰键隐藏（直接快捷键不自动收起）"),
            ),
            settings::toggle_row(
                "cheat_sheet",
                "is_window_pined",
                l10n::tr("速查表常驻"),
                l10n::tr("开启后不会自动收起"),
            ),
        ]),
    )
}

/// 一份草稿信号：初值取设置里的数字，设置被别处改了就跟着重置。
///
/// 先在 computed 里收窄到这一个值，再交给 linked_signal：PrefsState 是 global 信号，
/// 每秒的 tick 都会通知，直接监听它会每秒把正在输入的内容冲掉。
fn number_draft(
    state: Signal<PrefsState>,
    ns: &'static str,
    key: &'static str,
    default: u32,
) -> nsh_core::element::LinkedSignal<String> {
    let saved = computed({
        let state = state.clone();
        move || state.with(|s| s.u32(ns, key).unwrap_or(default))
    });
    nsh_core::element::linked_signal(move || saved.get().to_string())
}

/// 剪贴板三连数字 + 保存：保存时用当前草稿校验，非法弹「保存失败」，成功 toast。
fn clipboard(state: Signal<PrefsState>) -> AnyElement {
    let max_history = number_draft(state.clone(), "clipboard", "max_history_size", 200);
    let thumb_w = number_draft(state.clone(), "clipboard", "thumbnail_width", 320);
    let thumb_h = number_draft(state, "clipboard", "thumbnail_height", 200);
    let set = |draft: &nsh_core::element::LinkedSignal<String>| {
        let draft = *draft;
        move |s: &str| draft.set(s.to_owned())
    };
    let read = |draft: &nsh_core::element::LinkedSignal<String>| { let draft = *draft; move || draft.get() };
    let max_field = settings::number_field(read(&max_history), 110.0, set(&max_history));
    let w_field = settings::number_field(read(&thumb_w), 80.0, set(&thumb_w));
    let h_field = settings::number_field(read(&thumb_h), 80.0, set(&thumb_h));
    let save = move || {
        let (max, w, h) = (max_history.get_untracked(), thumb_w.get_untracked(), thumb_h.get_untracked());
        spawn(async move {
            let (max, w, h) = match (settings::parse_u32(&max), settings::parse_u32(&w), settings::parse_u32(&h)) {
                (Some(max), Some(w), Some(h)) => (max, w, h),
                _ => {
                    settings::alert_raw(l10n::tr_format("保存失败: {}", &[&l10n::translate("请输入有效的非负整数")])).await;
                    return;
                }
            };
            match store::set_settings(serde_json::json!({
                "clipboard": { "max_history_size": max, "thumbnail_width": w, "thumbnail_height": h }
            }))
            .await
            {
                Ok(_) => settings::toast("剪贴板设置已保存"),
                Err(e) => settings::alert_raw(l10n::tr_format("保存失败: {}", &[&e])).await,
            }
        });
    };
    settings::section(
        l10n::tr("剪贴板"),
        settings::rows(vec![
            settings::row(
                l10n::tr("历史条数上限"),
                Some(settings::help_text(l10n::tr("超出后自动丢弃最旧的记录"))),
                max_field,
            ),
            settings::row(
                l10n::tr("缩略图尺寸"),
                Some(settings::help_text(l10n::tr("图片历史的缩略图最大宽高"))),
                view().flex_row().items_center().gap(px(6.0)).child(w_field).child(h_field).into_element(),
            ),
            settings::button_group(vec![settings::button(l10n::tr("保存"), ButtonKind::Primary, save)]),
        ]),
    )
}

/// 运行时长的值（键值表「已运行」那一行；整句翻译，数字惰性）：`N 秒 · 键位 N 条 / N 层`。
pub fn uptime_line(uptime_secs: u64, items: Option<u64>, layers: Option<u64>) -> String {
    l10n::translate(&format!(
        "{} 秒 · 键位 {} 条 / {} 层",
        uptime_secs,
        items.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        layers.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
    ))
}

/// 暂停按钮文案：按当前状态二选一。
pub fn pause_label(paused: bool) -> &'static str {
    if paused { "恢复 快键 QuickCaps" } else { "暂停 快键 QuickCaps" }
}

fn runtime(state: Signal<PrefsState>) -> AnyElement {
    let text_of = |pick: fn(&PrefsState) -> String| {
        let state = state.clone();
        // 读一下 tick：每秒一拍让运行时长重绘
        move || state.with(|s| {
            let _ = s.tick;
            pick(s)
        })
    };
    let port = text_of(|s| s.env["socket_port"].as_u64().map(|v| v.to_string()).unwrap_or_else(|| "-".into()));
    let data_dir = text_of(|s| s.env["data_dir"].as_str().unwrap_or("-").to_owned());
    let config_path = text_of(|s| s.env["config_path"].as_str().unwrap_or("-").to_owned());
    let uptime = text_of(|s| uptime_line(s.uptime_secs(), s.status["item_count"].as_u64(), s.status["layer_count"].as_u64()));
    let paused = {
        let state = state.clone();
        move || state.with(|s| s.paused())
    };
    let toggle_pause = move || {
        spawn(async move {
            let reply = match crate::ipc::handle() {
                Some(handle) => handle.request(ck_core::ipc::routes::TOGGLE_PAUSE, serde_json::Value::Null).await,
                None => Err(crate::locale::tr("尚未连接到引擎（QuickCaps.exe 是否在运行？）")),
            };
            match reply {
                Ok(reply) => {
                    let paused = reply["paused"].as_bool().unwrap_or(false);
                    store::state().update(|s| {
                        if let Some(env) = s.env.as_object_mut() {
                            env.insert("paused".into(), serde_json::json!(paused));
                        }
                    });
                    settings::toast(if paused { "已暂停" } else { "已启用" });
                }
                Err(e) => settings::toast_raw(&l10n::tr_format("暂停切换失败: {}", &[&e])),
            }
        });
    };
    let quit = move || {
        spawn(async move {
            if let Some(handle) = crate::ipc::handle() {
                if let Err(e) = handle.request(ck_core::ipc::routes::QUIT, serde_json::Value::Null).await {
                    log::warn!("退出引擎失败: {e}");
                }
            }
        });
    };
    settings::section(
        l10n::tr("运行状态"),
        view()
            .flex_col()
            .child(settings::kv_table(
                63.0,
                vec![
                    (l10n::tr("引擎端口").into_reactive(), port.into_reactive()),
                    (l10n::tr("数据目录").into_reactive(), data_dir.into_reactive()),
                    (l10n::tr("配置文件").into_reactive(), config_path.into_reactive()),
                    (l10n::tr("已运行").into_reactive(), uptime.into_reactive()),
                ],
            ))
            .child(settings::button_group(vec![
                settings::button(move || l10n::translate(pause_label(paused())), ButtonKind::Light, toggle_pause),
                settings::button(l10n::tr("退出 快键 QuickCaps"), ButtonKind::DangerLight, quit),
            ])),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime_line_translates_as_a_whole() {
        assert_eq!(uptime_line(120, Some(300), Some(5)), "120 秒 · 键位 300 条 / 5 层");
        assert_eq!(l10n::translate_in("en-US", &uptime_line(120, Some(300), Some(5))), "120s · Keymap 300 bindings / 5 layers");
        assert_eq!(l10n::translate_in("en-US", &uptime_line(0, None, None)), "0s · Keymap - bindings / - layers");
    }

    #[test]
    fn pause_label_follows_state() {
        assert_eq!(pause_label(false), "暂停 快键 QuickCaps");
        assert_eq!(pause_label(true), "恢复 快键 QuickCaps");
        assert_eq!(l10n::translate_in("en-US", pause_label(false)), "Pause QuickCaps");
    }
}
