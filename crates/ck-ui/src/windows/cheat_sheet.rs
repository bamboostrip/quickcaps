//! 快捷键速查表窗口：旧版 `renderCheatSheet` 的移植。
//!
//! 小窗外壳（标题随语言 = 窗口标题、右上角「N 条」标签、关闭按钮）+ 搜索框（出现即聚焦）+ 按层分组的键位表：
//! 每行 = 键帽（空格分段、段间 `+`，见 [`widgets::kbd_chips`]）+ 说明（引擎给的 `label`，没有就用
//! `keymap::describe_action` 说动作）。数据来自 `/qxe/commands`（`{layer, keys, action, label}`），按层名首次出现
//! 的顺序分组，空层名归「默认层」；关键字大小写不敏感地匹配 keys / label / 层名，没有匹配显示「没有匹配的快捷键」，
//! 引擎一条都没给显示占位说明。标签有搜索时是「shown / total 条」，否则「N 条」。
//!
//! 刷新：打开时拉一次（旧版如此），另外配置重载（`/qxf/config/reloaded`）和引擎再次 show 本窗口时重拉——
//! 旧版隐藏后再显示不重拉，这里顺带刷新，免得显示过期的键位。接线方式同 which-key（任务随窗口生命周期）。
//! 纯逻辑（解析 / 分组 / 过滤 / 计数）不依赖 NSH，可以单测。
use nsh_core::prelude::*;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::{
    ipc,
    widgets,
    windows::preferences::{
        keymap,
        l10n,
        settings::{self, TagKind},
    },
};

/// `/qxe/commands` 的一条（`{layer, keys, action, label}`）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CommandItem {
    pub layer: String,
    /// 原始写法，如 `cx-shift-f1 ctrl-b`。
    pub keys: String,
    /// 引擎给的说明（已按当前语言）；空则用 [`keymap::describe_action`]。
    pub label: String,
    /// 动作短写法（字符串或对象）。
    pub action: Value,
}

/// 一个层分组（保持层名首次出现的顺序）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CommandGroup {
    pub name: String,
    pub items: Vec<CommandItem>,
}

/// 速查表当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CsState {
    /// 拉过一次（成功或失败）。
    pub loaded: bool,
    pub items: Vec<CommandItem>,
    /// 最近一次拉取的失败原因（横幅原样显示）。
    pub error: Option<String>,
    /// 搜索框里的关键字（原样，过滤时再 trim / 小写）。
    pub keyword: String,
}

/// 空层名显示成的组名（旧版 `it.layer || "默认层"`）。
pub const DEFAULT_LAYER: &str = "默认层";

