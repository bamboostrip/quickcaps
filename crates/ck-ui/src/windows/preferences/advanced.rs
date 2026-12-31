//! 「高级」标签页：旧版 `renderAdvanced` 的移植。
//!
//! 两张卡：序列与时间参数（键序列超时 / 别名轻按阈值 两个数字框 + 启用实验性动作 开关 + 保存到配置文件）、
//! 调试（打开 IPC 调试 / 查看引擎日志 / 清空剪贴板历史 / 退出 快键 QuickCaps）。
//!
//! 三个参数都在 keymap.jsonc 的 `general` 里，**不是**用户设置：保存时把 `store.raw` 按旧版 `stripJsonc` 去注释、
//! 解析成 JSON，改写 `general.{key_sequence_timeout_ms,tap_timeout_ms,experimental_actions}`，再两格缩进序列化写回
//! `/qxe/config/save`（旧版 `JSON.parse(stripJsonc(raw))` → `JSON.stringify(cfg, null, 2)`）。副作用同旧版：
//! 文件里的注释会丢；另外本工作区的 serde_json 按键名排序，写回的键顺序与旧版保留插入顺序不同
//! （引擎自己的 app-rules 写回也是这样）。
//!
//! 纯逻辑（去注释、补丁写回、默认值）不依赖 NSH，可以单测。
use nsh_core::prelude::*;
use serde_json::{Value, json};

use crate::widgets;

use super::{
    l10n,
    settings::{self, ButtonKind},
    store::{self, PrefsState},
};

/// 键序列超时默认值（毫秒）。
pub const SEQ_DEFAULT: u32 = 1200;
/// 别名轻按阈值默认值（毫秒）。
pub const TAP_DEFAULT: u32 = 250;

/// 要写进 `general` 的三个参数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdvancedPatch {
    pub seq_ms: u32,
    pub tap_ms: u32,
    pub experimental: bool,
}

/// `config.general.<key>` 的非负整数：缺省 / 类型不对 / 超范围用默认值（旧版 `g.key ?? 1200`）。
pub fn general_u32(config: &Value, key: &str, default: u32) -> u32 {
    config["general"][key]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(default)
}

/// `config.general.<key>` 的布尔（缺省为假）。
pub fn general_bool(config: &Value, key: &str) -> bool {
    config["general"][key].as_bool().unwrap_or(false)
}

/// 旧版 `Number(x) || default`：空 / 非数字 / 0 都回落到默认值（JS 里 0 是假值）。
pub fn parse_or_default(text: &str, default: u32) -> u32 {
    settings::parse_u32(text).filter(|v| *v > 0).unwrap_or(default)
}

/// 旧版 `stripJsonc` 的逐字移植：块注释、行注释（`//` 前一个字符不是 `:` 的才算，保住 `http://`）、尾逗号。
/// 不认字符串里的 `//`、`/*`（旧版正则也一样）。
pub fn strip_jsonc(text: &str) -> String {
    strip_trailing_commas(&strip_line_comments(&strip_block_comments(text)))
}

