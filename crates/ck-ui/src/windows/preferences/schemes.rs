//! 「方案」标签页：旧版 `renderSchemes` 的移植（读到它结尾）。
//!
//! 列表来自 `/qxe/schemes`（进入标签页时拉一次，配置重载事件再拉），每行：复选框（是否生效）+ 名称（内置带标签）
//! + 路径（等宽）+ 有效 / N 个问题 + N 层 / N 条绑定 + 删除（非内置）。勾选 → `/qxe/schemes/active {names}`，
//! 一个都不勾会被拒绝（至少要有一个生效方案）；删除要确认；下方「新建方案」卡：名称 + 模板 + 创建 / 打开方案目录。
//! 纯逻辑（解析、勾选集合、文案）都不依赖 NSH，可以单测。
use nsh_core::prelude::*;
use serde_json::{Value, json};

use crate::widgets;

use super::{
    l10n,
    settings::{self, ButtonKind, TagKind},
};

/// 一个键位方案（`/qxe/schemes` 的 `schemes[]`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub name: String,
    pub path: String,
    pub builtin: bool,
    pub valid: bool,
    /// `errors` 是条数（旧版 `sc.errors + ' 个问题'`）。
    pub errors: u32,
    pub layers: u32,
    pub bindings: u32,
}

/// `/qxe/schemes` 的回复。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SchemeState {
    /// 拉成功过一次。
    pub loaded: bool,
    pub schemes: Vec<Scheme>,
    /// 当前生效的方案名（顺序同引擎）。
    pub active: Vec<String>,
    pub dir: String,
    /// 最近一次拉取的失败原因。
    pub error: Option<String>,
}

/// 全局信号（引擎线程）。
pub fn state() -> Signal<SchemeState> {
    global::<SchemeState>()
}