/// 解析 `/qxe/commands` 的回复：`items[]` 里不是对象的跳过，缺的字段按空。
pub fn parse_items(reply: &Value) -> Vec<CommandItem> {
    reply["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|it| it.is_object())
                .map(|it| CommandItem {
                    layer: it["layer"].as_str().unwrap_or_default().to_owned(),
                    keys: it["keys"].as_str().unwrap_or_default().to_owned(),
                    label: it["label"].as_str().unwrap_or_default().to_owned(),
                    action: it["action"].clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 按层分组：组名 = `layer`，空则「默认层」；组按首次出现的顺序，组内保持引擎给的顺序。
pub fn group_items(items: &[CommandItem]) -> Vec<CommandGroup> {
    let mut groups: Vec<CommandGroup> = Vec::new();
    for item in items {
        let name = if item.layer.is_empty() { DEFAULT_LAYER } else { item.layer.as_str() };
        let group = match groups.iter_mut().position(|g| g.name == name) {
            Some(index) => &mut groups[index],
            None => {
                groups.push(CommandGroup { name: name.to_owned(), items: Vec::new() });
                groups.last_mut().expect("刚推进去")
            }
        };
        group.items.push(item.clone());
    }
    groups
}

/// 搜索关键字规范化（旧版 `String(kw).trim().toLowerCase()`）。
pub fn normalize_query(keyword: &str) -> String {
    keyword.trim().to_lowercase()
}

/// 一条是否匹配：关键字为空全匹配；否则 keys / label / 组名任一小写包含。
pub fn matches(item: &CommandItem, group: &str, query: &str) -> bool {
    query.is_empty()
        || item.keys.to_lowercase().contains(query)
        || l10n::translate(&item.label).to_lowercase().contains(query)
        || group.to_lowercase().contains(query)
}

/// 过滤分组：没有行的组不显示；返回 (可见的组, 可见行数)。
pub fn filter_groups(groups: &[CommandGroup], keyword: &str) -> (Vec<CommandGroup>, usize) {
    let query = normalize_query(keyword);
    let mut shown = 0;
    let visible = groups
        .iter()
        .filter_map(|group| {
            let items: Vec<CommandItem> = group
                .items
                .iter()
                .filter(|item| matches(item, &group.name, &query))
                .cloned()
                .collect();
            if items.is_empty() {
                return None;
            }
            shown += items.len();
            Some(CommandGroup { name: group.name.clone(), items })
        })
        .collect();
    (visible, shown)
}

/// 行说明：有 `label` 用它，否则 [`keymap::describe_action`]（旧版 `it.label ? userText(it.label) : describeAction(it.action)`）。
pub fn row_label(item: &CommandItem) -> String {
    if item.label.is_empty() {
        keymap::describe_action(&item.action)
    } else {
        // 引擎给的 label 是中文源串（动作说明），英文界面下要按当前语言翻译。
        l10n::translate(&item.label)
    }
}

/// 标题行标签：有搜索「shown / total 条」，否则「total 条」。
pub fn count_text(shown: usize, total: usize, filtered: bool) -> String {
    if filtered {
        l10n::tr_format("{} / {} 条", &[&shown.to_string(), &total.to_string()])
    } else {
        l10n::tr_format("{} 条", &[&total.to_string()])
    }
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<CsState> {
    global::<CsState>()
}

/// 拉一次 `/qxe/commands` 写进状态（保留当前关键字）。
pub async fn fetch(state: Signal<CsState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::COMMANDS, Value::Null).await {
        Ok(reply) => {
            let items = parse_items(&reply);
            // 反复 show（快速连按快捷键）时列表多半没变：不写信号就不触发整窗重建。
            let unchanged = state.with_untracked(|s| s.loaded && s.error.is_none() && s.items == items);
            if unchanged {
                log::debug!("速查表: {} 条键位（无变化）", items.len());
            } else {
                log::info!("速查表: {} 条键位，{} 个层", items.len(), group_items(&items).len());
                state.update(|s| {
                    s.items = items;
                    s.loaded = true;
                    s.error = None;
                });
            }
        }
        Err(e) => {
            log::warn!("读取速查表失败: {e}");
            state.update(|s| {
                s.loaded = true;
                s.error = Some(e);
            });
        }
    }
}

/// 引擎再次显示本窗口？`/qxf/window/action`（或 `/qxf/show-window`）的 `window` 是速查表且 `action` 为 show / toggle。
pub fn is_show_event(v: &Value) -> bool {
    is_show_event_for(v, "cheat-sheet")
}

/// [`is_show_event`] 的通用版：某个窗口的 show 事件（`window` 接受 PascalCase，缺省 action 为 show）。
pub fn is_show_event_for(v: &Value, window: &str) -> bool {
    let path = v["path"].as_str().unwrap_or("");
    if path != ck_core::ipc::routes::EVT_WINDOW_ACTION && path != ck_core::ipc::routes::EVT_SHOW_WINDOW {
        return false;
    }
    let name = super::canonical_window(v["data"]["window"].as_str().unwrap_or(""));
    // 引擎发的是小写名；PascalCase 先规范化，其余大小写不敏感
    let action = v["data"]["action"].as_str().unwrap_or("show");
    // toggle 也可能把面板重新显示出来：同样刷新（隐藏时若数据没变会被 fetch 的无变化判断跳过重绘）。
    name.eq_ignore_ascii_case(window) && matches!(action, "show" | "toggle")
}

/// 跟进引擎：拉一次 → 订阅事件（配置重载 / 再次 show 时重拉）。
async fn follow(state: Signal<CsState>) {
    let Some(handle) = ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的 show / 重载事件被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CONFIG_RELOADED || is_show_event(&v) => {
                fetch(state.clone()).await
            }
            Ok(_) => {}
            // 慢了丢几条不要紧：下次 show / 重载会整份重拉
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `cheat-sheet` 窗口的内容。
#[component]
pub fn CheatSheet() -> impl IntoElement {
    let state = state();
    super::bind_escape_to_hide("cheat-sheet");
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 搜索框 + 分组列表（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<CsState>) -> AnyElement {
    let title = move || {
        crate::locale::signal().get();
        super::window_title("cheat-sheet", crate::locale::current()).to_owned()
    };
    let tag_state = state.clone();
    let count = move || {
        crate::locale::signal().get();
        tag_state.with(|s| {
            if !s.loaded {
                return "…".to_owned();
            }
            let (_, shown) = filter_groups(&group_items(&s.items), &s.keyword);
            count_text(shown, s.items.len(), !normalize_query(&s.keyword).is_empty())
        })
    };
    // 受控搜索框：文本跟全局 CsState.keyword 走，关窗再开时输入框和过滤结果不会分叉。
    let keyword_state = state.clone();
    let keyword_value = state.clone();
    let search = widgets::search_box_with(
        move || keyword_value.with(|s| s.keyword.clone()),
        l10n::tr("搜索键位 / 动作 / 层…"),
        true,
        move |text: &str| keyword_state.update(|s| s.keyword = text.to_owned()),
    );
    // 标题行尾部：计数标签 + 关闭按钮（旧版 `.mini-head` 里的 `#cs-count` 与 `.mini-close`）
    let trailing = view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .child(settings::tag(count, TagKind::Light))
        .child(widgets::close_button("cheat-sheet"))
        .into_element();
    widgets::mini(
        title,
        Some(trailing),
        view()
            .flex_1()
            .flex_col()
            .px(px(11.2))
            .pt(px(8.4))
            .child(search)
            .child(scroll().flex_1().pt(px(8.4)).pb(px(8.4)).child(dynamic(move || list(state.clone()))))
            .into_element(),
    )
}

/// 分组列表：随状态整块重画（数据量小，重建最省事）。
fn list(state: Signal<CsState>) -> AnyElement {
    // 读一下语言信号：切换语言时列表（含引擎 label 的翻译）跟着重画。
    crate::locale::signal().get();
    let s = state.get();
    let placeholder = |text: &'static str| widgets::empty_hint(l10n::tr(text)).into_element();
    if !s.loaded {
        return placeholder("加载中…");
    }
    if let Some(err) = &s.error {
        return view()
            .flex_col()
            .child(settings::danger_banner(err.clone()))
            .child(placeholder("当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。"))
            .into_element();
    }
    if s.items.is_empty() {
        return placeholder("当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。");
    }
    let (groups, _) = filter_groups(&group_items(&s.items), &s.keyword);
    if groups.is_empty() {
        return placeholder("没有匹配的快捷键");
    }
    view()
        .flex_col()
        .children(groups.into_iter().map(group))
        .into_element()
}

/// 一个层分组：组头（层名 + 行数）+ 行。
fn group(group: CommandGroup) -> AnyElement {
    let count = group.items.len().to_string();
    view()
        .flex_col()
        .mb(px(12.6))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .pb(px(4.9))
                .mb(px(6.3))
                .border_b_1()
                .border_color(widgets::border_light())
                .child(text(group.name).text_size(px(10.9)).text_color(widgets::strong()))
                .child(view().flex_1())
                .child(widgets::mono(count).text_size(px(9.8)).text_color(widgets::mute())),
        )
        .children(group.items.iter().map(row))
        .into_element()
}

/// 一行（`.cx-list-item.cs-row`）：键帽 + 说明（最多 3 行，约 4.5em）。
fn row(item: &CommandItem) -> AnyElement {
    widgets::list_item()
        .child(widgets::kbd_chips(&item.keys))
        .child(
            text(row_label(item))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(11.5))
                .line_height(px(16.7))
                .text_color(widgets::foreground())
                .number_of_lines(3),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(layer: &str, keys: &str, label: &str, action: &str) -> CommandItem {
        CommandItem {
            layer: layer.to_owned(),
            keys: keys.to_owned(),
            label: label.to_owned(),
            action: json!(action),
        }
    }

    #[test]
    fn parse_items_is_lenient() {
        let items = parse_items(&json!({ "items": [
            { "layer": "base", "keys": "cx-a", "label": "全选", "action": "ctrl-a" },
            "junk", 7,
            { "keys": "cx-b" },
        ] }));
        assert_eq!(items.len(), 2, "不是对象的跳过");
        assert_eq!(items[0].label, "全选");
        assert_eq!(items[1].layer, "", "缺的字段按空");
        assert_eq!(items[1].action, Value::Null);
        assert!(parse_items(&Value::Null).is_empty());
        assert!(parse_items(&json!({ "items": "nope" })).is_empty());
    }

    #[test]
    fn groups_keep_first_appearance_order_and_name_empty_layers() {
        let groups = group_items(&[
            item("", "cx-a", "A", ""),
            item("nav", "cx-j", "下", ""),
            item("", "cx-b", "B", ""),
            item("nav", "cx-k", "上", ""),
            item("base", "cx-c", "C", ""),
        ]);
        assert_eq!(groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["默认层", "nav", "base"]);
        assert_eq!(groups[0].items.len(), 2, "空层名都归默认层");
        assert_eq!(groups[1].items[1].keys, "cx-k", "组内保持引擎顺序");
        assert!(group_items(&[]).is_empty());
    }

    #[test]
    fn kbd_chips_split_like_legacy() {
        assert_eq!(widgets::split_chords("cx-shift-f1 ctrl-b"), vec![vec!["cx", "shift", "f1"], vec!["ctrl", "b"]]);
        assert_eq!(widgets::split_chords(""), Vec::<Vec<String>>::new(), "旧版 String(keys ?? ...)：空串没有键帽");
        assert_eq!(widgets::split_chords("  a--b "), vec![vec!["a", "b"]], "空段 / 空键丢弃");
        assert_eq!(widgets::split_chords("cx-."), vec![vec!["cx", "."]]);
    }

    #[test]
    fn filter_is_case_insensitive_over_keys_label_and_layer() {
        let groups = group_items(&[
            item("Base", "cx-shift-F1", "全选", ""),
            item("base", "cx-b", "Bold", ""),
            item("nav", "cx-j", "下移", ""),
        ]);
        let (all, shown) = filter_groups(&groups, "");
        assert_eq!(shown, 3);
        assert_eq!(all.len(), 3, "层名大小写不同就是不同的组（旧版 Map 的键是原样层名）");
        // 键位：大小写不敏感，前后空白忽略
        let (hit, shown) = filter_groups(&groups, "  SHIFT-f1 ");
        assert_eq!(shown, 1);
        assert_eq!(hit[0].name, "Base");
        // 说明
        let (hit, shown) = filter_groups(&groups, "bold");
        assert_eq!((hit.len(), shown), (1, 1));
        assert_eq!(hit[0].items[0].keys, "cx-b");
        // 层名
        let (hit, _) = filter_groups(&groups, "NAV");
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].items[0].label, "下移");
        // 没有匹配：空
        let (none, shown) = filter_groups(&groups, "zzz");
        assert!(none.is_empty());
        assert_eq!(shown, 0);
    }

    #[test]
    fn count_tag_and_row_labels_follow_legacy() {
        assert_eq!(count_text(3, 3, false), "3 条");
        assert_eq!(count_text(1, 3, true), "1 / 3 条");
        assert_eq!(count_text(0, 0, false), "0 条");
        assert_eq!(l10n::translate_in("en-US", &count_text(1, 3, true)), "1 / 3 entries");
        assert_eq!(l10n::translate_in("en-US", &count_text(0, 0, false)), "0 entries");
        assert_eq!(row_label(&item("", "cx-a", "全选", "ctrl-a")), "全选");
        assert_eq!(row_label(&item("", "cx-.", "", "shift-ctrl-right")), "发送按键 shift-ctrl-right", "空说明用 describe_action");
        assert_eq!(row_label(&item("", "cx-a", "", "layer_pop")), "退出当前层");
    }

    #[test]
    fn show_event_matches_this_window_only() {
        assert!(is_show_event(&json!({ "path": "/qxf/window/action", "data": { "window": "cheat-sheet", "action": "show" } })));
        assert!(is_show_event(&json!({ "path": "/qxf/window/action", "data": { "window": "cheat-sheet", "action": "toggle" } })), "toggle 也可能重新显示面板");
        assert!(is_show_event(&json!({ "path": "/qxf/show-window", "data": { "window": "CheatSheet" } })), "缺省 action 为 show，PascalCase 也认");
        assert!(!is_show_event(&json!({ "path": "/qxf/window/action", "data": { "window": "cheat-sheet", "action": "hide" } })));
        assert!(!is_show_event(&json!({ "path": "/qxf/window/action", "data": { "window": "clipboard", "action": "show" } })));
        assert!(!is_show_event(&json!({ "path": "/qxf/config/reloaded", "data": {} })));
        assert!(is_show_event_for(&json!({ "path": "/qxf/window/action", "data": { "window": "Clipboard", "action": "show" } }), "clipboard"), "大小写不敏感");
        assert!(!is_show_event_for(&json!({ "path": "/qxf/window/action", "data": { "window": "clipboard", "action": "show" } }), "cheat-sheet"));
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<CsState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedCheatSheet() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: CsState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<CsState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedCheatSheet>());
        config.viewport = size(px(860.0), px(620.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    fn items() -> Vec<CommandItem> {
        vec![
            item("QuickCaps 1.0 (Windows)", "cx-.", "发送按键: shift-ctrl-right", "shift-ctrl-right"),
            item("QuickCaps 1.0 (Windows)", "cx-0", "激活窗口 10", "activate_window"),
            item("", "cx-m-a ctrl-b", "", "ctrl-a"),
        ]
    }

    #[test]
    fn cheat_sheet_renders_groups_filter_and_empty_states_headless() {
        let mut app = mount(CsState { loaded: true, items: items(), ..Default::default() });
        app.wait_for("3 条").expect("计数标签");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "快捷键速查表", "QuickCaps 1.0 (Windows)", "2", "cx", ".", "shift", "ctrl", "right",
            "发送按键: shift-ctrl-right", "激活窗口 10", "默认层", "1", "m", "a", "+", "ctrl", "b", "发送按键 ctrl-a",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        // 占位符不在 texts() 里，用选择器查（同偏好设置页的测试）
        assert!(app.screen().matches("text:搜索键位 / 动作 / 层…").expect("selector"), "搜索框占位符: {texts}");
        assert!(!texts.contains("加载中…"), "{texts}");
        drop(app);

        // 搜索：只剩匹配的行，标签变成 shown / total
        let mut app = mount(CsState { loaded: true, items: items(), keyword: " CX-M ".into(), error: None });
        app.wait_for("1 / 3 条").expect("过滤后的计数");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("发送按键 ctrl-a"), "{texts}");
        assert!(!texts.contains("激活窗口 10"), "不匹配的行不显示: {texts}");
        // 搜索框是受控的：关窗再开（全局 keyword 还在）时输入框必须显示同一个关键字，不能是空框。
        assert!(
            app.screen().matches("text: CX-M ").expect("selector"),
            "搜索框应显示全局关键字: {texts}"
        );
        drop(app);

        // 没有匹配
        let mut app = mount(CsState { loaded: true, items: items(), keyword: "zzz".into(), error: None });
        app.wait_for("没有匹配的快捷键").expect("无匹配");
        drop(app);

        // 引擎一条都没给：占位说明 + 0 条
        let mut app = mount(CsState { loaded: true, items: vec![], ..Default::default() });
        app.wait_for("0 条").expect("0 条");
        app.wait_for("当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。").expect("占位说明");
        drop(app);

        // 没加载完：加载中 + …；拉取失败：红色横幅
        let mut app = mount(CsState::default());
        app.wait_for("…").expect("加载中的计数");
        app.wait_for("加载中…").expect("加载中");
        drop(app);
        let mut app = mount(CsState { loaded: true, error: Some("boom".into()), ..Default::default() });
        app.wait_for("boom").expect("失败横幅");
    }
}
