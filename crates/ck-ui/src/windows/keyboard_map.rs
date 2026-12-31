//! 键盘图窗口：旧版 `renderKeyboardMap` 的移植。
//!
//! 小窗外壳（标题「键盘图（基础层）」+ 关闭按钮）+ 14 列的键盘网格 + 一句「高亮 = 基础层已绑定（悬停看动作）」。
//! 数据来自 `/qxe/config`：启用的层里 `type == "base"` 的那个（没有就第一个启用的层，见 [`base_layer`]）的条目按
//! `keys` 小写建索引；每个键先查 `cx-<键>` 再查 `<键>`（旧版 `bound.get('cx-' + k) || bound.get(k)`，见 [`lookup`]）。
//! 查到的键：主色边框、主色 18% 底色、text-strong；没查到：浅边框、卡片底色、次级字色。格子内边距 7px 4px、圆角 6、0.7rem、居中、间距 5px。
//! 悬停反馈两路：NSH 的 tooltip 浮层（指针停留半秒显示动作说明）+ 底部说明行立即换成
//! 「键 → 动作」——浮层在部分窗口状态/多窗口叠放时不显示，说明行在窗口内，始终可见。
//!
//! 网格与旧版的差别：旧版把 5 行键名摊平塞进 14 列的 CSS grid，第 3~5 行因此错位（shift 接在主行末尾……）。
//! 这里每行仍是旧版那一行的键、顺序不变，只是让宽键（enter / shift / 底行的 ctrl / space）跨列，凑满 14 列。
//!
//! 刷新：打开时拉一次（旧版如此），配置重载 / 引擎再次 show 本窗口时重拉。接线方式同 which-key。
use std::collections::HashMap;

use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::{
    ipc,
    widgets,
    windows::{
        cheat_sheet::is_show_event_for,
        preferences::{keymap, l10n, settings},
    },
};

/// 网格里的一个键：键名 + 跨的列数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: &'static str,
    pub span: u16,
}

const fn k(name: &'static str) -> Key {
    Key { name, span: 1 }
}

const fn w(name: &'static str, span: u16) -> Key {
    Key { name, span }
}

/// 列数（旧版 `grid-template-columns: repeat(14, 1fr)`）。
pub const COLUMNS: u16 = 14;

/// 5 行键名，同旧版 `rows`（宽键跨列，每行恰好 [`COLUMNS`] 列）。
pub const ROWS: &[&[Key]] = &[
    &[k("`"), k("1"), k("2"), k("3"), k("4"), k("5"), k("6"), k("7"), k("8"), k("9"), k("0"), k("-"), k("="), k("backspace")],
    &[k("tab"), k("q"), k("w"), k("e"), k("r"), k("t"), k("y"), k("u"), k("i"), k("o"), k("p"), k("["), k("]"), k("\\")],
    &[k("capslock"), k("a"), k("s"), k("d"), k("f"), k("g"), k("h"), k("j"), k("k"), k("l"), k(";"), k("'"), w("enter", 2)],
    &[w("shift", 2), k("z"), k("x"), k("c"), k("v"), k("b"), k("n"), k("m"), k(","), k("."), k("/"), w("shift", 2)],
    &[w("ctrl", 2), k("win"), k("alt"), w("space", 6), k("alt"), k("win"), w("ctrl", 2)],
];

/// 基础层：启用的层里 `type == "base"` 的那个，没有就第一个启用的层
/// （旧版 `layers.find((l) => l.type === 'base') || layers[0]`）。
/// 与 [`keymap::enabled_layers`] 用同一个过滤（是对象且 `enabled != false`），所以两者下标对齐。
pub fn base_layer(config: &Value) -> Option<keymap::Layer> {
    let enabled: Vec<&Value> = config["layers"]
        .as_array()
        .map(|layers| {
            layers
                .iter()
                .filter(|l| l.is_object() && l["enabled"].as_bool() != Some(false))
                .collect()
        })
        .unwrap_or_default();
    let index = enabled
        .iter()
        .position(|l| l["type"].as_str() == Some("base"))
        .unwrap_or(0);
    keymap::enabled_layers(config).into_iter().nth(index)
}

/// 已绑定索引：条目的 `keys` 小写 → 动作（后出现的覆盖先出现的，同旧版 `new Map(..)`）。
pub fn bound_map(layer: &keymap::Layer) -> HashMap<String, Value> {
    layer
        .items
        .iter()
        .map(|binding| (binding.keys.to_lowercase(), binding.action.clone()))
        .collect()
}

/// 查一个键：先 `cx-<键>` 再 `<键>`（键名小写）。
pub fn lookup<'a>(bound: &'a HashMap<String, Value>, key: &str) -> Option<&'a Value> {
    let key = key.to_lowercase();
    bound
        .get(&format!("cx-{key}"))
        .or_else(|| bound.get(&key))
}

