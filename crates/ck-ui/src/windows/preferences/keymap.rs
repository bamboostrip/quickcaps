//! 「键位」标签页：旧版 `renderKeymap` 的移植。
//!
//! 两张卡：① `keymap.jsonc` 编辑器——动作行（保存并生效 / 重新读取 / 恢复默认方案 / 用系统编辑器打开 / 配置文件夹），
//! 路径（等宽）+ 状态标签（有效 / N 个问题）+ 错误横幅 + 多行等宽编辑框；② 当前生效的键位——每个启用的层一个按钮
//! （选中 primary，选中下标是全局信号，切走再回来 / 关窗再开仍在，同旧版 `store.activeLayer`）+ 所选层的绑定表
//! （键帽 + 动作说明）。动作说明 [`describe_action`] 是旧版 `describeAction` 的移植。
//!
//! 草稿与旧版的差别：旧版每次 `loadAll()` 后整页重画，编辑框无条件换成磁盘上的文本（引擎推送
//! `/qxf/config/reloaded` 时正在输入的内容会丢）。这里编辑框绑到草稿 [`Draft`]——全是派生值，不在 effect
//! 里写信号（NSH 调试构建会警告 a signal was written in an effect）：编辑框内容 = 用户未保存的输入，没有输入
//! 就是磁盘原文，所以原文变化时干净的草稿自然跟着换、有未保存修改的自然保留并显示一条提示；只有本页自己的
//! 保存 / 重新读取 / 恢复默认 才无条件用磁盘内容覆盖草稿。
//!
//! 纯逻辑（层 / 错误解析、动作说明、草稿决策 [`edited_after`] / [`keep_hint`]、保存回复判定）不依赖 NSH，可以单测。
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::{Value, json};

use crate::widgets;

use super::{
    l10n,
    settings::{self, ButtonKind, TagKind},
    store::{self, PrefsState},
};

/// 选中的层下标（全局信号；同旧版 `store.activeLayer`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayerSel(pub usize);

pub fn layer_sel() -> Signal<LayerSel> {
    global::<LayerSel>()
}

/// 下标夹到 `0..count-1`（旧版 `Math.min(store.activeLayer, Math.max(layers.length - 1, 0))`）；没有层就是 0。
pub fn clamp_layer(index: usize, count: usize) -> usize {
    index.min(count.saturating_sub(1))
}

/// 当前生效配置里的一个层（`/qxe/config` 的 `layers[]`，只留本页用到的字段）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Layer {
    pub name: String,
    pub items: Vec<Binding>,
}

/// 一条绑定：`keys` 是原始写法（如 `cx-alt-a`），`action` 是引擎给的短写法（字符串或对象）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Binding {
    pub keys: String,
    pub action: Value,
}