fn u32_of(v: &Value) -> u32 {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// 解析 `/qxe/schemes`：不是对象的项跳过，缺的字段按空 / 0。
pub fn parse_list(v: &Value) -> SchemeState {
    SchemeState {
        loaded: true,
        schemes: v["schemes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|s| s.is_object())
                    .map(|s| Scheme {
                        name: s["name"].as_str().unwrap_or_default().to_owned(),
                        path: s["path"].as_str().unwrap_or_default().to_owned(),
                        builtin: s["builtin"].as_bool().unwrap_or(false),
                        valid: s["valid"].as_bool().unwrap_or(false),
                        errors: u32_of(&s["errors"]),
                        layers: u32_of(&s["layers"]),
                        bindings: u32_of(&s["bindings"]),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        active: strings(&v["active"]),
        dir: v["dir"].as_str().unwrap_or_default().to_owned(),
        error: None,
    }
}

/// 勾 / 取消一个方案后的生效集合：保持原顺序，新勾的追加到末尾。
pub fn toggled(active: &[String], name: &str, on: bool) -> Vec<String> {
    if on {
        if active.iter().any(|a| a == name) {
            active.to_vec()
        } else {
            let mut next = active.to_vec();
            next.push(name.to_owned());
            next
        }
    } else {
        active.iter().filter(|a| a.as_str() != name).cloned().collect()
    }
}

/// toast 文案 `生效方案：a + b`。
pub fn active_summary(active: &[String]) -> String {
    l10n::translate(&format!("生效方案：{}", active.join(" + ")))
}

/// 有效 / N 个问题。
pub fn validity_label(s: &Scheme) -> String {
    if s.valid {
        l10n::translate("有效")
    } else {
        l10n::translate(&format!("{} 个问题", s.errors))
    }
}

/// `N 层 / N 条绑定`。
pub fn stats_label(s: &Scheme) -> String {
    l10n::translate(&format!("{} 层 / {} 条绑定", s.layers, s.bindings))
}

/// 新建模板（`from`）。
pub const TEMPLATES: &[(&str, &str)] = &[("default", "复制当前默认方案"), ("blank", "空白方案（一个示例层）")];

/// 方案名规则（同引擎 `sanitize`）：非空，只认 ASCII 字母 / 数字 / `-` / `_` / `.`，
/// 且不能以 `.` 开头或包含 `..`（引擎会直接拒绝）。
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

/// 删除确认文案：`删除方案 X？（文件会一起删掉）`。
pub fn delete_confirm(name: &str) -> String {
    format!("删除方案 {}？（文件会一起删掉）", name)
}

/// 生效方案切换串行化：连续快速勾选时，后一个请求必须在前一个之后发出，
/// 否则两个请求带着各自旧的 active 快照互相覆盖，会丢掉一次勾选。
static ACTIVE_LOCK: once_cell::sync::Lazy<tokio::sync::Mutex<()>> =
    once_cell::sync::Lazy::new(|| tokio::sync::Mutex::new(()));

async fn fetch(state: Signal<SchemeState>) {
    let Some(handle) = crate::ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::SCHEMES, Value::Null).await {
        Ok(v) => state.set(parse_list(&v)),
        Err(e) => {
            log::warn!("读取方案列表失败: {e}");
            state.update(|s| {
                s.error = Some(e);
                s.loaded = true;
            });
        }
    }
}

/// 拉列表 → 订阅配置重载事件再拉。
async fn follow(state: Signal<SchemeState>) {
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
    schemes().into_element()
}

#[component]
pub fn Schemes() -> impl IntoElement {
    let state = state();
    spawn(follow(state.clone()));
    view()
        .flex_col()
        .w_full()
        .gap(px(21.0))
        .child(settings::page_title(l10n::tr("键位方案")))
        .child(list_card(state.clone()))
        .child(new_card())
        .into_element()
}

/// 「新建方案」卡：名称（等宽、规则提示、非法红框）+ 模板下拉 + 创建 / 打开方案目录。
fn new_card() -> AnyElement {
    let draft = signal(String::new());
    let template = signal("default");
    let invalid = {
        let draft = draft.clone();
        // 空着不算错（创建时再提示「请填名称」）
        move || { let name = draft.get(); !name.is_empty() && !is_valid_name(&name) }
    };
    let name_field = settings::text_field_with(
        move || draft.get(),
        "例如 vim、idea、游戏宏",
        300.0,
        invalid,
        {
            let draft = draft.clone();
            move |s: &str| draft.set(s.to_owned())
        },
    );
    let template_pick = settings::select(
        TEMPLATES,
        move || template.get().to_owned(),
        move |value| template.set(value),
    );
    let create = move || {
        // 引擎创建方案时会把名字转成小写；界面也先规范化，避免提示名和实际名不一致。
        let name = draft.get_untracked().trim().to_ascii_lowercase();
        let from = template.get_untracked();
        let draft = draft.clone();
        spawn(async move {
            if name.is_empty() {
                settings::alert("请填名称".into()).await;
                return;
            }
            if !is_valid_name(&name) {
                let rule = l10n::translate("只能是字母/数字/-/_");
                settings::alert_raw(l10n::tr_format("创建失败: {}", &[&rule])).await;
                return;
            }
            let Some(handle) = crate::ipc::handle() else { return };
            match handle.request(ck_core::ipc::routes::SCHEMES_CREATE, json!({ "name": name, "from": from })).await {
                Ok(_) => {
                    draft.set(String::new());
                    fetch(state()).await;
                    settings::toast("方案已创建，勾选即可生效");
                }
                Err(e) => settings::alert_raw(l10n::tr_format("创建失败: {}", &[&e])).await,
            }
        });
    };
    let open_dir = move || {
        spawn(async move {
            if let Some(handle) = crate::ipc::handle() {
                if let Err(e) = handle.request(ck_core::ipc::routes::SCHEMES_OPEN_DIR, Value::Null).await {
                    log::warn!("打开方案目录失败: {e}");
                }
            }
        });
    };
    let name_help = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .child(settings::field_help(l10n::tr("只能是字母/数字/-/_，会生成 ")))
        .child(widgets::mono("schemes/<名称>.jsonc").text_size(px(11.0)).text_color(widgets::mute()))
        .into_element();
    let label = |s: &'static str| text(l10n::tr(s)).w(px(52.0)).text_size(px(SMALL_LABEL)).text_color(widgets::secondary()).into_element();
    settings::section(
        l10n::tr("新建方案"),
        view()
            .flex_col()
            .gap(px(9.8))
            .child(view().flex_row().items_start().gap(px(10.0)).child(label("名称")).child(view().flex_col().flex_1().child(name_field).child(name_help)))
            .child(view().flex_row().items_center().gap(px(10.0)).child(label("模板")).child(template_pick))
            .child(settings::button_group(vec![
                settings::button(l10n::tr("创建"), ButtonKind::Primary, create),
                settings::button(l10n::tr("打开方案目录"), ButtonKind::Light, open_dir),
            ])),
    )
}

/// 表单左侧标签的字号。
const SMALL_LABEL: f32 = 12.5;

/// 「当前生效」卡：标题行 + 列表（加载中 / 失败横幅）+ 合并规则说明。
fn list_card(state: Signal<SchemeState>) -> AnyElement {
    let list = {
        let state = state.clone();
        move || {
            crate::locale::signal().get();
            state.with(|s| match (s.loaded, &s.error) {
                (false, _) => widgets::empty_hint(l10n::tr("加载中…")).into_element(),
                (true, Some(_)) => settings::danger_banner(l10n::tr("读取方案列表失败")).into_element(),
                (true, None) => view().flex_col().w_full().children({
                    let last = s.schemes.len().saturating_sub(1);
                    s.schemes.iter().cloned().enumerate()
                        .map(|(index, scheme)| scheme_row(scheme, s.active.clone(), index == last, state.clone()))
                        .collect::<Vec<_>>()
                }).into_element(),
            })
        }
    };
    settings::section(
        l10n::tr("当前生效"),
        view()
            .flex_col()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pb(px(7.0))
                    .child(settings::help_text(l10n::tr("勾选即切换，多个方案会合并"))),
            )
            .child(dynamic(list))
            .child(merge_rules()),
    )
}

/// 合并规则说明：普通字与等宽字交替，可换行。
fn merge_rules() -> AnyElement {
    let seg = |s: &'static str| text(l10n::tr(s)).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    let code = |s: &'static str| widgets::mono(s).text_size(px(11.0)).line_height(px(16.0)).text_color(widgets::mute());
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .pt(px(8.4))
        .child(seg("合并规则：层按 "))
        .child(code("id"))
        .child(seg(" 覆盖或追加；"))
        .child(code("custom_modifiers"))
        .child(seg(" 与"))
        .child(code("vars"))
        .child(seg(" 逐键覆盖（后面的方案优先）。"))
        .into_element()
}

/// 一个方案行：复选框 + 名称（内置标签）+ 路径 + 有效 / N 个问题 + 统计 + 删除（非内置）。
fn scheme_row(scheme: Scheme, active: Vec<String>, last: bool, state: Signal<SchemeState>) -> AnyElement {
    let Scheme { builtin, valid, .. } = scheme.clone();
    let name = scheme.name.clone();
    let path = scheme.path.clone();
    let checked = {
        let active = active.clone();
        let name = name.clone();
        move || active.iter().any(|a| *a == name)
    };
    let toggle = {
        let name = name.clone();
        let state = state.clone();
        move |on: bool| {
            // 以当前状态里的 active 为准（不是这一行构建时的快照），并先乐观更新，
            // 连续快速勾选时第二次点击能看到第一次的结果。
            let current = state.with(|s| s.active.clone());
            let names = toggled(&current, &name, on);
            if names.is_empty() {
                // 旧版：把勾还回去并提示
                spawn(async { settings::alert("至少要有一个生效方案".into()).await });
                return;
            }
            state.update(|s| s.active = names.clone());
            let state = state.clone();
            spawn(async move {
                // 串行发送：避免两个请求各带一份旧快照互相覆盖。
                let _guard = ACTIVE_LOCK.lock().await;
                let Some(handle) = crate::ipc::handle() else { return };
                match handle.request(ck_core::ipc::routes::SCHEMES_ACTIVE, json!({ "names": names })).await {
                    Ok(reply) => settings::toast_raw(&active_summary(&strings(&reply["active"]))),
                    Err(e) => settings::alert_raw(l10n::tr_format("切换失败: {}", &[&e])).await,
                }
                fetch(state.clone()).await;
            });
        }
    };
    let delete = {
        let name = name.clone();
        let state = state.clone();
        move || {
            let name = name.clone();
            let state = state.clone();
            spawn(async move {
                if !settings::confirm(delete_confirm(&name), "删除").await {
                    return;
                }
                let Some(handle) = crate::ipc::handle() else { return };
                match handle.request(ck_core::ipc::routes::SCHEMES_DELETE, json!({ "name": name })).await {
                    Ok(_) => fetch(state.clone()).await,
                    Err(e) => settings::alert_raw(l10n::tr_format("删除失败: {}", &[&e])).await,
                }
            });
        }
    };
    let tag_scheme = scheme.clone();
    let stats_scheme = scheme.clone();
    let row = settings::row_with(
        view()
            .flex_row()
            .items_center()
            .gap(px(7.7))
            .flex_1()
            .min_w(px(0.0))
            .child(settings::checkbox(checked, toggle))
            .child(
                view()
                    .flex_col()
                    .min_w(px(0.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                text(move || name.clone())
                                    .text_size(px(settings::LABEL))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(widgets::strong()),
                            )
                            .children(builtin.then(|| settings::tag(l10n::tr("内置"), TagKind::Light))),
                    )
                    .child(
                        widgets::mono(move || path.clone())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(widgets::mute())
                            .truncate(),
                    ),
            ),
        view()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(settings::tag(
                move || validity_label(&tag_scheme),
                if valid { TagKind::Success } else { TagKind::Danger },
            ))
            .child(
                text(move || stats_label(&stats_scheme))
                    .w(px(96.0))
                    .text_right()
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(widgets::secondary()),
            )
            .children((!builtin).then(|| settings::button(l10n::tr("删除"), ButtonKind::DangerLight, delete))),
        true,
    );
    if last {
        row
    } else {
        view()
            .w_full()
            .border_b_1()
            .border_color(widgets::border_light())
            .child(row)
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_rules_mirror_engine_sanitize() {
        assert!(is_valid_name("vim"));
        assert!(is_valid_name("idea-2_1"));
        assert!(is_valid_name("Vim"));
        assert!(!is_valid_name(""));
        assert!(!is_valid_name(".hidden"), "引擎拒绝以点开头");
        assert!(!is_valid_name("a..b"), "引擎拒绝连续两个点");
        assert!(!is_valid_name("nav/1"), "路径分隔符不允许");
        assert!(!is_valid_name("方案"), "非 ASCII 不允许");
    }

    #[test]
    fn toggled_keeps_order_and_appends_new_names() {
        let active = vec!["default".to_owned()];
        assert_eq!(toggled(&active, "vim", true), vec!["default", "vim"]);
        assert_eq!(toggled(&active, "default", true), vec!["default"], "重复勾选不重复追加");
        assert_eq!(toggled(&["default".into(), "vim".into()], "default", false), vec!["vim"]);
        assert!(toggled(&active, "default", false).is_empty());
    }
}