/// 格子分类：已绑定（高亮）/ 未绑定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Bound,
    Unbound,
}

pub fn classify(bound: &HashMap<String, Value>, key: &str) -> CellKind {
    if lookup(bound, key).is_some() {
        CellKind::Bound
    } else {
        CellKind::Unbound
    }
}

/// 键盘图当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KmState {
    /// 拉过一次（成功或失败）。
    pub loaded: bool,
    /// 基础层的已绑定索引。
    pub bound: HashMap<String, Value>,
    /// 最近一次拉取的失败原因（横幅原样显示）。
    pub error: Option<String>,
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<KmState> {
    global::<KmState>()
}

/// 当前鼠标悬停的键名。独立于 [`KmState`]：悬停只重画底部说明行，不重建整张键盘。
pub fn hover_key() -> Signal<Option<&'static str>> {
    global::<Option<&'static str>>()
}

/// 拉一次 `/qxe/config`，取基础层的绑定写进状态。
pub async fn fetch(state: Signal<KmState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::CONFIG, Value::Null).await {
        Ok(reply) => {
            let base = base_layer(&reply["config"]);
            let bound = base.as_ref().map(bound_map).unwrap_or_default();
            // 反复 show（快速连按快捷键）时配置多半没变：不写信号就不触发整窗重建。
            let unchanged = state.with_untracked(|s| s.loaded && s.error.is_none() && s.bound == bound);
            if unchanged {
                log::debug!("键盘图: 配置无变化");
            } else {
                let highlighted = ROWS
                    .iter()
                    .flat_map(|row| row.iter())
                    .filter(|key| classify(&bound, key.name) == CellKind::Bound)
                    .count();
                match &base {
                    Some(base) => log::info!("键盘图: 基础层 {}，{} 条绑定，{} 个键高亮", base.name, bound.len(), highlighted),
                    None => log::info!("键盘图: 配置里没有启用的层"),
                }
                state.update(|s| {
                    s.bound = bound;
                    s.loaded = true;
                    s.error = None;
                });
            }
        }
        Err(e) => {
            log::warn!("读取键盘图失败: {e}");
            state.update(|s| {
                s.loaded = true;
                s.error = Some(e);
            });
        }
    }
}