/// 解析 `/qxe/config` 的 `config.layers[]`：只取启用的层（`enabled` 缺省为真），不是对象的层 / 条目跳过。
pub fn enabled_layers(config: &Value) -> Vec<Layer> {
    config["layers"]
        .as_array()
        .map(|layers| {
            layers
                .iter()
                .filter(|l| l.is_object() && l["enabled"].as_bool() != Some(false))
                .map(|l| Layer {
                    name: l["name"].as_str().or_else(|| l["id"].as_str()).unwrap_or_default().to_owned(),
                    items: l["items"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter(|it| it.is_object())
                                .map(|it| Binding {
                                    keys: it["keys"].as_str().unwrap_or_default().to_owned(),
                                    action: it["action"].clone(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 一条配置错误（`/qxe/config/status` 的 `errors[]`：`{location, message}`，引擎已按当前语言生成）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ConfigIssue {
    pub location: String,
    pub message: String,
}

pub fn issues(status: &Value) -> Vec<ConfigIssue> {
    status["errors"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|e| e.is_object())
                .map(|e| ConfigIssue {
                    location: e["location"].as_str().unwrap_or_default().to_owned(),
                    message: e["message"].as_str().unwrap_or_default().to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 错误横幅的一行：`location message`（原样显示，不翻译：旧版 `userText`）。
pub fn issue_line(issue: &ConfigIssue) -> String {
    format!("{} {}", issue.location, issue.message).trim().to_owned()
}

/// 状态标签：没有错误 → 「配置有效」；否则「N 个问题」（同旧版）。
pub fn status_label(error_count: usize) -> String {
    if error_count == 0 {
        l10n::translate("配置有效")
    } else {
        l10n::translate(&format!("{error_count} 个问题"))
    }
}

/// 输入之后的「已修改」内容（见模块说明）：内容和原文一样就是干净（`None`，编辑框跟着原文走），否则记下输入。
pub fn edited_after(input: &str, raw: &str) -> Option<String> {
    (input != raw).then(|| input.to_owned())
}

/// 是否显示「引擎重新加载了配置；编辑框里有未保存的修改，已为你保留」：编辑期间原文变了
/// （`base` ≠ 现在的原文），且草稿仍与原文不同（用户改的恰好就是新原文 → 不用提示，同旧版）。
pub fn keep_hint(edited: Option<&str>, base: &str, raw: &str) -> bool {
    edited.is_some_and(|e| e != raw) && base != raw
}

/// 编辑框草稿（见模块说明「草稿」）。
#[derive(Clone, Copy)]
struct Draft {
    /// 磁盘原文的 memo：状态里每秒一拍的 tick 改的是别的字段，memo 值不变就不通知。
    raw: Memo<String>,
    /// 用户自上次 [`Draft::resync`] 以来的输入；`None` = 干净，编辑框就显示原文。
    edited: Signal<Option<String>>,
    /// 开始编辑时的原文。
    base: Signal<String>,
}

impl Draft {
    fn new(state: Signal<PrefsState>) -> Self {
        Self {
            raw: computed(move || state.with(|s| s.raw.clone())),
            edited: signal(None),
            base: signal(String::new()),
        }
    }

    /// 编辑框当前内容（读取会订阅）。
    fn text(&self) -> String {
        self.edited.get().unwrap_or_else(|| self.raw.get())
    }

    /// 编辑框当前内容，不订阅（保存时取快照）。
    fn text_untracked(&self) -> String {
        self.edited.get_untracked().unwrap_or_else(|| self.raw.get_untracked())
    }

    /// 有未保存的修改（动作行上的「未保存」标签）。
    fn dirty(&self) -> bool {
        self.edited.get().is_some_and(|e| e != self.raw.get())
    }

    /// 是否显示「已为你保留」提示（[`keep_hint`]）。
    fn hint(&self) -> bool {
        keep_hint(self.edited.get().as_deref(), &self.base.get(), &self.raw.get())
    }

    /// 编辑框 `on_change`：按 [`edited_after`] 记下输入；第一次修改时记下当时的原文。
    fn edit(&self, input: &str) {
        let raw = self.raw.get_untracked();
        match edited_after(input, &raw) {
            None => self.edited.set(None),
            Some(text) => {
                if self.edited.get_untracked().is_none() {
                    self.base.set(raw);
                }
                self.edited.set(Some(text));
            }
        }
    }

    /// 本页动作结束后（保存 / 重新读取 / 恢复默认）：草稿换成磁盘上的原文，提示随之消失。
    fn resync(&self) {
        self.edited.set(None);
    }
}

/// `/qxe/config/save` 回复的判定（旧版 `r.ok === false || r.errors.length`）：热重载失败时带上第一条错误的详情。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Reloaded,
    ReloadFailed(String),
}

pub fn save_outcome(reply: &Value) -> SaveOutcome {
    let errors = reply["errors"].as_array().cloned().unwrap_or_default();
    if reply["ok"].as_bool() != Some(false) && errors.is_empty() {
        return SaveOutcome::Reloaded;
    }
    let detail = errors
        .first()
        .map(|e| match e {
            Value::String(s) => s.clone(),
            other => other["message"].as_str().unwrap_or_default().to_owned(),
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| l10n::translate("未知错误"));
    SaveOutcome::ReloadFailed(detail)
}

/// 动作 id → 文案（旧版 `ACTION_LABELS`；英文对照同旧版 i18n.js）。
const ACTION_LABELS: &[(&str, &str)] = &[
    ("show_preferences", "打开偏好设置"),
    ("show_cheat_sheet", "快捷键速查表"),
    ("edit_keymap", "编辑键位"),
    ("show_app_info", "关于 快键 QuickCaps"),
    ("show_keyboard_map", "键盘图"),
    ("show_command_pad", "命令面板"),
    ("hidden", "无动作（吞键）"),
    ("toggle_caps_lock", "切换 CapsLock"),
    ("send_keys", "发送按键"),
    ("hotstring", "输入文本"),
    ("clipboard_copy", "复制到槽位"),
    ("clipboard_cut", "剪切到槽位"),
    ("clipboard_paste", "粘贴槽位"),
    ("clipboard_paste_plain", "无格式粘贴槽位"),
    ("bind_window", "绑定当前窗口"),
    ("activate_window", "激活窗口"),
    ("layer_push", "进入层"),
    ("layer_toggle", "切换层"),
    ("layer_swap", "替换层"),
    ("layer_pop", "退出当前层"),
    ("shell_action", "运行命令"),
    ("wrap_selected_text_with_chars", "包裹选区"),
    ("action_sequence", "动作序列"),
    ("noop", "无动作"),
    ("continue", "继续"),
    ("block", "吞掉按键"),
    ("pass_to_os", "透传给系统"),
];

fn action_label(id: &str) -> Option<&'static str> {
    ACTION_LABELS.iter().find(|(key, _)| *key == id).map(|(_, label)| *label)
}

/// 旧版 `protect()`：动态值（键名 / 槽位 / 命令 / 文本）原样拼接，不翻译。
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn describe_string_action_in(locale: &str, s: &str) -> String {
    if let Some(label) = action_label(s) {
        return l10n::translate_in(locale, label);
    }
    let lower = s.to_ascii_lowercase();
    let chord = ["ctrl-", "alt-", "shift-", "win-", "cmd-"].iter().any(|prefix| lower.starts_with(prefix));
    if chord || s.contains(' ') {
        format!("{}{}", l10n::translate_in(locale, "发送按键 "), s)
    } else {
        s.to_owned()
    }
}

/// 旧版 `describeAction`：把动作的短写法说成一句话。静态段（动作名、「轻按 」「发送按键 」）按当前语言翻译，
/// 动态段原样（同旧版 `protect`）。
pub fn describe_action(a: &Value) -> String {
    describe_action_in(crate::locale::current(), a)
}

/// [`describe_action`] 的显式语言版本（测试用）。
pub fn describe_action_in(locale: &str, a: &Value) -> String {
    match a {
        Value::Null => l10n::translate_in(locale, "（无）"),
        Value::String(s) => describe_string_action_in(locale, s),
        Value::Object(fields) => {
            let kind = fields.get("type").and_then(Value::as_str).unwrap_or("");
            if matches!(kind, "tap_hold" | "long_press" | "mod_tap" | "complex") {
                let mut parts = Vec::new();
                for (field, verb) in [("tap", "轻按 "), ("short", "短按 "), ("hold", "按住 "), ("long", "长按 "), ("double_tap", "双击 ")] {
                    if let Some(inner) = fields.get(field).filter(|v| !v.is_null()) {
                        parts.push(format!("{}{}", l10n::translate_in(locale, verb), describe_action_in(locale, inner)));
                    }
                }
                return parts.join(" / ");
            }
            let kind_name = fields.get("action").or_else(|| fields.get("type")).and_then(Value::as_str).unwrap_or("");
            let mut label = action_label(kind_name)
                .map(|zh| l10n::translate_in(locale, zh))
                .unwrap_or_else(|| kind_name.to_owned());
            for field in ["slot", "target", "keys"] {
                if let Some(v) = fields.get(field).and_then(scalar) {
                    label.push(' ');
                    label.push_str(&v);
                }
            }
            for field in ["command", "text"] {
                if let Some(v) = fields.get(field).and_then(scalar) {
                    label.push_str(": ");
                    label.push_str(&v);
                }
            }
            if let Some(v) = fields.get("chars").and_then(scalar) {
                label.push(' ');
                label.push_str(&v);
            }
            if kind_name == "action_sequence" {
                if let Some(steps) = fields.get("actions").and_then(Value::as_array) {
                    label.push_str(&l10n::translate_in(locale, &format!("（{} 步）", steps.len())));
                }
            }
            label
        }
        other => other.to_string(),
    }
}

/// 本页主体（组件：草稿信号归它所有，切走标签页再回来按当前原文重建）。
pub fn tab() -> AnyElement {
    keymap().into_element()
}

#[component]
pub fn Keymap() -> impl IntoElement {
    let state = store::state();
    let draft = Draft::new(state);
    view()
        .flex_col()
        .w_full()
        .gap(px(21.0))
        .child(settings::page_title(l10n::tr("键位")))
        .child(editor_card(state, draft, move || draft.dirty()))
        .child(layers_card(state))
        .into_element()
}

/// 本页动作结束后：重拉四份数据，再把草稿换成磁盘上的原文（旧版重画的效果）。
async fn reload_and_resync(state: Signal<PrefsState>, draft: Draft) {
    let _ = store::load_all(state.clone()).await;
    draft.resync();
}

fn request_or_alert(handle: Option<&'static crate::ipc::IpcHandle>) -> Option<&'static crate::ipc::IpcHandle> {
    match handle {
        Some(h) => Some(h),
        None => {
            spawn(async { settings::alert_raw(l10n::translate("尚未连接到引擎（QuickCaps.exe 是否在运行？）")).await });
            None
        }
    }
}

/// ① 编辑器卡：动作行 + （keymap.jsonc 标签 · 路径 · 状态）+ 编辑框 + 重载提示 + 错误横幅。
fn editor_card(state: Signal<PrefsState>, draft: Draft, dirty: impl Fn() -> bool + 'static) -> AnyElement {
    let save = {
        move || {
            let raw = draft.text_untracked();
            let saved = raw.clone();
            spawn(async move {
                let Some(handle) = request_or_alert(crate::ipc::handle()) else { return };
                match handle.request(ck_core::ipc::routes::CONFIG_SAVE, json!({ "raw": raw })).await {
                    Ok(reply) => {
                        let outcome = save_outcome(&reply);
                        // 只重拉状态，不无条件覆盖草稿：保存请求在途时用户又敲的内容不能被丢掉。
                        let _ = store::load_all(state.clone()).await;
                        if draft.text_untracked() == saved {
                            draft.resync();
                        }
                        match outcome {
                            SaveOutcome::Reloaded => settings::toast("键位已保存并热重载"),
                            SaveOutcome::ReloadFailed(detail) => {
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
        }
    };
    let reload = {
        move || {
            spawn(async move {
                if let Some(handle) = crate::ipc::handle() {
                    if let Err(e) = handle.request(ck_core::ipc::routes::RELOAD_CONFIG, Value::Null).await {
                        log::warn!("重新读取配置失败: {e}");
                    }
                }
                reload_and_resync(state, draft).await;
            });
        }
    };
    let reset = {
        move || {
            spawn(async move {
                if !settings::confirm("恢复内置默认方案？当前配置会备份为 keymap.jsonc.bak".into(), "恢复默认方案").await {
                    return;
                }
                let Some(handle) = request_or_alert(crate::ipc::handle()) else { return };
                match handle.request(ck_core::ipc::routes::CONFIG_RESET, Value::Null).await {
                    Ok(_) => reload_and_resync(state, draft).await,
                    Err(e) => settings::alert_raw(l10n::tr_format("恢复失败: {}", &[&e])).await,
                }
            });
        }
    };
    let open_editor = move || {
        spawn(async move {
            if let Some(handle) = crate::ipc::handle() {
                if let Err(e) = handle.request(ck_core::ipc::routes::CONFIG_OPEN_IN_EDITOR, Value::Null).await {
                    log::warn!("用系统编辑器打开失败: {e}");
                }
            }
        });
    };
    // 先走 NSH 自己的「在文件管理器中显示」（同旧版 reveal_path_in_file_manager）：向引擎要路径再定位；
    // 没拿到路径或 NSH 不会定位（无桌面 / 路径不存在）就退回引擎的 explorer /select。
    let open_folder = move || {
        spawn(async move {
            let path = match crate::ipc::handle() {
                Some(handle) => handle
                    .request(ck_core::ipc::routes::CONFIG_PATH, Value::Null)
                    .await
                    .ok()
                    .and_then(|r| r["path"].as_str().map(str::to_owned))
                    .unwrap_or_default(),
                None => String::new(),
            };
            let shown = !path.is_empty() && reveal_path(path).await.is_ok();
            if !shown {
                if let Some(handle) = crate::ipc::handle() {
                    if let Err(e) = handle.request(ck_core::ipc::routes::CONFIG_REVEAL, Value::Null).await {
                        log::warn!("打开配置文件夹失败: {e}");
                    }
                }
            }
        });
    };
    let config_path = {
        let state = state.clone();
        move || state.with(|s| s.env["config_path"].as_str().unwrap_or("").to_owned())
    };
    let error_count = {
        let state = state.clone();
        move || state.with(|s| issues(&s.status).len())
    };
    // 没连上引擎时状态未知：显示「未连接」而不是「配置有效」（旧版离线也会显示有效，这是误导）
    let status_tag = when(
        {
            let state = state.clone();
            move || !state.with(|s| s.online)
        },
        move || settings::tag(l10n::tr("未连接"), TagKind::Light),
    )
    .otherwise({
        move || {
            when(
                {
                    let error_count = error_count.clone();
                    move || error_count() == 0
                },
                move || settings::tag(l10n::tr("配置有效"), TagKind::Success),
            )
            .otherwise({
                move || settings::tag(move || status_label(error_count()), TagKind::Danger)
            })
            .into_element()
        }
    });
    let actions = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(settings::button(l10n::tr("保存并生效"), ButtonKind::Primary, save))
        .child(settings::button(l10n::tr("重新读取"), ButtonKind::Light, reload))
        .child(settings::button(l10n::tr("恢复默认方案"), ButtonKind::Light, reset))
        .child(settings::button(l10n::tr("用系统编辑器打开"), ButtonKind::Light, open_editor))
        .child(settings::button(l10n::tr("配置文件夹"), ButtonKind::Light, open_folder))
        .child(view().flex_1())
        .child(when(dirty, || settings::tag(l10n::tr("未保存"), TagKind::Light)))
        .into_element();
    let file_tag = view()
        .h(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(move || theme().muted)
        .child(
            widgets::mono("keymap.jsonc")
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_color(widgets::secondary()),
        )
        .into_element();
    let head = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .pb(px(8.0))
        .child(file_tag)
        .child(view().flex_1())
        .child(widgets::mono(config_path).text_size(px(10.5)).text_color(widgets::mute()).truncate())
        .child(status_tag)
        .into_element();
    let editor = settings::code_editor(move || draft.text(), move |s: &str| draft.edit(s));
    let hint_banner = when(move || draft.hint(), move || {
        view()
            .w_full()
            .rounded(px(10.0))
            .bg(move || theme().primary.opacity(0.10))
            .px(px(14.0))
            .py(px(10.0))
            .mt(px(10.0))
            .child(
                text(l10n::tr("引擎重新加载了配置；编辑框里有未保存的修改，已为你保留。"))
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(widgets::foreground()),
            )
            .into_element()
    });
    let error_list = {
        let state = state.clone();
        dynamic(move || {
            let list = state.with(|s| issues(&s.status));
            view()
                .flex_col()
                .w_full()
                .gap(px(5.0))
                .mt(px(8.4))
                .children(list.iter().map(|issue| settings::danger_banner(issue_line(issue))))
                .into_element()
        })
    };
    // 动作行在卡片上方（旧版 `.field.is-grouped` margin-bottom .8rem）
    view()
        .flex_col()
        .w_full()
        .gap(px(11.2))
        .child(actions)
        .child(
            settings::box_card()
                .child(head)
                .child(editor)
                .child(hint_banner)
                .child(error_list)
                .into_element(),
        )
        .into_element()
}

/// ② 当前生效的键位：标题 + 层按钮（选中 primary）+ 所选层的绑定表（键帽 | 动作说明）。
fn layers_card(state: Signal<PrefsState>) -> AnyElement {
    let names = {
        let state = state.clone();
        move || state.with(|s| enabled_layers(&s.config).into_iter().map(|l| l.name).collect::<Vec<_>>())
    };
    let selected = {
        let state = state.clone();
        move || {
            // 层列表变短时和下面的表格用同一套夹取，避免两个按钮都高亮或都不高亮。
            let count = state.with(|s| enabled_layers(&s.config).len());
            clamp_layer(layer_sel().with(|s| s.0), count)
        }
    };
    let pick = move |index: usize| layer_sel().set(LayerSel(index));
    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(10.0))
        .child(settings::choice_buttons(names, selected, pick))
        .into_element();
    let body = {
        let state = state.clone();
        dynamic(move || {
            crate::locale::signal().get();
            let layers = state.with(|s| enabled_layers(&s.config));
            let index = clamp_layer(layer_sel().get().0, layers.len());
            let rows = layers
                .get(index)
                .map(|l| l.items.iter().cloned().map(binding_row).collect())
                .unwrap_or_default();
            settings::table(&[(170.0, "键位"), (0.0, "动作")], rows)
        })
    };
    settings::section(
        l10n::tr("当前生效的键位"),
        view()
            .flex_col()
            .w_full()
            .gap(px(10.0))
            .child(header)
            .child(when(
                {
                    let state = state.clone();
                    move || state.with(|s| enabled_layers(&s.config).is_empty())
                },
                || widgets::empty_hint(l10n::tr("加载中…")),
            ))
            .child(body)
            .into_element(),
    )
}

/// 绑定表的一行：键位列每个键一个键帽（`keys` 按空格拆），动作列是说明。
fn binding_row(binding: Binding) -> Vec<AnyElement> {
    let action = binding.action.clone();
    let keys = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(3.0))
        .children(binding.keys.split(' ').filter(|k| !k.is_empty()).map(|k| widgets::kbd(k.to_owned())))
        .into_element();
    let description = text(move || {
        crate::locale::signal().get();
        describe_action(&action)
    })
    .text_size(px(settings::SMALL))
    .line_height(px(18.0))
    .text_color(widgets::foreground())
    .into_element();
    vec![keys, description]
}

#[cfg(test)]
mod tests {
    use super::*;

    static INJECT: parking_lot::Mutex<Option<store::PrefsState>> = parking_lot::Mutex::new(None);

    /// 注入一份已加载的状态，再在 100 ms 后像 `load_all` 那样换掉原文（草稿决策走的就是这条路）。
    #[component]
    pub fn InjectedKeymap() -> impl IntoElement {
        if let Some(prefs) = INJECT.lock().take() {
            store::state().set(prefs);
        }
        spawn(async {
            timer(std::time::Duration::from_millis(100)).await;
            store::state().update(|s| s.raw = "reloaded".into());
        });
        view().flex_1().px(px(21.0)).py(px(21.0)).child(keymap())
    }

    #[test]
    fn keymap_tab_mounts_and_follows_a_reload() {
        let mut prefs = store::PrefsState::default();
        prefs.apply_loaded(
            json!({ "config_path": "C:/x/keymap.jsonc" }),
            json!({ "layers": [ { "name": "base", "items": [] } ] }),
            "{ \"layers\": [] }".to_owned(),
            json!({ "valid": true, "errors": [], "layer_count": 1, "item_count": 0 }),
            json!({ "general": { "theme": "dark", "locale": "zh-CN" } }),
        );
        *INJECT.lock() = Some(prefs);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedKeymap>());
        config.viewport = size(px(1000.0), px(700.0));
        // 手动时钟：run_for 推进虚拟时间，100 ms 后的「重载」才会到达（同 toast 的测试）
        config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now()).with_frames();
        let mut app = nsh_testing::Headless::start(config).expect("headless 启动");
        app.wait_for("键位").expect("标题");
        let texts = app.screen();
        assert!(texts.matches("text:{ \"layers\": [] }").expect("selector"), "编辑框显示原文");
        assert!(!texts.matches("未保存").expect("selector"), "干净：没有未保存标签");
        // load_all 到达：原文变了，草稿干净 → 跟着换，没有提示
        app.run_for(std::time::Duration::from_millis(300)).expect("run_for");
        let texts = app.screen();
        assert!(texts.matches("text:reloaded").expect("selector"), "编辑框跟着换成新原文");
        assert!(!texts.matches("已为你保留").expect("selector"), "干净时不提示");
    }

    #[test]
    fn layers_and_issues_parse_leniently() {
        let config = serde_json::json!({
            "layers": [
                { "name": "base", "enabled": true, "items": [
                    { "keys": "cx-a", "action": "ctrl-left", "label": null },
                    { "keys": "cx-x", "action": { "action": "clipboard_cut", "slot": "1" } },
                    "junk"
                ] },
                { "name": "off", "enabled": false, "items": [] },
                { "id": "nolabel", "items": [] },
                "junk"
            ]
        });
        let layers = enabled_layers(&config);
        assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["base", "nolabel"], "停用的层不算，没有 name 用 id");
        assert_eq!(layers[0].items.len(), 2);
        assert_eq!(layers[0].items[0].action, json!("ctrl-left"));
        assert_eq!(layers[0].items[1].action["slot"], json!("1"));
        assert!(enabled_layers(&Value::Null).is_empty());

        let status = serde_json::json!({ "valid": false, "errors": [
            { "location": "layers[0].bindings.cx-a", "message": "未知动作 foo" },
            { "location": "", "message": "缺 version" },
            "junk"
        ] });
        let list = issues(&status);
        assert_eq!(list.len(), 2);
        assert_eq!(issue_line(&list[0]), "layers[0].bindings.cx-a 未知动作 foo");
        assert_eq!(issue_line(&list[1]), "缺 version", "没有 location 就只剩 message");
        assert_eq!(status_label(0), "配置有效");
        assert_eq!(status_label(2), "2 个问题");
        assert_eq!(l10n::translate_in("en-US", &status_label(2)), "2 issues");
    }

    #[test]
    fn draft_follows_only_when_clean() {
        // 输入和原文一样就是干净：编辑框跟着原文走（原文没变的每秒 tick 什么都不做）
        assert_eq!(edited_after("a", "a"), None);
        // 有输入就是「已修改」：原文变化（a → b）时草稿保留……
        assert_eq!(edited_after("edited", "a"), Some("edited".into()));
        assert!(keep_hint(Some("edited"), "a", "b"), "保留草稿并提示");
        // ……干净时（None）跟着换，不提示
        assert!(!keep_hint(None, "a", "b"));
        // 用户改的恰好就是新原文：不用提示
        assert!(!keep_hint(Some("b"), "a", "b"));
        // 原文没变（编辑期间没重载）：不提示
        assert!(!keep_hint(Some("edited"), "a", "a"));
    }

    #[test]
    fn save_reply_decides_between_toast_and_alert() {
        assert_eq!(save_outcome(&json!({ "ok": true, "errors": [], "path": "x" })), SaveOutcome::Reloaded);
        assert_eq!(save_outcome(&json!({ "ok": false, "errors": [] })), SaveOutcome::ReloadFailed("未知错误".into()));
        assert_eq!(
            save_outcome(&json!({ "ok": false, "errors": [{ "location": "L1", "message": "键名不认识" }] })),
            SaveOutcome::ReloadFailed("键名不认识".into())
        );
        assert_eq!(
            save_outcome(&json!({ "ok": true, "errors": ["整体是串的错误"] })),
            SaveOutcome::ReloadFailed("整体是串的错误".into())
        );
    }

    #[test]
    fn describe_action_matches_legacy() {
        assert_eq!(describe_action(&Value::Null), "（无）");
        assert_eq!(describe_action(&json!("show_preferences")), "打开偏好设置");
        assert_eq!(describe_action(&json!("ctrl-left")), "发送按键 ctrl-left");
        assert_eq!(describe_action(&json!("WIN-up")), "发送按键 WIN-up", "修饰键前缀不分大小写");
        assert_eq!(describe_action(&json!("end enter")), "发送按键 end enter", "带空格算按键序列");
        assert_eq!(describe_action(&json!("enter")), "enter", "普通键名原样");
        assert_eq!(describe_action(&json!("whatever_id")), "whatever_id");
        assert_eq!(describe_action(&json!({ "action": "clipboard_paste", "slot": "1" })), "粘贴槽位 1");
        assert_eq!(describe_action(&json!({ "action": "layer_push", "target": "nav" })), "进入层 nav");
        assert_eq!(describe_action(&json!({ "action": "shell_action", "command": "notepad" })), "运行命令: notepad");
        assert_eq!(describe_action(&json!({ "action": "hotstring", "text": "hi" })), "输入文本: hi");
        assert_eq!(describe_action(&json!({ "action": "action_sequence", "actions": [{}, {}, {}] })), "动作序列（3 步）");
        assert_eq!(describe_action(&json!({ "action": "weird", "keys": "a" })), "weird a");
        assert_eq!(
            describe_action(&json!({ "type": "tap_hold", "tap": "toggle_caps_lock", "hold": { "action": "layer_push", "target": "nav" } })),
            "轻按 切换 CapsLock / 按住 进入层 nav"
        );
        assert_eq!(describe_action(&json!({ "type": "mod_tap", "double_tap": "ctrl-a" })), "双击 发送按键 ctrl-a");
        // 英文：静态段翻译，动态段原样
        assert_eq!(describe_action_in("en-US", &json!({ "action": "layer_push", "target": "导航" })), "Enter Layer 导航");
        assert_eq!(describe_action_in("en-US", &json!("ctrl-left")), "Send Keys ctrl-left");
        assert_eq!(
            describe_action_in("en-US", &json!({ "action": "action_sequence", "actions": [{}, {}] })),
            "Action Sequence (2 steps)"
        );
        assert_eq!(describe_action_in("en-US", &json!({ "type": "tap_hold", "tap": "toggle_caps_lock" })), "Tap Toggle CapsLock");
        assert_eq!(describe_action_in("en-US", &Value::Null), "(None)");
    }
}

/// headless 渲染：注入状态后直接挂本页（同 mod.rs 的 INJECT 模式，静态量各自一份，并行测试互不干扰）。
#[cfg(test)]
mod headless {
    use super::*;

    type Injected = (PrefsState, Option<usize>);
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Injected>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedKeymap() -> impl IntoElement {
        // 注入的消息在 Headless::start 前就已入队：建视图前同步写进信号（之后再 set 不会重绘）
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some((prefs, selected)) = injected {
            store::state().set(prefs);
            if let Some(selected) = selected {
                layer_sel().set(LayerSel(selected));
            }
        }
        view().flex_1().px(px(21.0)).py(px(21.0)).child(tab())
    }

    fn mount(injected: Injected) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Injected>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedKeymap>());
        config.viewport = size(px(1000.0), px(700.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    /// 一份带两层 + 一条错误的配置（第三个层停用，不该出现）。
    fn prefs(valid: bool) -> PrefsState {
        let mut s = PrefsState::default();
        s.online = true;
        let errors = if valid {
            json!([])
        } else {
            json!([{ "location": "layers[0].bindings.cx-z", "message": "未知动作 nope" }])
        };
        s.apply_loaded(
            json!({ "config_path": "C:/Users/me/AppData/Roaming/QuickCaps/keymap.jsonc" }),
            json!({
                "layers": [
                    { "name": "base", "enabled": true, "items": [
                        { "keys": "cx-a", "action": "ctrl-left", "label": null },
                        { "keys": "cx-v", "action": { "action": "clipboard_paste", "slot": "1" } },
                        { "keys": "cx-shift-/", "action": "edit_keymap" },
                        { "keys": "cx-alt-e", "action": { "type": "tap_hold", "tap": "up", "hold": { "action": "layer_push", "target": "nav" } } }
                    ] },
                    { "name": "nav", "enabled": true, "items": [ { "keys": "cx-j", "action": "down" } ] },
                    { "name": "off", "enabled": false, "items": [ { "keys": "cx-q", "action": "noop" } ] }
                ]
            }),
            "{\n  // 备注\n  \"version\": \"1.0\"\n}".to_owned(),
            json!({ "valid": valid, "errors": errors, "layer_count": 3, "item_count": 5 }),
            json!({ "general": { "theme": "dark", "locale": "zh-CN" } }),
        );
        s
    }

    #[test]
    fn keymap_tab_renders_editor_actions_and_layer_table_headless() {
        // 1. 有错误：动作行、路径、N 个问题、编辑框、错误横幅、层按钮（只含启用的层）、第一层的绑定表
        let mut app = mount((prefs(false), None));
        app.wait_for("保存并生效").expect("动作行");
        let texts = app.screen().texts().join(" | ");
        for expected in [
            "键位", "保存并生效", "重新读取", "恢复默认方案", "用系统编辑器打开", "配置文件夹", "keymap.jsonc",
            "C:/Users/me/AppData/Roaming/QuickCaps/keymap.jsonc", "1 个问题", "当前生效的键位", "base", "nav",
            "cx-a", "ctrl-left", "cx-v", "粘贴槽位 1", "cx-shift-/", "编辑键位", "cx-alt-e",
            "轻按 up / 按住 进入层 nav", "layers[0].bindings.cx-z 未知动作 nope",
        ] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!texts.contains("配置有效"), "{texts}");
        assert!(!app.screen().shows("off"), "停用的层不列出: {texts}");
        assert!(!texts.contains("cx-q"), "{texts}");
        assert!(!texts.contains("down"), "第二层的条目不在第一层里: {texts}");
        assert!(app.screen().matches("text:{\n  // 备注\n  \"version\": \"1.0\"\n}").expect("selector"), "编辑框里是原文: {texts}");
        drop(app);

        // 2. 配置有效 + 选中第二层：有效标签、无横幅、第二层的条目
        let mut app = mount((prefs(true), Some(1)));
        app.wait_for("当前生效的键位").expect("层卡");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("配置有效"), "{texts}");
        assert!(texts.contains("down"), "{texts}");
        assert!(!texts.contains("未知动作"), "{texts}");
        assert!(!texts.contains("ctrl-left"), "{texts}");

        // 3. 选中下标越界（层变少了）：夹回最后一层
        drop(app);
        let mut app = mount((prefs(true), Some(9)));
        app.wait_for("当前生效的键位").expect("层卡");
        assert!(app.screen().texts().join(" | ").contains("down"), "越界的下标夹到最后一层");

        // 4. 没连上引擎：状态标签是「未连接」，不能显示「配置有效」
        drop(app);
        let mut offline = prefs(true);
        offline.online = false;
        let mut app = mount((offline, None));
        app.wait_for("未连接").expect("离线状态标签");
        let texts = app.screen().texts().join(" | ");
        assert!(!texts.contains("配置有效"), "离线不能显示配置有效: {texts}");
    }
}
