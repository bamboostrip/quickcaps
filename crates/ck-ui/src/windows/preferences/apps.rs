//! 「应用规则」标签页：旧版 `renderAppsTab`（`appsHtml` + `appsWire`）的移植。
//!
//! 上方「新增规则」表单：作用对象（整层 / 单个键位）、层级（下拉，层名来自 `/qxe/config`）、应用（逗号分隔）、
//! 键位模式下多出 键位 / 动作 两个框，添加规则 → `/qxe/app-rules/add`。下方规则表：`/qxe/app-rules` 拉成平铺的行
//! （每个层：有自动激活应用就是一行「整层」，每个 when 条目一行「键位」），删除 → `/qxe/app-rules/remove`。
//! 本页有自己的 `follow` 任务拉 `/qxe/app-rules`（同方案页），配置重载事件再拉。
//!
//! 纯逻辑（行解析、请求体组装 / 校验）不依赖 NSH，可以单测。
use nsh_core::prelude::*;
use nsh_core::element::linked_signal;
use serde_json::{Value, json};

use crate::widgets;

use super::{
    l10n,
    settings::{self, ButtonKind, TagKind},
    store,
};

/// 规则类型：整层自动激活，或单个键位的应用专属覆盖。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleMode {
    Layer,
    Binding,
}

impl RuleMode {
    /// 请求体 / 下拉里的值（同旧版 `<option value>`）。
    pub fn id(self) -> &'static str {
        match self {
            RuleMode::Layer => "layer",
            RuleMode::Binding => "binding",
        }
    }

    /// 表格「类型」列的标签。
    pub fn tag_label(self) -> &'static str {
        match self {
            RuleMode::Layer => "整层",
            RuleMode::Binding => "键位",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == "binding" { RuleMode::Binding } else { RuleMode::Layer }
    }
}

/// 作用对象下拉（值, 文案）。
pub const MODES: &[(&str, &str)] = &[("layer", "整层：匹配应用时自动激活该层"), ("binding", "单个键位：只在匹配应用里换动作")];

/// 规则表的一行（旧版 `draw()` 的 rows）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRow {
    pub mode: RuleMode,
    pub layer: String,
    pub apps: Vec<String>,
    /// 整层行为空串（删除时原样传回，同旧版）。
    pub keys: String,
    /// 引擎给的条目说明（键位行）。
    pub label: String,
}

impl RuleRow {
    /// 「动作」列：键位行显示条目说明，整层行是固定文案。
    pub fn description(&self) -> String {
        match self.mode {
            RuleMode::Binding => self.label.clone(),
            RuleMode::Layer => l10n::translate("匹配时自动激活该层"),
        }
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// `/qxe/app-rules` 的回复 → 平铺的行（不是对象的层 / 条目跳过）。
pub fn parse_rules(reply: &Value) -> Vec<RuleRow> {
    let mut rows = Vec::new();
    for layer in reply["layers"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
        if !layer.is_object() {
            continue;
        }
        let name = layer["name"].as_str().unwrap_or_default().to_owned();
        let auto_apps = strings(&layer["auto_apps"]);
        if !auto_apps.is_empty() {
            rows.push(RuleRow { mode: RuleMode::Layer, layer: name.clone(), apps: auto_apps, keys: String::new(), label: String::new() });
        }
        for item in layer["when_items"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
            if !item.is_object() {
                continue;
            }
            rows.push(RuleRow {
                mode: RuleMode::Binding,
                layer: name.clone(),
                apps: strings(&item["apps"]),
                keys: item["keys"].as_str().unwrap_or_default().to_owned(),
                label: item["label"].as_str().unwrap_or_default().to_owned(),
            });
        }
    }
    rows
}

/// 新增表单的输入（已 trim）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRule {
    pub mode: RuleMode,
    pub layer: String,
    pub apps: String,
    pub keys: String,
    pub action: String,
}

/// 校验并组装 `/qxe/app-rules/add` 的请求体：`{mode, layer, apps, keys, action: action || null}`
/// （`apps` 原样传，逗号分隔由引擎拆）。应用为空 → 「请填写应用」；键位模式没填键位 → 「键位模式下需要填键位」。
pub fn add_payload(rule: &NewRule) -> Result<Value, &'static str> {
    let apps = rule.apps.trim();
    let keys = rule.keys.trim();
    let action = rule.action.trim();
    if apps.is_empty() {
        return Err("请填写应用");
    }
    if rule.mode == RuleMode::Binding && keys.is_empty() {
        return Err("键位模式下需要填键位");
    }
    Ok(json!({
        "mode": rule.mode.id(),
        "layer": rule.layer,
        "apps": apps,
        "keys": keys,
        "action": if action.is_empty() { Value::Null } else { json!(action) },
    }))
}