/// 跟进引擎：拉一次 → 订阅事件（配置重载 / 再次 show 时重拉）。
async fn follow(state: Signal<KmState>) {
    let Some(handle) = ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的重载 / show 事件被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CONFIG_RELOADED || is_show_event_for(&v, "keyboard-map") => {
                fetch(state.clone()).await
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `keyboard-map` 窗口的内容。
#[component]
pub fn KeyboardMap() -> impl IntoElement {
    let state = state();
    super::bind_escape_to_hide("keyboard-map");
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 网格 + 说明（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<KmState>) -> AnyElement {
    let hint_state = state.clone();
    widgets::mini(
        l10n::tr("键盘图（基础层）"),
        Some(widgets::close_button("keyboard-map")),
        widgets::mini_body(
            view()
                .flex_col()
                .child(dynamic(move || grid(state.clone())))
                .child(dynamic(move || hint_line(hint_state.clone())))
                .into_element(),
        ),
    )
}

/// 底部说明行：没悬停时是图例；悬停到某个键时换成「键 → 动作」/「键 → 未绑定」。
fn hint_line(state: Signal<KmState>) -> AnyElement {
    crate::locale::signal().get();
    let s = state.get();
    let hovered = hover_key().get();
    let (label, active) = match hovered {
        Some(key) => {
            let text = lookup(&s.bound, key)
                .map(keymap::describe_action)
                .unwrap_or_else(|| l10n::translate("未绑定"));
            (format!("{key} → {text}"), true)
        }
        None => (l10n::translate("高亮 = 基础层已绑定（悬停看动作）"), false),
    };
    text(label)
        .mt(px(12.0))
        .text_size(px(if active { 12.5 } else { 11.5 }))
        .line_height(px(16.0))
        .text_color(move || {
            if active {
                widgets::strong()()
            } else {
                widgets::secondary()()
            }
        })
        .into_element()
}

/// 网格：没加载完「加载中…」，拉取失败红色横幅，否则 5 行格子。整块随状态重画。
fn grid(state: Signal<KmState>) -> AnyElement {
    // 说明文字按当前语言生成（describe_action 读 locale::current）：语言变了也重画
    crate::locale::signal().get();
    let s = state.get();
    if let Some(err) = &s.error {
        return settings::danger_banner(err.clone()).into_element();
    }
    if !s.loaded {
        return widgets::empty_hint(l10n::tr("加载中…")).into_element();
    }
    view()
        .flex_col()
        .gap(px(6.0))
        .children(ROWS.iter().map(|row| keyboard_row(row, &s.bound)))
        .into_element()
}

fn keyboard_row(row: &[Key], bound: &HashMap<String, Value>) -> AnyElement {
    view()
        .flex_row()
        .gap(px(6.0))
        .children(row.iter().map(|key| cell(key, bound)))
        .into_element()
}

/// 一个键格子（旧版内联 style）：已绑定 = 主色边框 + 主色 18% 底色 + text-strong，悬停显示动作；未绑定 = 浅边框 + 卡片底色 + 次级字色。
fn cell(key: &Key, bound: &HashMap<String, Value>) -> AnyElement {
    // tooltip 的闭包要 'static：把动作克隆出来
    let hit = lookup(bound, key.name).cloned();
    let is_bound = hit.is_some();
    let key_name = key.name;
    let entered = hover_key();
    let left = hover_key();
    let view = view()
        .items_center()
        .justify_center()
        .flex_grow(key.span as f32)
        .basis(px(0.0))
        .min_w(px(0.0))
        .px(px(4.0))
        .py(px(8.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || {
            if is_bound {
                theme().primary.opacity(0.75)
            } else {
                widgets::border_light()()
            }
        })
        .bg(move || {
            if is_bound {
                theme().primary.opacity(0.14)
            } else {
                theme().card
            }
        })
        .on_mouse_enter(move |_: &MouseEvent| entered.set(Some(key_name)))
        .on_mouse_leave(move |_: &MouseEvent| {
            left.update(|hover| {
                if *hover == Some(key_name) {
                    *hover = None;
                }
            })
        })
        .child(
            text(key.name)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .number_of_lines(1)
                .text_color(move || {
                    if is_bound {
                        widgets::strong()()
                    } else {
                        theme().muted_foreground
                    }
                }),
        );
    match hit {
        Some(action) => view.tooltip(tooltip(move || keymap::describe_action(&action))).into_element(),
        None => view.into_element(),
    }
}

/// tooltip 的内容：核心只负责定位 / 延时，样子由我们画（popover 底色、1px 边框、小圆角、0.75rem 字）。
fn tooltip(label: impl Fn() -> String + 'static) -> AnyElement {
    view()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
        .shadow(widgets::soft_shadow())
        .child(
            text(label)
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(move || theme().popover_foreground),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 旧版摊平的 60 个键（按行）。
    const LEGACY: &[&[&str]] = &[
        &["`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", "backspace"],
        &["tab", "q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "[", "]", "\\"],
        &["capslock", "a", "s", "d", "f", "g", "h", "j", "k", "l", ";", "'", "enter"],
        &["shift", "z", "x", "c", "v", "b", "n", "m", ",", ".", "/", "shift"],
        &["ctrl", "win", "alt", "space", "alt", "win", "ctrl"],
    ];

    #[test]
    fn rows_match_legacy_keys_and_fill_fourteen_columns() {
        assert_eq!(ROWS.len(), LEGACY.len());
        for (row, legacy) in ROWS.iter().zip(LEGACY) {
            assert_eq!(row.iter().map(|k| k.name).collect::<Vec<_>>(), *legacy, "键名与顺序同旧版");
            assert_eq!(row.iter().map(|k| k.span).sum::<u16>(), COLUMNS, "每行恰好 {COLUMNS} 列");
        }
    }

    fn layer(name: &str, kind: Option<&str>, enabled: bool, items: Value) -> Value {
        let mut l = json!({ "name": name, "items": items });
        if let Some(kind) = kind {
            l["type"] = json!(kind);
        }
        if !enabled {
            l["enabled"] = json!(false);
        }
        l
    }

    #[test]
    fn base_layer_prefers_typed_base_then_first_enabled() {
        let config = json!({ "layers": [
            layer("nav", Some("layer"), true, json!([])),
            layer("base", Some("base"), true, json!([{ "keys": "cx-a", "action": "ctrl-a" }])),
            layer("dead", Some("base"), false, json!([])),
            "junk",
        ] });
        let base = base_layer(&config).expect("有基础层");
        assert_eq!(base.name, "base", "type == base 的那个，哪怕前面还有别的层");
        assert_eq!(base.items.len(), 1);
        assert_eq!(base.items[0].keys, "cx-a");

        // 没有 type == base 的：第一个启用的层（跳过禁用的）
        let config = json!({ "layers": [
            layer("off", Some("base"), false, json!([])),
            layer("first", None, true, json!([])),
            layer("second", None, true, json!([])),
        ] });
        assert_eq!(base_layer(&config).unwrap().name, "first");
        assert!(base_layer(&json!({ "layers": [] })).is_none());
        assert!(base_layer(&json!({ "layers": [layer("off", None, false, json!([]))] })).is_none(), "只有禁用的层 → 没有");
        assert!(base_layer(&Value::Null).is_none());
    }

    #[test]
    fn lookup_tries_cx_prefix_then_bare_key_lowercase() {
        let mut bound = HashMap::new();
        bound.insert("cx-a".to_owned(), json!("ctrl-a"));
        bound.insert("a".to_owned(), json!("select-all"));
        bound.insert("b".to_owned(), json!("bold"));
        bound.insert("cx-capslock".to_owned(), json!("toggle_caps_lock"));
        assert_eq!(lookup(&bound, "a"), Some(&json!("ctrl-a")), "先 cx-<键>");
        assert_eq!(lookup(&bound, "A"), Some(&json!("ctrl-a")), "键名小写");
        assert_eq!(lookup(&bound, "b"), Some(&json!("bold")), "没有 cx- 前缀的用裸键");
        assert_eq!(lookup(&bound, "capslock"), Some(&json!("toggle_caps_lock")));
        assert_eq!(lookup(&bound, "c"), None);
        assert_eq!(classify(&bound, "a"), CellKind::Bound);
        assert_eq!(classify(&bound, "c"), CellKind::Unbound);

        // bound_map：keys 小写；后出现的覆盖先出现的（同旧版 Map）
        let config = json!({ "layers": [layer("base", Some("base"), true, json!([
            { "keys": "CX-Q", "action": "x" }, { "keys": "cx-w", "action": "y" }, { "keys": "CX-Q", "action": "z" },
        ]))] });
        let map = bound_map(&base_layer(&config).unwrap());
        assert_eq!(map.len(), 2);
        assert_eq!(map["cx-q"], json!("z"));
        assert_eq!(lookup(&map, "q"), Some(&json!("z")));
        assert_eq!(lookup(&map, "w"), Some(&json!("y")));
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<KmState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedKeyboardMap() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: KmState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<KmState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedKeyboardMap>());
        config.viewport = size(px(900.0), px(560.0));
        // hover 需要鼠标：默认 headless 是手机（没有鼠标）；web 端有鼠标，且根视图直接上屏
        config.environment.os = nsh_core::platform::Os::Web;
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    #[test]
    fn keyboard_grid_renders_every_key_headless() {
        let bound = bound_map(&keymap::Layer {
            name: "base".into(),
            items: vec![
                keymap::Binding { keys: "cx-a".into(), action: json!("ctrl-a") },
                keymap::Binding { keys: "space".into(), action: json!("layer_push") },
            ],
        });
        let mut app = mount(KmState { loaded: true, bound, error: None });
        app.wait_for("键盘图（基础层）").expect("标题");
        app.wait_for("高亮 = 基础层已绑定（悬停看动作）").expect("说明");
        // 悬停：底部说明行立即换成「键 → 动作」，不依赖 NSH 的 tooltip 浮层
        app.hover("text:a").expect("悬停到已绑定键 a");
        app.wait_for("a → 发送按键 ctrl-a").expect("悬停动作说明");
        app.hover("text:z").expect("悬停到未绑定键 z");
        app.wait_for("z → 未绑定").expect("未绑定说明");
        let texts = app.screen().texts();
        let joined = texts.join(" | ");
        for key in ["`", "backspace", "tab", "\\", "capslock", "'", "enter", "shift", "space", "ctrl", "win", "alt"] {
            assert!(joined.contains(key), "缺 {key:?}: {joined}");
        }
        assert_eq!(texts.iter().filter(|t| **t == "shift").count(), 2, "两个 shift: {joined}");
        assert_eq!(texts.iter().filter(|t| **t == "ctrl").count(), 2, "两个 ctrl: {joined}");
        assert_eq!(texts.iter().filter(|t| **t == "alt").count(), 2, "两个 alt: {joined}");
        assert_eq!(texts.iter().filter(|t| **t == "win").count(), 2, "两个 win: {joined}");
        assert!(texts.iter().filter(|t| t.starts_with(|c: char| c.is_ascii_digit())).count() >= 10, "数字行: {joined}");
        // tooltip 是悬停才显示的提示浮层（headless 下不排版，文案不在 texts() 里）：运行时用指针停留验证
        assert!(!joined.contains("发送按键 ctrl-a"), "{joined}");
        drop(app);

        let mut app = mount(KmState::default());
        app.wait_for("加载中…").expect("加载中");
        drop(app);
        let mut app = mount(KmState { loaded: true, error: Some("boom".into()), ..Default::default() });
        app.wait_for("boom").expect("失败横幅");
    }
}
