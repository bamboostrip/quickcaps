//! 编辑键位窗口（`edit-keymap`，Normal 760×640）：旧版 `renderEditKeymap` 的移植。
//!
//! 小窗外壳 + 两张卡：
//! 1. **录制按键**：「开始录制」→ `/qxe/keyset/recording-start`，之后每按一键引擎推 `/qxf/keyset/recording {keys}`，
//!    卡片实时显示；「停止」→ `/qxe/keyset/recording-stop`，回复里的 `keys` 落定（回复为空就保留实时值）。录制状态机：
//!    idle → recording（开始）→ idle（停止），只在 recording 时吃事件。
//! 2. **写入层**：目标层（`/qxe/config` 里启用的层）、动作（固定 17 项，文案 [`keymap::describe_action`]）、或键序列（文本）；
//!    「写入 keymap.jsonc」→ `/qxe/config/append-item {layer, keys, action}`，`action` = 键序列 || 所选动作，
//!    `keys` = 录到的键名空白规范化；没录键弹「请先录制按键」，失败弹「写入失败: …」，成功 toast「已写入 layer: keys → action」。
//!
//! 纯逻辑（键名规范化 / 请求体 / 录制状态转移）不依赖 NSH，可以单测。
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{
    ipc,
    widgets,
    windows::preferences::{
        keymap::{self, Layer},
        l10n,
        settings::{self, ButtonKind, SMALL},
    },
};

/// 动作下拉的固定列表（旧版 `actions`）：(id, 文案源串)。文案与 [`keymap::describe_action`] 一致（见测试）。
pub const ACTIONS: &[(&str, &str)] = &[
    ("send_keys", "发送按键"),
    ("clipboard_copy", "复制到槽位"),
    ("clipboard_cut", "剪切到槽位"),
    ("clipboard_paste", "粘贴槽位"),
    ("clipboard_paste_plain", "无格式粘贴槽位"),
    ("bind_window", "绑定当前窗口"),
    ("activate_window", "激活窗口"),
    ("layer_push", "进入层"),
    ("layer_pop", "退出当前层"),
    ("layer_toggle", "切换层"),
    ("layer_swap", "替换层"),
    ("show_preferences", "打开偏好设置"),
    ("show_cheat_sheet", "快捷键速查表"),
    ("show_command_pad", "命令面板"),
    ("edit_keymap", "编辑键位"),
    ("toggle_caps_lock", "切换 CapsLock"),
    ("noop", "无动作"),
];

/// 窗口当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EkState {
    /// 拉过一次 `/qxe/config`（成功或失败）。
    pub loaded: bool,
    /// 最近一次拉取的失败原因（横幅原样显示）。
    pub error: Option<String>,
    /// `/qxe/config` 里启用的层（[`keymap::enabled_layers`]）。
    pub layers: Vec<Layer>,
    /// 目标层下标。
    pub layer_index: usize,
    /// 动作下标（[`ACTIONS`]）。
    pub action_index: usize,
    /// 「或键序列」文本框。
    pub seq: String,
    /// 录到的键名：录制中为引擎实时推来的值，停止后为回复值。
    pub keys: String,
    /// 录制中。
    pub recording: bool,
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<EkState> {
    global::<EkState>()
}

