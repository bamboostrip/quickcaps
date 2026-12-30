//! 偏好设置的共享表单件（Phase 2a 起；键位 / 高级 / 应用规则标签页直接复用）。
//!
//! 都是普通函数（不是组件）：当元素直接用，内部状态（草稿、下拉开合）用闭包里的信号；
//! 外部数据一律用「读取即订阅」的闭包传进来，换语言 / 换主题 / 设置变了都会原地重绘。
//! 尺寸照旧版 Bulma（html 14px）：box 内边距 1.25rem、is-small 控件高 2.3em≈26px、字号 .75rem≈10.5px，
//! `.cx-row` 上下 .7rem 内边距 + 浅分隔线。颜色全部取 theme.json 的 token。
//!
//! 需要异步的件（[`toggle_row`]、[`alert`]、[`confirm`]、[`toast`]）用 `spawn` 起任务；
//! 它们都在按下事件的回调里被调，不会在组件体里写信号。
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::json;

use super::{l10n, store};
use crate::widgets;

/// 小控件高度（Bulma is-small：2.3em）。
pub const CONTROL: f32 = 26.0;
/// 小控件字号（.75rem）。
pub const SMALL: f32 = 10.5;
/// 正文说明字号（.78rem）。
pub const HELP: f32 = 10.9;
/// 行标题字号（.92rem）。
pub const LABEL: f32 = 12.9;

/// 卡片底色（旧版 `.box`：浅色用页面底、深色用 background-2）。
fn box_bg() -> impl Fn() -> AdaptiveColor {
    move || theme().card
}

/// 卡片（`.box`）：圆角 6、1px 边框、内边距 1.25rem、列向。
pub fn box_card() -> View {
    view()
        .flex_col()
        .w_full()
        .rounded(px(6.0))
        .border_1()
        .border_color(widgets::border())
        .bg(box_bg())
        .px(px(17.5))
        .py(px(17.5))
}

/// 页标题（`h1.title.is-5`：1.25rem、600）。
pub fn page_title(title: impl IntoReactive<SharedString>) -> AnyElement {
    text(title)
        .text_size(px(17.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(widgets::strong())
        .into_element()
}

/// 区块卡（`h2.title.is-6` + box）：标题 + 内容。
pub fn section(title: impl IntoReactive<SharedString>, body: impl IntoElement) -> AnyElement {
    box_card()
        .child(section_title(title))
        .child(body)
        .into_element()
}

/// 区块标题（`h2.title.is-6`：1rem、600，下留 .6rem）。
pub fn section_title(title: impl IntoReactive<SharedString>) -> AnyElement {
    text(title)
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(widgets::strong())
        .pb(px(8.4))
        .into_element()
}

/// 说明文字（`.help` / `.cx-row__label span`：.78rem，text-mute）。
pub fn help_text(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(HELP))
        .line_height(px(HELP + 3.0))
        .text_color(widgets::mute())
        .into_element()
}

/// 旧版 `.help`（表单下方的一行说明，.7rem）。
pub fn field_help(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(9.8))
        .line_height(px(13.0))
        .text_color(widgets::mute())
        .pt(px(3.5))
        .into_element()
}

/// 行标签块（`.cx-row__label`）：`b` 标题（.92rem、500、text-strong）+ 可选说明（.78rem、text-mute）；占满剩余宽度。
pub fn row_label(label: impl IntoReactive<SharedString>, help: Option<AnyElement>) -> AnyElement {
    view()
        .flex_1()
        .flex_col()
        .min_w(px(0.0))
        .child(
            text(label)
                .text_size(px(LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(widgets::strong())
        )
        .children(help)
        .into_element()
}

/// 设置行（`.cx-row`）：标签块 + 尾部控件；上下 .7rem，顶部浅分隔线（`first` 为真时不画）。
pub fn row(label: impl IntoReactive<SharedString>, help: Option<impl IntoElement>, trailing: impl IntoElement) -> AnyElement {
    row_with(row_label(label, help.map(IntoElement::into_element)), trailing, false)
}

/// [`row`] 的变体：标签块自定、可指定是否第一行（第一行不画分隔线）。
pub fn row_with(label: impl IntoElement, trailing: impl IntoElement, first: bool) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .py(px(9.8))
        .map(|v| if first { v } else { v.border_t_1().border_color(widgets::border_light()) })
        .child(label)
        .child(trailing)
        .into_element()
}

/// 一组设置行（块内多行：第一行无线，其余顶部一条）。
pub fn rows(items: Vec<AnyElement>) -> AnyElement {
    view().flex_col().w_full().children(items).into_element()
}

/// 开关（`.switch.is-small`：轨道 30×16、圆点 12）。`on` 读当前值，翻转时回调新值（调用方负责落盘）。
pub fn toggle(on: impl Fn() -> bool + 'static, on_change: impl Fn(bool) + 'static) -> AnyElement {
    let on: Rc<dyn Fn() -> bool> = Rc::new(on);
    let on_bg = on.clone();
    let on_knob_bg = on.clone();
    let on_knob_ml = on.clone();
    view()
        .w(px(30.0))
        .h(px(16.0))
        .rounded(px(8.0))
        .p(px(2.0))
        .bg(move || if on_bg() { theme().primary } else { theme().border })
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.6))
        .cursor(Cursor::Pointer)
        .on_press(move || on_change(!on()))
        .child(
            view()
                .size(px(12.0))
                .rounded(px(6.0))
                .bg(move || if on_knob_bg() { theme().primary_foreground } else { theme().foreground })
                // 开时圆点靠右（轨道宽 30、内边距 2、圆点 12：位移 14）
                .ml(move || if on_knob_ml() { px(14.0) } else { px(0.0) }),
        )
        .into_element()
}