/// `/qxe/app-rules/remove` 的请求体：`{mode, layer, keys}`。
pub fn remove_payload(row: &RuleRow) -> Value {
    json!({ "mode": row.mode.id(), "layer": row.layer, "keys": row.keys })
}

/// `/qxe/config` 里全部层的名字（下拉选项；顺序同引擎）。
pub fn layer_names(config: &Value) -> Vec<String> {
    config["layers"]
        .as_array()
        .map(|layers| {
            layers
                .iter()
                .filter(|l| l.is_object())
                .filter_map(|l| l["name"].as_str().or_else(|| l["id"].as_str()).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// 本页数据：`/qxe/app-rules` 的行（全局信号，引擎线程）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AppState {
    /// 拉成功过一次。
    pub loaded: bool,
    pub rows: Vec<RuleRow>,
    /// 最近一次拉取的失败原因（横幅原样显示，同旧版）。
    pub error: Option<String>,
}

pub fn state() -> Signal<AppState> {
    global::<AppState>()
}

async fn fetch(state: Signal<AppState>) {
    let Some(handle) = crate::ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::APP_RULES, Value::Null).await {
        Ok(reply) => state.set(AppState { loaded: true, rows: parse_rules(&reply), error: None }),
        Err(e) => {
            log::warn!("读取应用规则失败: {e}");
            state.update(|s| {
                s.error = Some(e);
                s.loaded = true;
            });
        }
    }
}

/// 拉列表 → 订阅配置重载事件再拉。
async fn follow(state: Signal<AppState>) {
    let Some(handle) = crate::ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取：避免拉取与订阅之间到达的 EVT_CONFIG_RELOADED 被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        tokio::select! {
            message = events.recv() => match message {
                Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CONFIG_RELOADED => fetch(state.clone()).await,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
            // 引擎晚于界面启动（离线横幅的「启动引擎」）：失败状态里定时重试，连上后自动恢复。
            _ = timer(std::time::Duration::from_secs(2)) => {
                if state.with(|s| !s.loaded || s.error.is_some()) {
                    fetch(state.clone()).await;
                }
            }
        }
    }
}

/// 本页主体（组件：订阅任务归它所有，切走标签页就停，切回来重拉）。
pub fn tab() -> AnyElement {
    apps().into_element()
}

#[component]
pub fn Apps() -> impl IntoElement {
    let state = state();
    spawn(follow(state.clone()));
    view()
        .flex_col()
        .w_full()
        .gap(px(22.0))
        .child(settings::page_title(l10n::tr("应用规则")))
        .child(hint_line())
        .child(form_card())
        .child(list_card(state))
        .into_element()
}

/// 标题下的一句说明：写进 keymap.jsonc：层用 `activation.type = auto_app`，条目用 `when.apps`。
fn hint_line() -> AnyElement {
    let seg = |s: &'static str| text(l10n::tr(s)).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    let code = |s: &'static str| widgets::mono(s).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .mt(px(-12.0))
        .child(seg("写进 keymap.jsonc：层用 "))
        .child(code("activation.type = auto_app"))
        .child(seg("，条目用 "))
        .child(code("when.apps"))
        .into_element()
}

/// 表单左侧标签（旧版 `.field-label.is-small .label`）。
fn form_label(label: &'static str) -> AnyElement {
    text(l10n::tr(label))
        .w(px(63.0))
        .pt(px(7.0))
        .text_size(px(12.5))
        .line_height(px(16.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(widgets::strong())
        .into_element()
}

fn form_row(label: &'static str, control: AnyElement) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .py(px(6.0))
        .child(form_label(label))
        .child(control)
        .into_element()
}

/// 表单右侧一列：控件 + 可选说明。
fn field(control: AnyElement, help: Option<AnyElement>) -> AnyElement {
    view().flex_col().flex_1().min_w(px(0.0)).child(control).children(help).into_element()
}

/// 「新增规则」卡：作用对象 / 层级 / 应用（+ 键位模式下 键位 / 动作）+ 添加规则。
fn form_card() -> AnyElement {
    let mode = signal(RuleMode::Layer);
    // 层名列表（memo：只有列表真的变了才通知；状态里每秒一拍的 tick 改的是别的字段，不算变化）
    let layer_names = computed(|| store::state().with(|s| layer_names(&s.config)));
    // 选中的层跟列表走：列表变了（配置重载）就退回第一个，用户选的值保留到那时——旧版每次重画表单
    // 也是默认第一项。用 `linked_signal`（NSH 给「effect 里写信号」的替代品，0.12.0 不在 prelude 里）；
    // 之前是 effect 里 `layer.set(..)`，NSH 调试构建会警告 a signal was written in an effect。
    let layer = linked_signal(move || layer_names.get().first().cloned().unwrap_or_default());
    let apps = signal(String::new());
    let keys = signal(String::new());
    let action = signal(String::new());
    let set = |draft: &Signal<String>| {
        let draft = draft.clone();
        move |s: &str| draft.set(s.to_owned())
    };
    let mode_pick = settings::select(
        MODES,
        {
            let mode = mode.clone();
            move || mode.get().id().to_owned()
        },
        move |value| mode.set(RuleMode::parse(value)),
    );
    let layer_pick = settings::select_named(
        move || layer_names.get(),
        move || layer.get(),
        move |value: &str| layer.set(value.to_owned()),
    );
    let apps_field = settings::text_field(
        {
            let apps = apps.clone();
            move || apps.get()
        },
        "code.exe, windowsterminal.exe",
        300.0,
        set(&apps),
    );
    let binding_fields = when(
        {
            let mode = mode.clone();
            move || mode.get() == RuleMode::Binding
        },
        move || {
            // 每次展开都重建两个输入框；草稿在信号里，收起再展开不丢
            let keys_field = settings::text_field(
                {
                    let keys = keys.clone();
                    move || keys.get()
                },
                "例如 cx-a",
                300.0,
                {
                    let keys = keys.clone();
                    move |s: &str| keys.set(s.to_owned())
                },
            );
            let action_field = settings::text_field(
                {
                    let action = action.clone();
                    move || action.get()
                },
                "例如 ctrl-left 或 clipboard_paste",
                300.0,
                {
                    let action = action.clone();
                    move |s: &str| action.set(s.to_owned())
                },
            );
            view()
                .flex_col()
                .child(form_row("键位", field(keys_field, None)))
                .child(form_row("动作", field(action_field, None)))
                .into_element()
        },
    );
    let add = move || {
        let rule = NewRule {
            mode: mode.get_untracked(),
            layer: layer.get_untracked(),
            apps: apps.get_untracked(),
            keys: keys.get_untracked(),
            action: action.get_untracked(),
        };
        spawn(async move {
            let payload = match add_payload(&rule) {
                Ok(payload) => payload,
                Err(message) => {
                    settings::alert_raw(l10n::translate(message)).await;
                    return;
                }
            };
            let Some(handle) = crate::ipc::handle() else {
                settings::alert_raw(l10n::translate("尚未连接到引擎（QuickCaps.exe 是否在运行？）")).await;
                return;
            };
            match handle.request(ck_core::ipc::routes::APP_RULES_ADD, payload).await {
                Ok(_) => {
                    settings::toast("规则已写入 keymap.jsonc");
                    let _ = store::load_all(store::state()).await;
                    fetch(state()).await;
                }
                Err(e) => settings::alert_raw(l10n::tr_format("添加失败: {}", &[&e])).await,
            }
        });
    };
    settings::section(
        l10n::tr("新增规则"),
        view()
            .flex_col()
            // 两个下拉同宽（260），与旧版两个 `select.is-fullwidth` 等宽的样子一致
            .child(form_row("作用对象", field(view().w(px(260.0)).child(mode_pick).into_element(), None)))
            .child(form_row("层级", field(layer_pick, None)))
            .child(form_row("应用", field(apps_field, Some(settings::field_help(l10n::tr("可执行文件名或窗口标题片段，逗号分隔"))))))
            .child(binding_fields)
            .child(settings::button_group(vec![settings::button(l10n::tr("添加规则"), ButtonKind::Primary, add)]))
            .into_element(),
    )
}

/// 规则列表卡：加载中 / 失败横幅 / 空状态 / 表格（类型 | 层级 | 应用 | 键位 | 动作 | 删除）。
fn list_card(state: Signal<AppState>) -> AnyElement {
    let list = {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            state.with(|s| match (s.loaded, &s.error) {
                (false, _) => widgets::empty_hint(l10n::tr("加载中…")).into_element(),
                (true, Some(e)) => settings::danger_banner(format!("{}: {e}", l10n::translate("读取应用规则失败"))).into_element(),
                (true, None) if s.rows.is_empty() => empty_state(),
                (true, None) => table(s.rows.clone(), state.clone()),
            })
        }
    };
    settings::box_card().child(dynamic(list)).into_element()
}

/// 空状态：还没有规则 + 两个例子（等宽片段可换行）。
fn empty_state() -> AnyElement {
    let seg = |s: &'static str| text(l10n::tr(s)).text_size(px(12.5)).line_height(px(18.0)).text_color(widgets::mute());
    let code = |s: &'static str| widgets::mono(s).text_size(px(12.5)).line_height(px(18.0)).text_color(widgets::mute());
    view()
        .w_full()
        .flex_col()
        .items_center()
        .py(px(28.0))
        .px(px(14.0))
        .gap(px(10.0))
        .child(text(l10n::tr("还没有规则")).text_size(px(12.5)).line_height(px(18.0)).text_color(widgets::mute()))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .items_center()
                .child(seg("比如：让 "))
                .child(code("windowsterminal.exe"))
                .child(seg(" 自动进入某个层，"))
                .child(seg(" 或让 "))
                .child(code("cx-a"))
                .child(seg(" 在终端里改成 "))
                .child(code("ctrl-left"))
                .into_element(),
        )
        .into_element()
}

/// 规则表（旧版 `table.is-fullwidth.is-narrow`）：每行末尾一个删除按钮。
fn table(rows: Vec<RuleRow>, state: Signal<AppState>) -> AnyElement {
    const HEADERS: &[(f32, &str)] = &[(70.0, "类型"), (150.0, "层级"), (0.0, "应用"), (120.0, "键位"), (0.0, "动作"), (64.0, "")];
    let body = rows
        .into_iter()
        .map(|row| {
            let delete = {
                let row = row.clone();
                let state = state.clone();
                move || {
                    let row = row.clone();
                    let state = state.clone();
                    spawn(async move {
                        let Some(handle) = crate::ipc::handle() else { return };
                        match handle.request(ck_core::ipc::routes::APP_RULES_REMOVE, remove_payload(&row)).await {
                            Ok(_) => {
                                settings::toast("规则已删除");
                                let _ = store::load_all(store::state()).await;
                                fetch(state).await;
                            }
                            Err(e) => settings::alert_raw(l10n::tr_format("删除失败: {}", &[&e])).await,
                        }
                    });
                }
            };
            let tag_mode = row.mode;
            let layer_name = row.layer.clone();
            let apps = row.apps.clone();
            let keys = row.keys.clone();
            let described = row.clone();
            let description = move || described.description();
            vec![
                settings::tag(move || l10n::translate(tag_mode.tag_label()), TagKind::Light),
                text(move || layer_name.clone()).text_size(px(settings::SMALL)).text_color(widgets::foreground()).into_element(),
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(2.0))
                    .children(apps.iter().cloned().map(|app| settings::tag(move || app.clone(), TagKind::Light)))
                    .into_element(),
                if keys.is_empty() {
                    text("—").text_size(px(settings::SMALL)).text_color(widgets::mute()).into_element()
                } else {
                    widgets::kbd(keys).into_element()
                },
                text(description).text_size(px(settings::SMALL)).text_color(widgets::foreground()).into_element(),
                settings::button(l10n::tr("删除"), ButtonKind::DangerLight, delete),
            ]
        })
        .collect();
    settings::table(HEADERS, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_flatten_layers_like_legacy_draw() {
        let reply = json!({ "layers": [
            { "name": "nav", "auto_apps": ["code.exe", "idea64.exe"], "when_items": [
                { "keys": "cx-a", "apps": ["windowsterminal.exe"], "label": "Home" } ] },
            { "name": "empty", "auto_apps": [], "when_items": [] },
            { "name": "onlywhen", "auto_apps": [], "when_items": [
                { "keys": "cx-b", "apps": ["x.exe"], "label": "Left" }, "junk" ] },
            "junk"
        ] });
        let rows = parse_rules(&reply);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], RuleRow { mode: RuleMode::Layer, layer: "nav".into(), apps: vec!["code.exe".into(), "idea64.exe".into()], keys: String::new(), label: String::new() });
        assert_eq!(rows[0].description(), "匹配时自动激活该层");
        assert_eq!(rows[1], RuleRow { mode: RuleMode::Binding, layer: "nav".into(), apps: vec!["windowsterminal.exe".into()], keys: "cx-a".into(), label: "Home".into() });
        assert_eq!(rows[1].description(), "Home");
        assert_eq!(rows[2].layer, "onlywhen");
        assert!(parse_rules(&Value::Null).is_empty());
        assert!(parse_rules(&json!({ "layers": [] })).is_empty());
    }

    #[test]
    fn add_payload_validates_like_apps_wire() {
        let base = NewRule { mode: RuleMode::Layer, layer: "nav".into(), apps: "code.exe, wt.exe".into(), keys: "".into(), action: "".into() };
        assert_eq!(
            add_payload(&base).unwrap(),
            json!({ "mode": "layer", "layer": "nav", "apps": "code.exe, wt.exe", "keys": "", "action": null })
        );
        // 空应用 → 请填写应用
        assert_eq!(add_payload(&NewRule { apps: "  ".into(), ..base.clone() }).unwrap_err(), "请填写应用");
        // 键位模式：键位必填；动作可空（null）；都 trim
        let binding = NewRule { mode: RuleMode::Binding, apps: "  wt.exe ".into(), keys: " cx-a ".into(), action: " ctrl-left ".into(), ..base.clone() };
        assert_eq!(
            add_payload(&binding).unwrap(),
            json!({ "mode": "binding", "layer": "nav", "apps": "wt.exe", "keys": "cx-a", "action": "ctrl-left" })
        );
        assert_eq!(add_payload(&NewRule { keys: "  ".into(), ..binding.clone() }).unwrap_err(), "键位模式下需要填键位");
        // 整层模式不要求键位
        assert!(add_payload(&NewRule { mode: RuleMode::Layer, ..binding.clone() }).is_ok());
        assert_eq!(add_payload(&NewRule { action: "".into(), ..binding.clone() }).unwrap()["action"], Value::Null);
    }

    #[test]
    fn remove_payload_and_layer_names_follow_engine_shapes() {
        let row = RuleRow { mode: RuleMode::Binding, layer: "nav".into(), apps: vec![], keys: "cx-a".into(), label: String::new() };
        assert_eq!(remove_payload(&row), json!({ "mode": "binding", "layer": "nav", "keys": "cx-a" }));
        let layer_row = RuleRow { mode: RuleMode::Layer, keys: String::new(), ..row };
        assert_eq!(remove_payload(&layer_row), json!({ "mode": "layer", "layer": "nav", "keys": "" }));
        let config = json!({ "layers": [
            { "name": "base", "id": "b" }, { "id": "nolabel" }, { "name": 7 }, "junk"
        ] });
        assert_eq!(layer_names(&config), vec!["base".to_owned(), "nolabel".to_owned()]);
        assert!(layer_names(&Value::Null).is_empty());
        assert_eq!(RuleMode::parse("binding"), RuleMode::Binding);
        assert_eq!(RuleMode::parse("anything"), RuleMode::Layer);
        assert_eq!(RuleMode::Layer.tag_label(), "整层");
    }
}