/// 旧版 `(keys || "").replace(/\s+/g, " ").trim()`：任意空白折成一个空格，前后去掉。
pub fn normalize_keys(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 写什么动作：键序列非空用它（trim），否则下拉里选的动作 id。
pub fn chosen_action(seq: &str, action_index: usize) -> String {
    let seq = seq.trim();
    if !seq.is_empty() {
        seq.to_owned()
    } else {
        ACTIONS[action_index.min(ACTIONS.len() - 1)].0.to_owned()
    }
}

/// `/qxe/config/append-item` 的请求体。
pub fn append_payload(layer: &str, keys: &str, action: &str) -> Value {
    json!({ "layer": layer, "keys": keys, "action": action })
}

/// `/qxf/keyset/recording` 事件里的实时键名（缺 `keys` 为 None）。
pub fn live_keys(data: &Value) -> Option<String> {
    data["keys"].as_str().map(str::to_owned)
}

/// 停止回复落定：`r.keys` 非空用它，否则保留实时值（旧版 `r?.keys || keysEl.textContent`）。
pub fn stop_keys(reply: &Value, live: &str) -> String {
    match reply["keys"].as_str() {
        Some(keys) if !keys.is_empty() => keys.to_owned(),
        _ => live.to_owned(),
    }
}

/// 录制状态转移：开始 → recording 且清空实时值；停止 → idle。
pub fn set_recording(state: Signal<EkState>, recording: bool) {
    state.update(|s| {
        s.recording = recording;
        if recording {
            s.keys = String::new();
        }
    })
}

/// 目标层名（没有层为空串；下标越界夹回去）。
pub fn layer_name(s: &EkState) -> String {
    s.layers
        .get(s.layer_index.min(s.layers.len().saturating_sub(1)))
        .map(|l| l.name.clone())
        .unwrap_or_default()
}

/// 拉一次 `/qxe/config`，只留启用的层；目标层下标夹回去。
pub async fn fetch_layers(state: Signal<EkState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::CONFIG, Value::Null).await {
        Ok(reply) => {
            let layers = keymap::enabled_layers(&reply["config"]);
            log::info!("编辑键位: {} 个启用的层", layers.len());
            state.update(|s| {
                s.layer_index = keymap::clamp_layer(s.layer_index, layers.len());
                s.layers = layers;
                s.loaded = true;
                s.error = None;
            })
        }
        Err(e) => {
            log::warn!("读取配置失败: {e}");
            state.update(|s| {
                s.loaded = true;
                s.error = Some(e);
            })
        }
    }
}

/// 跟进引擎：拉一次层 → 订阅事件（录制中吃实时键名；配置重载重拉层）。
async fn follow(state: Signal<EkState>) {
    let Some(handle) = ipc::handle() else {
        fetch_layers(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的 recording / 重载事件被丢掉。
    let mut events = handle.subscribe();
    fetch_layers(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_RECORDING => {
                let Some(keys) = live_keys(&v["data"]) else { continue };
                state.update(|s| {
                    if s.recording {
                        s.keys = keys;
                    }
                });
            }
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CONFIG_RELOADED => fetch_layers(state.clone()).await,
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// 「开始录制」：先进入录制态（引擎的事件一到就显示），再请引擎开录。
pub fn start(state: Signal<EkState>) {
    set_recording(state.clone(), true);
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        if let Err(e) = handle.request(ck_core::ipc::routes::HOTKEY_RECORDING_START, Value::Null).await {
            log::warn!("开始录制失败: {e}");
            set_recording(state.clone(), false);
            settings::toast_raw(&e);
        }
    });
}

/// 「停止」：退出录制态，回复里的键名落定。
pub fn stop(state: Signal<EkState>) {
    set_recording(state.clone(), false);
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        match handle.request(ck_core::ipc::routes::HOTKEY_RECORDING_STOP, Value::Null).await {
            Ok(reply) => state.update(|s| s.keys = stop_keys(&reply, &s.keys)),
            Err(e) => {
                log::warn!("停止录制失败: {e}");
                settings::toast_raw(&e);
            }
        }
    });
}

/// 「写入 keymap.jsonc」：校验有键名，再 `/qxe/config/append-item`。
pub fn write(state: Signal<EkState>) {
    let s = state.get();
    let keys = normalize_keys(&s.keys);
    if keys.is_empty() {
        spawn(async {
            settings::alert("请先录制按键".into()).await;
        });
        return;
    }
    let layer = layer_name(&s);
    let action = chosen_action(&s.seq, s.action_index);
    log::info!("编辑键位写入: {layer}: {keys} → {action}");
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        match handle
            .request(ck_core::ipc::routes::CONFIG_APPEND_ITEM, append_payload(&layer, &keys, &action))
            .await
        {
            Ok(_) => settings::toast_raw(&l10n::tr_format("已写入 {}: {} → {}", &[&layer, &keys, &action])),
            Err(e) => settings::alert_raw(l10n::tr_format("写入失败: {}", &[&e])).await,
        }
    });
}