/// 开关行：标签 + 说明 + 开关；读 `settings.<ns>.<key>`，翻转即 `set_settings({ns:{key:on}})`，
/// 失败弹「保存失败」且开关自动回弹（设置没变，读取值也没变）。同旧版 `switchHtml` + `bindToggles`。
pub fn toggle_row(
    ns: &'static str,
    key: &'static str,
    label: impl IntoReactive<SharedString>,
    help: impl IntoReactive<SharedString>,
) -> AnyElement {
    let state = store::state();
    let read = {
        let state = state.clone();
        move || state.with(|s| s.bool(ns, key).unwrap_or(false))
    };
    let flip = {
        move |on: bool| {
            let patch = json!({ ns: { key: on } });
            spawn(async move {
                if let Err(e) = store::set_settings(patch).await {
                    alert(l10n::tr_format("保存失败: {}", &[&e])).await;
                }
            });
        }
    };
    row(label, Some(help_text(help)), toggle(read, flip))
}

/// 数字输入框：草稿随 `value()` 重置（设置被别处改了也跟过去），非法（非数字 / 负数 / 溢出）时红框。
/// `on_change` 只报草稿文本；真正保存时调用方用 [`parse_u32`] 校验。
pub fn number_field(
    value: impl Fn() -> String + 'static,
    width: f32,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let draft = signal(value());
    {
        let draft = draft.clone();
        effect(move || {
            let next = value();
            if next != draft.get_untracked() {
                draft.set(next);
            }
        });
    }
    let valid = {
        let draft = draft.clone();
        move || parse_u32(&draft.get()).is_some()
    };
    let change = {
        move |s: &str| on_change(s)
    };
    view()
        .w(px(width))
        .h(px(CONTROL))
        .rounded(px(4.0))
        .border_1()
        .border_color(move || {
            if valid() { theme().border } else { theme().destructive }
        })
        .bg(widgets::code_background())
        .px(px(7.0))
        .child(
            nsh_base::input()
                .value(move || draft.get())
                .on_change(move |s: &str| {
                    draft.set(s.to_owned());
                    change(s);
                })
                .keyboard_type(KeyboardType::Number)
                .text_size(px(SMALL))
                .text_color(widgets::foreground())
                .caret_color(move || color(theme().foreground))
                .flex_1()
                .h(px(CONTROL - 2.0)),
        )
        .into_element()
}

/// 单行文本框（同 [`number_field`]，不校验）。
pub fn text_field(
    value: impl Fn() -> String + 'static,
    placeholder: impl Into<SharedString>,
    width: f32,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    text_field_with(value, placeholder, width, || false, on_change)
}