/// `/* ... *//* ... */`：没闭合的块注释原样留着（正则匹配不上）。
fn strip_block_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        match rest.find("/*") {
            Some(start) => {
                out.push_str(&rest[..start]);
                match rest[start + 2..].find("*/") {
                    Some(end) => rest = &rest[start + 2 + end + 2..],
                    None => {
                        out.push_str(&rest[start..]);
                        break;
                    }
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

/// 每行第一个前面不是 `:` 的 `//` 起到行尾（不含换行）都去掉，同 `/(^|[^:])\/\/.*$/gm` → `$1`。
fn strip_line_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let cut = body.match_indices("//").find_map(|(at, _)| {
            let guarded = at > 0 && body.as_bytes()[at - 1] == b':';
            (!guarded).then_some(at)
        });
        match cut {
            Some(at) => {
                out.push_str(&body[..at]);
                // 行尾的 \r 留着（JS 的 `.` 不匹配 \r）
                if body.ends_with('\r') {
                    out.push('\r');
                }
                out.push('\n');
            }
            None => out.push_str(line),
        }
    }
    out
}

/// `,` 后面（跳过空白）紧跟 `}` / `]` 的逗号去掉，同 `/(,(\s*[}\]]))/g` → `$2`（匹配后从右括号之后继续扫）。
/// 注意 `$2` 是「空白 + 括号」，要原样留着：只删逗号本身。
fn strip_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(',') {
        let after = &rest[at + 1..];
        let trimmed = after.trim_start();
        let closes = trimmed.starts_with(['}', ']']);
        // 逗号后面的空白和括号是 `$1`，原样留着；正则匹配完从括号之后继续扫，等价于从逗号之后接着找
        // （`\s*[}\]]` 里不会有逗号）
        out.push_str(&rest[..at + usize::from(!closes)]);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// 把补丁写进原文：去注释 → 解析 → 合并 `general` → 两格缩进。解析失败返回错误串（调用方弹「保存失败: …」）。
/// 空原文按 `{}` 处理（旧版 `store.raw || '{}'`）。
pub fn patch_raw_config(raw: &str, patch: &AdvancedPatch) -> Result<String, String> {
    let text = raw.trim();
    let text = if text.is_empty() { "{}" } else { text };
    let mut root: Value = serde_json::from_str(&strip_jsonc(text)).map_err(|e| e.to_string())?;
    let general = root
        .as_object_mut()
        .ok_or_else(|| "配置根节点不是对象".to_owned())?
        .entry("general")
        .or_insert_with(|| json!({}));
    let fields = general.as_object_mut().ok_or_else(|| "general 不是对象".to_owned())?;
    fields.insert("key_sequence_timeout_ms".into(), json!(patch.seq_ms));
    fields.insert("tap_timeout_ms".into(), json!(patch.tap_ms));
    fields.insert("experimental_actions".into(), json!(patch.experimental));
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

/// 本页主体（组件：三个草稿信号归它所有）。
pub fn tab() -> AnyElement {
    advanced().into_element()
}

#[component]
pub fn Advanced() -> impl IntoElement {
    let state = store::state();
    let seq = number_draft(state.clone(), "key_sequence_timeout_ms", SEQ_DEFAULT);
    let tap = number_draft(state.clone(), "tap_timeout_ms", TAP_DEFAULT);
    let experimental = bool_draft(state.clone(), "experimental_actions");
    view()
        .flex_col()
        .w_full()
        .gap(px(22.0))
        .child(settings::page_title(l10n::tr("高级")))
        .child(timing_card(state, seq, tap, experimental))
        .child(debug_card())
        .into_element()
}

/// 一份草稿信号：初值取 `config.general` 里的数字，配置重载了就跟着重置（用户正在输入的草稿只在值相同时不动）。
///
/// 用 computed 收窄到一个值 + linked_signal 派生：PrefsState 是 global 信号，每秒 tick 都会通知；
/// 如果 effect 直接监听 state，用户正在输入的数字/开关状态会每秒被重置成磁盘值。
fn number_draft(state: Signal<PrefsState>, key: &'static str, default: u32) -> nsh_core::element::LinkedSignal<String> {
    let saved = computed({
        let state = state.clone();
        move || state.with(|s| general_u32(&s.config, key, default))
    });
    nsh_core::element::linked_signal(move || saved.get().to_string())
}

/// 布尔草稿（同 [`number_draft`]）。
fn bool_draft(state: Signal<PrefsState>, key: &'static str) -> nsh_core::element::LinkedSignal<bool> {
    let saved = computed({
        let state = state.clone();
        move || state.with(|s| general_bool(&s.config, key))
    });
    nsh_core::element::linked_signal(move || saved.get())
}

/// ① 序列与时间参数卡：两个数字框 + 开关 + 保存到配置文件。
fn timing_card(
    state: Signal<PrefsState>,
    seq: nsh_core::element::LinkedSignal<String>,
    tap: nsh_core::element::LinkedSignal<String>,
    experimental: nsh_core::element::LinkedSignal<bool>,
) -> AnyElement {
    let set = |draft: &nsh_core::element::LinkedSignal<String>| {
        let draft = *draft;
        move |s: &str| draft.set(s.to_owned())
    };
    let read = |draft: &nsh_core::element::LinkedSignal<String>| {
        let draft = *draft;
        move || draft.get()
    };
    let seq_field = settings::number_field(read(&seq), 120.0, set(&seq));
    let tap_field = settings::number_field(read(&tap), 120.0, set(&tap));
    let experimental_toggle = settings::toggle(
        {
            let experimental = experimental.clone();
            move || experimental.get()
        },
        move |on: bool| experimental.set(on),
    );
    let save = move || {
        let patch = AdvancedPatch {
            seq_ms: parse_or_default(&seq.get_untracked(), SEQ_DEFAULT),
            tap_ms: parse_or_default(&tap.get_untracked(), TAP_DEFAULT),
            experimental: experimental.get_untracked(),
        };
        let raw = state.with(|s| s.raw.clone());
        let state = state.clone();
        spawn(async move {
            let raw = match patch_raw_config(&raw, &patch) {
                Ok(raw) => raw,
                Err(e) => {
                    settings::alert_raw(l10n::tr_format("保存失败: {}", &[&e])).await;
                    return;
                }
            };
            let Some(handle) = crate::ipc::handle() else {
                settings::alert_raw(l10n::translate("尚未连接到引擎（QuickCaps.exe 是否在运行？）")).await;
                return;
            };
            match handle.request(ck_core::ipc::routes::CONFIG_SAVE, json!({ "raw": raw })).await {
                Ok(reply) => {
                    let _ = store::load_all(state.clone()).await;
                    match super::keymap::save_outcome(&reply) {
                        super::keymap::SaveOutcome::Reloaded => settings::toast("高级参数已保存"),
                        super::keymap::SaveOutcome::ReloadFailed(detail) => {
                            settings::alert_raw(l10n::tr_format(
                                "配置已写盘但热重载失败，仍在使用上一份可用配置：\n{}",
                                &[&detail],
                            ))
                            .await
                        }
                    }
                }
                Err(e) => settings::alert_raw(l10n::tr_format("保存失败: {}", &[&e])).await,
            }
        });
    };
    settings::section(
        l10n::tr("序列与时间参数"),
        view()
            .flex_col()
            .child(settings::rows(vec![
                settings::row(
                    l10n::tr("键序列超时 (ms)"),
                    Some(settings::help_text(l10n::tr("which-key 等待下一段按键的上限"))),
                    seq_field,
                ),
                settings::row(
                    l10n::tr("别名轻按阈值 (ms)"),
                    Some(settings::help_text(l10n::tr("小于该时长算“轻按 caps”"))),
                    tap_field,
                ),
                settings::row(
                    l10n::tr("启用实验性动作"),
                    Some(settings::help_text(l10n::tr("对应设置项 experimental_actions"))),
                    experimental_toggle,
                ),
            ]))
            .child(settings::button_group(vec![settings::button(
                l10n::tr("保存到配置文件"),
                ButtonKind::Primary,
                save,
            )]))
            .into_element(),
    )
}

/// ② 调试卡：四个按钮 + 可折叠的日志框 + IPC 说明。
fn debug_card() -> AnyElement {
    let log = signal(String::new());
    let log_shown = signal(false);
    let open_ipc = move || {
        if let Err(e) = crate::windows::apply_action("ipc-debug", "show") {
            log::warn!("打开 IPC 调试失败: {e}");
        }
    };
    let view_log = move || {
        let was_shown = log_shown.get_untracked();
        log_shown.update(|shown| *shown = !*shown);
        // 收起后再展开（或第一次展开）才重新拉日志
        if was_shown {
            return;
        }
        let log = log.clone();
        spawn(async move {
            let text = match crate::ipc::handle() {
                Some(handle) => match handle.request(ck_core::ipc::routes::DEBUG_LOG, Value::Null).await {
                    Ok(reply) => reply["log"].as_str().unwrap_or_default().to_owned(),
                    Err(e) => l10n::tr_format("读取日志失败: {}", &[&e]),
                },
                None => l10n::translate("尚未连接到引擎（QuickCaps.exe 是否在运行？）"),
            };
            log.set(if text.is_empty() { l10n::translate("（空）") } else { text });
        });
    };
    let clear_clipboard = move || {
        spawn(async move {
            let reply = match crate::ipc::handle() {
                Some(handle) => handle.request(ck_core::ipc::routes::CLIPBOARD_CLEAR, Value::Null).await,
                None => Err(l10n::translate("尚未连接到引擎（QuickCaps.exe 是否在运行？）")),
            };
            match reply {
                Ok(_) => settings::toast("剪贴板历史已清空"),
                Err(e) => settings::alert_raw(l10n::tr_format("清空失败: {}", &[&e])).await,
            }
        });
    };
    let quit = move || {
        spawn(async move {
            if !settings::confirm("退出 快键 QuickCaps 引擎？".into(), "退出 快键 QuickCaps").await {
                return;
            }
            if let Some(handle) = crate::ipc::handle() {
                if let Err(e) = handle.request(ck_core::ipc::routes::QUIT, Value::Null).await {
                    log::warn!("退出引擎失败: {e}");
                }
            }
        });
    };
    let log_box = when(log_shown, move || {
        let log = log.clone();
        settings::log_box(move || log.get())
    });
    settings::section(
        l10n::tr("调试"),
        view()
            .flex_col()
            .child(view().flex_row().flex_wrap().items_center().gap(px(8.0))
                .child(settings::button(l10n::tr("打开 IPC 调试"), ButtonKind::Primary, open_ipc))
                .child(settings::button(l10n::tr("查看引擎日志"), ButtonKind::Light, view_log))
                .child(settings::button(l10n::tr("清空剪贴板历史"), ButtonKind::Light, clear_clipboard))
                .child(settings::button(l10n::tr("退出 快键 QuickCaps"), ButtonKind::DangerLight, quit))
                .into_element())
            .child(log_box)
            .child(ipc_hint())
            .into_element(),
    )
}

/// IPC 说明：普通字与等宽字交替，可换行（旧版 `.is-size-7.has-text-grey`）。
fn ipc_hint() -> AnyElement {
    let seg = |s: &'static str| text(l10n::tr(s)).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    let code = |s: &'static str| widgets::mono(s).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .pt(px(10.0))
        .child(seg("IPC："))
        .child(code("ws://127.0.0.1:PORT/ws?token=***"))
        .child(seg(" · 路由 "))
        .child(code("/qxe"))
        .child(seg(" 命令、"))
        .child(code("/qxb"))
        .child(seg(" 窗口、"))
        .child(code("/qxf"))
        .child(seg(" 事件。托盘右键菜单里也有「IPC 调试」。"))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_jsonc_matches_the_legacy_regexes() {
        let raw = r#"{
          // 行注释
          "$schema": "https://cdn.jsdelivr.net/gh/x/y/schema.json", /* 块
  注释 */ "version": "1.0",
          "a": 1, // 尾注释
          "b": [1, 2, ],   // 数组尾逗号
          "c": {"d": 2 , },
          "url": "http://example.com/x", // 网址里的 // 不算注释
          "e": "/* 不是块注释 */",
        }"#;
        let stripped = strip_jsonc(raw);
        assert!(!stripped.contains("行注释"), "{stripped}");
        assert!(stripped.contains(r#""$schema": "https://cdn.jsdelivr.net/gh/x/y/schema.json""#), "网址保住: {stripped}");
        assert!(stripped.contains(r#""url": "http://example.com/x""#), "{stripped}");
        // 旧版正则不认字符串：字符串里的 /* … */ 一样被剥掉（原样移植，别改）
        assert!(stripped.contains(r#""e": """#), "{stripped}");
        let v: Value = serde_json::from_str(&stripped).expect("去注释后是合法 JSON");
        assert_eq!(v["b"], json!([1, 2]));
        assert_eq!(v["c"]["d"], json!(2));
        assert_eq!(strip_jsonc("/* 没闭合"), "/* 没闭合");
        assert_eq!(strip_jsonc("a: // x\r\nb"), "a: \r\nb", "CRLF 的 \r 留着");
        // 尾逗号正则 `,\s*[}\]]` → `$1`：括号（和它前面的空白）留着；只删后面直接跟括号的那个逗号
        assert_eq!(strip_jsonc("[1 ,, 2]"), "[1 ,, 2]", "后面是另一个逗号 / 数字都不动");
        assert_eq!(strip_jsonc("[1, 2, , ]"), "[1, 2,  ]", "只删直接跟括号的那个");
        assert_eq!(strip_jsonc("{\"a\": [1,\n\n], }"), "{\"a\": [1\n\n] }", "括号前的换行留着");
        assert_eq!(strip_jsonc("[1, ], ]"), "[1 ] ]", "匹配之后从括号后继续扫");
    }

    #[test]
    fn patch_writes_general_into_raw_json_like_legacy() {
        let raw = "{\n  // 备注\n  \"version\": \"1.0\",\n  \"general\": { \"tap_timeout_ms\": 300, \"experimental_actions\": false, \"future\": 1 },\n  \"layers\": []\n}";
        let out = patch_raw_config(raw, &AdvancedPatch { seq_ms: 900, tap_ms: 180, experimental: true }).unwrap();
        assert!(out.contains("\n  \""), "两格缩进: {out}");
        assert!(!out.contains("//"), "注释没了: {out}");
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["general"]["key_sequence_timeout_ms"], json!(900));
        assert_eq!(v["general"]["tap_timeout_ms"], json!(180));
        assert_eq!(v["general"]["experimental_actions"], json!(true));
        assert_eq!(v["general"]["future"], json!(1), "general 里别的键保留");
        assert_eq!(v["version"], json!("1.0"));
        assert_eq!(v["layers"], json!([]));
        // 没有 general 就建一个；空原文按 {} 处理
        let out = patch_raw_config("{ \"layers\": [] }", &AdvancedPatch { seq_ms: 1200, tap_ms: 250, experimental: false }).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["general"]["tap_timeout_ms"], json!(250));
        let out = patch_raw_config("   ", &AdvancedPatch { seq_ms: 1200, tap_ms: 250, experimental: false }).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 1);
        // 坏原文：报错给调用方弹窗
        assert!(patch_raw_config("{ \"a\": ", &AdvancedPatch { seq_ms: 1, tap_ms: 1, experimental: false }).is_err());
        assert!(patch_raw_config("[1]", &AdvancedPatch { seq_ms: 1, tap_ms: 1, experimental: false }).is_err());
        assert!(patch_raw_config("{ \"general\": 5 }", &AdvancedPatch { seq_ms: 1, tap_ms: 1, experimental: false }).is_err());
    }

    #[test]
    fn defaults_follow_legacy_number_or_default() {
        let config = json!({ "general": { "key_sequence_timeout_ms": 1500, "tap_timeout_ms": 0, "experimental_actions": true } });
        assert_eq!(general_u32(&config, "key_sequence_timeout_ms", SEQ_DEFAULT), 1500);
        assert_eq!(general_u32(&config, "tap_timeout_ms", TAP_DEFAULT), 0, "配置里写 0 就显示 0（旧版 ?? 只管缺省）");
        assert_eq!(general_u32(&config, "missing", SEQ_DEFAULT), 1200);
        assert_eq!(general_u32(&Value::Null, "key_sequence_timeout_ms", SEQ_DEFAULT), 1200);
        assert!(general_bool(&config, "experimental_actions"));
        assert!(!general_bool(&config, "nope"));
        // 输入框：Number(x) || default —— 0 / 空 / 非数字回落默认
        assert_eq!(parse_or_default("800", SEQ_DEFAULT), 800);
        assert_eq!(parse_or_default("0", SEQ_DEFAULT), 1200);
        assert_eq!(parse_or_default("", SEQ_DEFAULT), 1200);
        assert_eq!(parse_or_default("abc", SEQ_DEFAULT), 1200);
        assert_eq!(parse_or_default("-5", SEQ_DEFAULT), 1200);
    }
}

/// headless 渲染：注入状态后直接挂本页（同 mod.rs 的 INJECT 模式）。
#[cfg(test)]
mod headless {
    use super::*;

    type Injected = PrefsState;
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Injected>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedAdvanced() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(prefs) = injected {
            store::state().set(prefs);
        }
        view().flex_1().px(px(21.0)).py(px(21.0)).child(tab())
    }

    fn mount(injected: Injected) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Injected>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedAdvanced>());
        config.viewport = size(px(1000.0), px(700.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    /// 引擎当前的真实默认：1200 / 250 / false（同本机 /qxe/config 的 general）。
    fn prefs(seq: u32, tap: u32, experimental: bool) -> PrefsState {
        let mut s = PrefsState::default();
        s.online = true;
        s.apply_loaded(
            json!({ "config_path": "C:/x/keymap.jsonc" }),
            json!({ "general": { "key_sequence_timeout_ms": seq, "tap_timeout_ms": tap, "experimental_actions": experimental }, "layers": [] }),
            "{}".to_owned(),
            json!({ "valid": true, "errors": [], "layer_count": 0, "item_count": 0 }),
            json!({ "general": { "theme": "dark", "locale": "zh-CN" } }),
        );
        s
    }

    #[test]
    fn advanced_tab_renders_fields_defaults_and_debug_buttons_headless() {
        let mut app = mount(prefs(1200, 250, false));
        app.wait_for("序列与时间参数").expect("第一张卡");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "高级", "序列与时间参数", "键序列超时 (ms)", "which-key 等待下一段按键的上限", "别名轻按阈值 (ms)",
            "小于该时长算“轻按 caps”", "启用实验性动作", "对应设置项 experimental_actions", "保存到配置文件",
            "调试", "打开 IPC 调试", "查看引擎日志", "清空剪贴板历史", "退出 快键 QuickCaps",
            "ws://127.0.0.1:PORT/ws?token=***", "/qxe", "/qxb", "/qxf",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(app.screen().shows("· 路由"), "{texts}");
        assert!(app.screen().shows("命令、"), "{texts}");
        // 两个数字框里是配置的值（text: 也匹配持有该文本的输入框）
        assert!(app.screen().matches("text:1200").expect("selector"), "键序列超时默认值: {texts}");
        assert!(app.screen().matches("text:250").expect("selector"), "轻按阈值默认值: {texts}");
        // 按「查看引擎日志」不崩（日志内容要等 IPC 回复，headless 下不会同步到）
        app.press("查看引擎日志").expect("按查看引擎日志");

        // 配置里缺 general：默认值也能建页（不崩）
        drop(app);
        let mut app = mount(PrefsState::default());
        app.wait_for("保存到配置文件").expect("没数据也能画");
    }

    static INJECT_TICK: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Injected>>> =
        parking_lot::Mutex::new(None);

    /// 挂载本页并在一拍之后模拟 store::follow 的每秒 tick（PrefsState 是 global 信号，任何更新都会通知读者）。
    #[component]
    pub fn TickingAdvanced() -> impl IntoElement {
        let injected = INJECT_TICK.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(prefs) = injected {
            store::state().set(prefs);
        }
        spawn(async {
            timer(std::time::Duration::from_millis(100)).await;
            store::state().update(|s| s.tick = s.tick.wrapping_add(1));
        });
        view().flex_1().px(px(21.0)).py(px(21.0)).child(tab())
    }

    #[test]
    fn editing_a_number_survives_the_per_second_state_tick() {
        *INJECT_TICK.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Injected>();
        *INJECT_TICK.lock() = Some(rx);
        tx.send(prefs(1200, 250, false)).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<TickingAdvanced>());
        config.viewport = size(px(1000.0), px(700.0));
        config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now()).with_frames();
        let mut app = nsh_testing::Headless::start(config).expect("headless 启动");
        app.wait_for("1200").expect("初始值");
        app.type_text("text:1200", "0").expect("在超时输入框末尾输入 0");
        assert!(app.screen().matches("text:12000").expect("selector"), "输入框应显示 12000");
        // run_for 推进虚拟时钟：100ms 后的 tick 会更新全局 PrefsState；旧实现会在这一拍把草稿重置回 1200。
        app.run_for(std::time::Duration::from_millis(300)).expect("推过一拍");
        assert!(
            app.screen().matches("text:12000").expect("selector"),
            "每秒 tick 不能冲掉正在输入的数字: {}",
            app.screen().texts().join(" | ")
        );
    }
}