/// `edit-keymap` 窗口的内容。
#[component]
pub fn EditKeymap() -> impl IntoElement {
    let state = state();
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 两张卡（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<EkState>) -> AnyElement {
    let record_state = state.clone();
    let error = move || record_state.with(|s| s.error.clone());
    // 失败横幅随状态变化：整块重画
    widgets::mini(
        l10n::tr("编辑键位"),
        Some(widgets::close_button("edit-keymap")),
        widgets::mini_body(dynamic(move || {
            let banner = error().map(settings::danger_banner);
            view()
                .flex_col()
                .gap(px(8.4))
                .children(banner)
                .child(record_box(state.clone()))
                .child(write_box(state.clone()))
                .into_element()
        })),
    )
}

/// 旧版 `.field.is-horizontal`：标签（定宽）+ 控件一行。
fn field(label: &'static str, control: impl IntoElement) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .py(px(6.0))
        .child(
            text(l10n::tr(label))
                .w(px(84.0))
                .text_size(px(SMALL))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(widgets::strong()),
        )
        .child(control)
        .into_element()
}

/// 卡 ①：录制按键——说明、录制框（录制中染主色浅底）、开始 / 停止。
fn record_box(state: Signal<EkState>) -> AnyElement {
    let rec = {
        let state = state.clone();
        move || state.with(|s| s.recording)
    };
    let keys = {
        let state = state.clone();
        move || state.with(|s| s.keys.clone())
    };
    let start_state = state.clone();
    settings::box_card()
        .child(settings::section_title(l10n::tr("1. 录制按键")))
        .child(settings::help_text(l10n::tr("点开始后按下组合键，下面会显示可以写进 keymap.jsonc 的键名。")))
        .child(
            view()
                .w_full()
                .items_start()
                .rounded(px(10.0))
                .border_1()
                .border_color(move || if rec() { theme().primary.opacity(0.4) } else { widgets::border()() })
                .py(px(12.0))
                .px(px(14.0))
                .mt(px(8.0))
                .mb(px(8.0))
                .bg(move || if rec() { theme().primary.opacity(0.08) } else { widgets::field_bg()() })
                .flex_col()
                .child(
                    text(l10n::tr("点击开始录制"))
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .text_color(move || if rec() { theme().primary } else { widgets::secondary()() }),
                )
                .child(
                    widgets::mono(move || keys())
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .mt(px(5.0))
                        .text_color(move || if rec() { theme().primary } else { theme().foreground })
                        .number_of_lines(3),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .child(settings::button(l10n::tr("开始录制"), ButtonKind::Primary, move || start(start_state.clone())))
                .child(settings::button(l10n::tr("停止"), ButtonKind::Light, move || stop(state.clone())))
                .into_element(),
        )
        .into_element()
}

/// 卡 ②：写入层——目标层 / 动作 / 或键序列 + 「写入 keymap.jsonc」。
fn write_box(state: Signal<EkState>) -> AnyElement {
    let names = {
        let state = state.clone();
        move || state.with(|s| s.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>())
    };
    let layer_sel = {
        let state = state.clone();
        move || state.with(|s| layer_name(s))
    };
    let pick_layer = {
        let state = state.clone();
        move |name: &str| state.update(|s| s.layer_index = s.layers.iter().position(|l| l.name == name).unwrap_or(0))
    };
    let action_sel = {
        let state = state.clone();
        move || state.with(|s| ACTIONS[s.action_index.min(ACTIONS.len() - 1)].0.to_owned())
    };
    let pick_action = {
        let state = state.clone();
        move |id: &'static str| state.update(|s| s.action_index = ACTIONS.iter().position(|(a, _)| *a == id).unwrap_or(0))
    };
    let seq = {
        let state = state.clone();
        move || state.with(|s| s.seq.clone())
    };
    let seq_change = {
        let state = state.clone();
        move |text: &str| state.update(|s| s.seq = text.to_owned())
    };
    settings::box_card()
        .child(settings::section_title(l10n::tr("2. 写入层")))
        .child(field("目标层", settings::select_named(names, layer_sel, pick_layer)))
        .child(field("动作", settings::select(ACTIONS, action_sel, pick_action)))
        .child(field("或键序列", settings::text_field(seq, "例如 ctrl-a / down*5", 320.0, seq_change)))
        .child(settings::button_group(vec![settings::button(
            l10n::tr("写入 keymap.jsonc"),
            ButtonKind::Primary,
            move || write(state.clone()),
        )]))
        .into_element()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_whitespace_normalised_like_legacy() {
        assert_eq!(normalize_keys("  cx-shift-f1 \n\t ctrl-b  "), "cx-shift-f1 ctrl-b");
        assert_eq!(normalize_keys(""), "");
        assert_eq!(normalize_keys(" \n "), "");
        assert_eq!(normalize_keys("ctrl-a"), "ctrl-a");
    }

    #[test]
    fn append_item_payload_picks_sequence_or_action() {
        assert_eq!(
            append_payload("nav", "cx-a", &chosen_action("", 0)),
            json!({ "layer": "nav", "keys": "cx-a", "action": "send_keys" }),
            "没有键序列：下拉里选的动作 id"
        );
        assert_eq!(
            append_payload("nav", "cx-a", &chosen_action(" ctrl-a / down*5 ", 3)),
            json!({ "layer": "nav", "keys": "cx-a", "action": "ctrl-a / down*5" }),
            "键序列优先且 trim"
        );
        assert_eq!(chosen_action("", usize::MAX), "noop", "下标越界夹到最后一个");
    }

    #[test]
    fn action_labels_match_describe_action() {
        assert_eq!(ACTIONS.len(), 17);
        for (id, label) in ACTIONS {
            assert_eq!(*label, keymap::describe_action(&json!({ "action": id })), "{id}");
            assert!(l10n::translate_in("en-US", label) != *label, "{id} 有英文");
        }
    }

    #[test]
    fn recording_state_machine_applies_live_keys_and_stop_reply() {
        assert_eq!(live_keys(&json!({ "keys": "cx-shift-f1", "count": 1 })).as_deref(), Some("cx-shift-f1"));
        assert_eq!(live_keys(&json!({ "count": 0 })), None);
        // 停止回复：非空落定，空 / 缺省保留实时值
        assert_eq!(stop_keys(&json!({ "recording": false, "keys": "cx-a ctrl-b" }), "live"), "cx-a ctrl-b");
        assert_eq!(stop_keys(&json!({ "keys": "" }), "live"), "live");
        assert_eq!(stop_keys(&json!({}), "live"), "live");
        assert_eq!(stop_keys(&Value::Null, ""), "");
    }

    #[test]
    fn write_strings_translate() {
        assert_eq!(l10n::translate_in("en-US", "请先录制按键"), "Record keys first");
        assert_eq!(l10n::translate_in("en-US", "写入失败: "), "Write failed: ");
        let zh = l10n::tr_format("已写入 {}: {} → {}", &["nav", "cx-a", "ctrl-a"]);
        assert_eq!(zh, "已写入 nav: cx-a → ctrl-a");
        assert_eq!(l10n::translate_in("en-US", "开始录制"), "Start Recording");
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<EkState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedEditKeymap() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: EkState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<EkState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedEditKeymap>());
        config.viewport = size(px(760.0), px(640.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    fn layers() -> Vec<Layer> {
        vec![
            Layer { name: "QuickCaps 1.0 (Windows)".into(), items: vec![] },
            Layer { name: "nav".into(), items: vec![] },
        ]
    }

    #[test]
    fn edit_keymap_renders_both_boxes_headless() {
        let mut app = mount(EkState {
            loaded: true,
            layers: layers(),
            layer_index: 1,
            action_index: 1,
            recording: true,
            keys: "cx-shift-f1".into(),
            ..Default::default()
        });
        app.wait_for("1. 录制按键").expect("卡 ①");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "编辑键位", "点击开始录制", "cx-shift-f1", "开始录制", "停止", "2. 写入层", "目标层", "nav", "动作",
            "复制到槽位", "或键序列", "写入 keymap.jsonc",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(app.screen().matches("text:例如 ctrl-a / down*5").expect("selector"), "键序列占位符: {texts}");
        drop(app);

        // 空闲 + 没有层 + 拉取失败横幅
        let mut app = mount(EkState { loaded: true, error: Some("boom".into()), ..Default::default() });
        app.wait_for("boom").expect("失败横幅");
        app.wait_for("点击开始录制").expect("空闲提示");
        app.wait_for("（无）").expect("没有层");
        app.wait_for("发送按键").expect("动作下拉默认第一项");
    }
}