/// headless 渲染：注入状态后直接挂本页（同 mod.rs 的 INJECT 模式；follow 任务在没有 IPC 句柄时什么都不写）。
#[cfg(test)]
mod headless {
    use super::*;

    type Injected = (store::PrefsState, AppState);
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Injected>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedApps() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some((prefs, apps)) = injected {
            store::state().set(prefs);
            state().set(apps);
        }
        view().flex_1().px(px(21.0)).py(px(21.0)).child(tab())
    }

    fn mount(injected: Injected) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Injected>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedApps>());
        config.viewport = size(px(1000.0), px(700.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    fn prefs() -> store::PrefsState {
        let mut s = store::PrefsState::default();
        s.online = true;
        s.apply_loaded(
            json!({ "config_path": "C:/x/keymap.jsonc" }),
            json!({ "layers": [ { "name": "quickcaps_1_0_win" }, { "id": "nav" } ] }),
            "{}".to_owned(),
            json!({ "valid": true, "errors": [], "layer_count": 2, "item_count": 0 }),
            json!({ "general": { "theme": "dark", "locale": "zh-CN" } }),
        );
        s
    }

    #[test]
    fn apps_tab_renders_form_list_and_empty_state_headless() {
        // 1. 两条规则（整层 / 键位）：表单 + 表格 + 删除按钮
        let rows = parse_rules(&json!({ "layers": [
            { "name": "quickcaps_1_0_win", "auto_apps": ["code.exe", "idea64.exe"], "when_items": [
                { "keys": "cx-a", "apps": ["windowsterminal.exe"], "label": "Home" } ] }
        ] }));
        let mut app = mount((prefs(), AppState { loaded: true, rows, error: None }));
        app.wait_for("新增规则").expect("表单卡");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "应用规则", "写进 keymap.jsonc：层用 ", "activation.type = auto_app", "when.apps", "新增规则", "作用对象",
            "整层：匹配应用时自动激活该层", "层级", "quickcaps_1_0_win", "应用", "可执行文件名或窗口标题片段，逗号分隔",
            "添加规则", "类型", "整层", "键位", "code.exe", "idea64.exe", "匹配时自动激活该层", "cx-a",
            "windowsterminal.exe", "Home", "—"
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!texts.contains("例如 cx-a"), "键位模式的字段默认收起: {texts}");
        assert_eq!(texts.matches("删除").count(), 2, "每行一个删除按钮: {texts}");
        // 整层模式只有「应用」一个输入框（text: 匹配空输入框的占位符）
        assert!(app.screen().matches("text:code.exe, windowsterminal.exe").expect("selector"), "应用输入框: {texts}");
        assert!(!app.screen().matches("text:例如 cx-a").expect("selector"), "键位框收着: {texts}");
        // 切到「单个键位」：键位 / 动作 两个框出现
        app.press("整层：匹配应用时自动激活该层").expect("打开作用对象下拉");
        app.press("单个键位：只在匹配应用里换动作").expect("选单个键位");
        let texts = app.screen().texts().join(" | ");
        assert!(app.screen().matches("text:例如 cx-a").expect("selector"), "键位框出现: {texts}");
        assert!(app.screen().matches("text:例如 ctrl-left 或 clipboard_paste").expect("selector"), "动作框出现: {texts}");
        // 选完列表收起：触发按钮换成了新选项，列表里另一项也不在了
        assert_eq!(texts.matches("单个键位：只在匹配应用里换动作").count(), 1, "只剩触发按钮上的文案: {texts}");
        assert!(!texts.contains("整层：匹配应用时自动激活该层"), "{texts}");
        // 再按触发按钮重新展开：列表两项都在；点列表之外（区块标题）列表关闭
        app.press("单个键位：只在匹配应用里换动作").expect("重新打开作用对象下拉");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("单个键位：只在匹配应用里换动作"), "{texts}");
        assert!(texts.contains("整层：匹配应用时自动激活该层"), "作用对象列表重新展开: {texts}");
        app.press("单个键位：只在匹配应用里换动作 >> nth=0").expect("再次按触发按钮收起作用对象列表");
        let texts = app.screen().texts().join(" | ");
        assert!(!texts.contains("整层：匹配应用时自动激活该层"), "作用对象列表已关闭: {texts}");
        // 再打开层级下拉（nav 选项出现）
        app.press("quickcaps_1_0_win").expect("按层级下拉");
        let texts = app.screen().texts().join(" | ");
        assert_eq!(texts.matches("nav").count(), 1, "层级列表打开（nav 选项）: {texts}");
        drop(app);

        // 2. 空状态
        let mut app = mount((prefs(), AppState { loaded: true, rows: vec![], error: None }));
        app.wait_for("还没有规则").expect("空状态");
        let texts = app.screen().texts().join(" | ");
        for expected in ["比如：让 ", "windowsterminal.exe", " 自动进入某个层，", " 在终端里改成 ", "ctrl-left"] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!texts.contains("加载中…"), "{texts}");
        drop(app);

        // 3. 拉取失败：红色横幅带原因；4. 没加载完：加载中
        let mut app = mount((prefs(), AppState { loaded: true, rows: vec![], error: Some("boom".into()) }));
        app.wait_for("读取应用规则失败: boom").expect("失败横幅");
        drop(app);
        let mut app = mount((prefs(), AppState::default()));
        app.wait_for("加载中…").expect("加载中");
    }
}