/// [`text_field`] 的校验变体：`invalid()` 为真时红框（如方案名含非法字符）。
pub fn text_field_with(
    value: impl Fn() -> String + 'static,
    placeholder: impl Into<SharedString>,
    width: f32,
    invalid: impl Fn() -> bool + 'static,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let draft = signal(value());
    {
        let draft = draft.clone();
        effect(move || {
            let next = value();
            if next != draft.get_untracked() {
                draft.set(next);
            }
        });
    }
    view()
        .w(px(width))
        .h(px(CONTROL))
        .rounded(px(4.0))
        .border_1()
        .border_color(move || if invalid() { theme().destructive } else { theme().border })
        .bg(widgets::code_background())
        .px(px(7.0))
        .child(
            nsh_base::input()
                .value(move || draft.get())
                .on_change(move |s: &str| {
                    draft.set(s.to_owned());
                    on_change(s);
                })
                .placeholder({
                    let placeholder: SharedString = placeholder.into();
                    placeholder.to_string()
                })
                .placeholder_color(move || color(widgets::mute()()))
                .font_family(move || widgets::mono_family())
                .text_size(px(SMALL))
                .text_color(widgets::foreground())
                .caret_color(move || color(theme().foreground))
                .flex_1()
                .h(px(CONTROL - 2.0)),
        )
        .into_element()
}

/// 解析非负整数（u32）：去空白、只认 ASCII 数字；空串 / 负数 / 小数 / 溢出都是 None。
pub fn parse_u32(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u32>().ok()
}

/// 解析整数（i64）：允许前导 `-`，其余同 [`parse_u32`]。
pub fn parse_i64(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<i64>().ok()
}

/// 按钮样子（Bulma）：primary 实心主色；light 默认描边；dangerLight 浅红底红字（`is-danger.is-light`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Light,
    DangerLight,
}

/// 按钮（`.button.is-small`：高 26、内边距 8、圆角 4、字号 10.5）。
pub fn button(label: impl IntoReactive<SharedString>, kind: ButtonKind, on_press: impl Fn() + 'static) -> AnyElement {
    styled_button(label, kind, false, on_press)
}

/// [`button`] 的可选中变体（分段选择器用）：`selected` 为真时画成 primary。
fn styled_button(
    label: impl IntoReactive<SharedString>,
    kind: ButtonKind,
    force_selected: bool,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let _ = force_selected;
    view()
        .h(px(CONTROL))
        .items_center()
        .justify_center()
        .px(px(9.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(move || match kind {
            ButtonKind::Primary => theme().primary,
            _ => theme().border,
        })
        .bg(move || match kind {
            ButtonKind::Primary => theme().primary,
            ButtonKind::DangerLight => theme().destructive.opacity(0.15),
            ButtonKind::Light => theme().background,
        })
        .text_color(move || match kind {
            ButtonKind::Primary => theme().primary_foreground,
            ButtonKind::DangerLight => theme().destructive,
            ButtonKind::Light => theme().foreground,
        })
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.6))
        .cursor(Cursor::Pointer)
        .on_press(on_press)
        .child(text(label).text_size(px(SMALL)).font_weight(FontWeight::MEDIUM))
        .into_element()
}

/// 分段选择器（`.buttons.has-addons`）：`(值, 文案)` 若干，首尾圆角、中间拼接；选中项 primary。
/// `selected` 读当前值，点击回调新值。
pub fn segmented(
    options: &'static [(&'static str, &'static str)],
    selected: impl Fn() -> String + 'static,
    on_pick: impl Fn(&'static str) + 'static,
) -> AnyElement {
    let last = options.len().saturating_sub(1);
    let selected: Rc<dyn Fn() -> String> = Rc::new(selected);
    let on_pick: Rc<dyn Fn(&'static str)> = Rc::new(on_pick);
    view()
        .flex_row()
        .items_center()
        .children(
            options
                .iter()
                .enumerate()
                .map(|(index, &(value, label))| {
                    let selected = selected.clone();
                    let on_pick = on_pick.clone();
                    segment_button(
                        l10n::tr(label),
                        move || selected().as_str() == value,
                        index == 0,
                        index == last,
                        move || on_pick(value),
                    )
                }),
        )
        .into_element()
}

/// 分段里的一格：`is-first` / `is-last` 决定圆角，选中的画 primary；相邻两格 border 重叠 1px。
fn segment_button(
    label: impl Fn() -> String + 'static,
    selected: impl Fn() -> bool + 'static,
    first: bool,
    last: bool,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let selected: Rc<dyn Fn() -> bool> = Rc::new(selected);
    let selected_bg = selected.clone();
    let selected_fg = selected.clone();
    view()
        .h(px(CONTROL))
        .items_center()
        .px(px(9.0))
        .map(|v| if first { v.rounded_tl(px(4.0)).rounded_bl(px(4.0)) } else { v })
        .map(|v| if last { v.rounded_tr(px(4.0)).rounded_br(px(4.0)) } else { v })
        .border_1()
        .border_color(move || if selected() { theme().primary } else { theme().border })
        .bg(move || if selected_bg() { theme().primary } else { theme().background })
        .text_color(move || if selected_fg() { theme().primary_foreground } else { theme().foreground })
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.6))
        .cursor(Cursor::Pointer)
        // 中间格向左叠 1px，拼成一条
        .map(|v| if first { v } else { v.ml(px(-1.0)) })
        .on_press(on_press)
        .child(text(label).text_size(px(SMALL)))
        .into_element()
}

/// 下拉选择（`.select.is-small`）：触发按钮 + 绝对定位的选项列表（z-index 盖住下方行）。
/// `options` 的文案是源串（经 l10n 翻译）；`selected` 读当前值；选中回调新值。
pub fn select(
    options: &'static [(&'static str, &'static str)],
    selected: impl Fn() -> String + 'static,
    on_change: impl Fn(&'static str) + 'static,
) -> AnyElement {
    let open = signal(false);
    let selected: Rc<dyn Fn() -> String> = Rc::new(selected);
    let on_change: Rc<dyn Fn(&'static str)> = Rc::new(on_change);
    let selected_list = selected.clone();
    let current = {
        move || {
            let value = selected();
            options
                .iter()
                .find(|(v, _)| *v == value)
                .map(|(_, label)| l10n::translate(label))
                .unwrap_or(value)
        }
    };
    let toggle = open.clone();
    view()
        .relative()
        .child(
            view()
                .h(px(CONTROL))
                .items_center()
                .gap(px(5.0))
                .px(px(8.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(widgets::border())
                .bg(widgets::code_background())
                .cursor(Cursor::Pointer)
                .hover(|s| s.opacity(0.85))
                .on_press(move || toggle.update(|o| *o = !*o))
                .child(text(current).text_size(px(SMALL)).text_color(widgets::foreground()))
                .child(text("▾").text_size(px(8.0)).text_color(widgets::mute()))
        )
        .child(when(open, move || {
            view()
                .absolute()
                .top(px(CONTROL + 2.0))
                .left(px(0.0))
                .min_w(px(120.0))
                .z_index(10)
                .rounded(px(6.0))
                .border_1()
                .border_color(widgets::border())
                .bg(move || theme().popover)
                .shadow([BoxShadow {
                    offset_x: px(0.0),
                    offset_y: px(4.0),
                    blur: px(12.0),
                    spread: px(0.0),
                    color: rgba(0x00000033).into(),
                    inset: false,
                }])
                .py(px(3.5))
                .flex_col()
                .children(options.iter().map(|&(value, label)| {
                    let selected = selected_list.clone();
                    let on_change = on_change.clone();
                    let open = open.clone();
                    option_row(l10n::tr(label), move || selected().as_str() == value, move || {
                        on_change(value);
                        open.set(false);
                    })
                }))
        }))
        .into_element()
}

/// 下拉里的一行：悬停底色、选中打 ✓。
fn option_row(
    label: impl Fn() -> String + 'static,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(4.0))
        .cursor(Cursor::Pointer)
        .hover(|s| s.bg(theme().accent))
        .on_press(on_press)
        .child(text(move || if selected() { "✓".to_owned() } else { String::new() }).text_size(px(SMALL)).text_color(move || theme().primary).w(px(9.0)))
        .child(text(label).text_size(px(SMALL)).text_color(widgets::foreground()))
        .into_element()
}

/// 内联标签（`.tag.is-light`）：success 绿、danger 红、light 灰。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    Success,
    Danger,
    Light,
}

/// 小标签（`.tag.is-small.is-light`：高 18、圆角 4、字号 9.5）。
pub fn tag(content: impl IntoReactive<SharedString>, kind: TagKind) -> AnyElement {
    let (bg, fg): (Box<dyn Fn() -> AdaptiveColor>, Box<dyn Fn() -> AdaptiveColor>) = match kind {
        TagKind::Success => (Box::new(move || theme().color("success").unwrap_or_else(|| theme().primary).opacity(0.15)), Box::new(move || theme().color("success").unwrap_or_else(|| theme().primary))),
        TagKind::Danger => (Box::new(move || theme().destructive.opacity(0.15)), Box::new(move || theme().destructive)),
        TagKind::Light => (Box::new(move || theme().muted), Box::new(move || theme().muted_foreground)),
    };
    view()
        .h(px(18.0))
        .items_center()
        .px(px(6.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_color(fg)
        .child(text(content).text_size(px(9.5)).font_weight(FontWeight::MEDIUM))
        .into_element()
}

/// 键值表（`.table.is-narrow.is-fullwidth`）：左列灰字标签（宽 `label_width`），右列等宽正文；行间浅分隔线。
/// 每格是 `Reactive<SharedString>`（闭包 / 信号 / 常量都 `.into_reactive()`），同一列可以是不同来源。
pub fn kv_table(label_width: f32, rows: Vec<(Reactive<SharedString>, Reactive<SharedString>)>) -> AnyElement {
    let count = rows.len();
    view()
        .flex_col()
        .w_full()
        .children(rows.into_iter().enumerate().map(|(index, (label, value))| {
            let last = index + 1 == count;
            view()
                .flex_row()
                .items_start()
                .gap(px(10.0))
                .py(px(3.5))
                .map(|v| if last { v } else { v.border_b_1().border_color(widgets::border_light()) })
                .child(text(label).w(px(label_width)).text_size(px(SMALL)).text_color(widgets::secondary()))
                .child(widgets::mono(value).text_size(px(SMALL)).text_color(widgets::foreground()).flex_1())
                .into_element()
        }))
        .into_element()
}

/// 复选框（`.checkbox`：13×13 方框，选中画 ✓）。
pub fn checkbox(checked: impl Fn() -> bool + 'static, on_change: impl Fn(bool) + 'static) -> AnyElement {
    let checked: Rc<dyn Fn() -> bool> = Rc::new(checked);
    let read = checked.clone();
    let tick_fg = checked.clone();
    let tick_bg = checked.clone();
    view()
        .size(px(13.0))
        .rounded(px(3.0))
        .items_center()
        .justify_center()
        .border_1()
        .border_color(move || if checked() { theme().primary } else { theme().border })
        .bg(move || if tick_bg() { theme().primary } else { theme().background })
        .cursor(Cursor::Pointer)
        .hover(|s| s.opacity(0.85))
        .on_press(move || on_change(!read()))
        .child(text("✓").text_size(px(9.0)).text_color(move || theme().primary_foreground).opacity(move || if tick_fg() { 1.0_f32 } else { 0.0_f32 }))
        .into_element()
}

/// 右对齐的一组按钮（`.field.is-grouped`，间距 7）。
pub fn button_group(buttons: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .pt(px(11.2))
        .children(buttons)
        .into_element()
}

/// 危险色横幅（`.notification.is-danger.is-light`）：读取失败之类的整块提示。
pub fn danger_banner(content: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .w_full()
        .rounded(px(4.0))
        .bg(move || theme().destructive.opacity(0.12))
        .px(px(12.0))
        .py(px(10.0))
        .child(
            text(content)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(move || theme().destructive),
        )
        .into_element()
}

/// 弹一个确认框（`window.confirm`）：`message` 是源串（翻译后显示），`confirm_label` 是确认键文案
/// （如 "删除" / "确定"）。返回用户是否按了确认。
pub async fn confirm(message: String, confirm_label: &'static str) -> bool {
    let answer = nsh_base::alert_dialog()
        .title("快键 QuickCaps")
        .description(l10n::translate(&message))
        .cancel("cancel", l10n::translate("取消"))
        .destructive("ok", l10n::translate(confirm_label))
        .show();
    matches!(answer.await, Ok(result) if result.action.as_deref() == Some("ok"))
}

/// 弹一个提示框（`window.alert`）。
pub async fn alert(message: String) {
    let _ = nsh_base::alert_dialog()
        .title("快键 QuickCaps")
        .description(l10n::translate(&message))
        .action("ok", l10n::translate("确定"))
        .show()
        .await;
}

/// toast（旧版 `toast()`）：源串翻译后交给本地 toast 窗口（同 Phase 1）。
pub fn toast(message: &str) {
    crate::windows::toast::show(l10n::translate(message), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_validated() {
        assert_eq!(parse_u32("200"), Some(200));
        assert_eq!(parse_u32(" 42 "), Some(42));
        assert_eq!(parse_u32(""), None);
        assert_eq!(parse_u32("-1"), None);
        assert_eq!(parse_u32("1.5"), None);
        assert_eq!(parse_u32("1e3"), None);
        assert_eq!(parse_u32("abc"), None);
        assert_eq!(parse_u32("4294967296"), None, "溢出");
        assert_eq!(parse_u32("４"), None, "全角数字不认");
        assert_eq!(parse_i64("-15"), Some(-15));
        assert_eq!(parse_i64("15"), Some(15));
        assert_eq!(parse_i64("-"), None);
        assert_eq!(parse_i64("--1"), None);
    }
}
