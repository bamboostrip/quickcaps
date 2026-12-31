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

/// 下拉选择（`.select.is-small`）：触发按钮 + 弹出的选项列表（[`popup_list`]：NSH `overlay` 锚在触发按钮下方，
/// 脱离滚动区裁剪、盖在页面之上）。`options` 的文案是源串（经 l10n 翻译）；`selected` 读当前值；选中回调新值。
pub fn select(
    options: &'static [(&'static str, &'static str)],
    selected: impl Fn() -> String + 'static,
    on_change: impl Fn(&'static str) + 'static,
) -> AnyElement {
    let open = signal(false);
    let trigger = element_ref();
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
        .child(
            view()
                .element_ref(&trigger)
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
            let rows = options.iter().map(|&(value, label)| {
                    let selected = selected_list.clone();
                    let on_change = on_change.clone();
                    let open = open.clone();
                    option_row(l10n::tr(label), move || selected().as_str() == value, move || {
                        on_change(value);
                        open.set(false);
                    })
                }).collect();
            popup_list(&trigger, open.clone(), |card| card.min_w(px(120.0)), rows)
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

/// 下拉的弹出列表：NSH 的 `overlay`（核心把它放在锚点——触发按钮——下方 2px、左对齐，脱离父级的布局与裁剪，
/// 盖在整个页面之上；`nsh_base::select` 的 popup 就是这么做的），不再用 `absolute + z_index`：那样会被滚动区裁掉、
/// 而且 headless 的命中测试不认 z-index（后画的行会把列表「盖住」，`press` 报 covered）。
/// 列表或触发按钮之外按下即关闭（`on_press_outside`）。`size` 给卡片定宽 / 限高。
fn popup_list(
    anchor: &ElementRef,
    open: Signal<bool>,
    size: impl FnOnce(View) -> View,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let outside = open;
    overlay()
        .anchor(anchor)
        .placement(Placement::Bottom)
        .align(Align::Start)
        .offset(px(2.0))
        .on_press_outside(move |_: &Point<Points>| outside.set(false))
        .child(
            size(view())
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
                .children(rows),
        )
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
    danger_banner_with_action(content, None)
}

/// 带一个尾部动作的危险横幅：文案占满一行（可换行），右侧放按钮（如离线时的「启动引擎」）。
pub fn danger_banner_with_action(
    content: impl IntoReactive<SharedString>,
    action: Option<AnyElement>,
) -> AnyElement {
    view()
        .w_full()
        .rounded(px(4.0))
        .bg(move || theme().destructive.opacity(0.12))
        .px(px(12.0))
        .py(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(11.2))
        .child(
            text(content)
                .flex_1()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(move || theme().destructive),
        )
        .children(action)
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

/// 弹一个提示框，但**不再翻译**文案：给「模板已翻译 + 动态值原样」的拼好文本用（旧版 `protect()` 的作用），
/// 例如 `l10n::tr_format("保存失败: {}", &[&engine_error])`，引擎的错误串再过一遍子串表会被拆坏。
pub async fn alert_raw(message: String) {
    let _ = nsh_base::alert_dialog()
        .title("快键 QuickCaps")
        .description(message)
        .action("ok", l10n::translate("确定"))
        .show()
        .await;
}

/// 多行文本区（旧版 `textarea.cx-editor` / `pre#logbox`）：NSH 多行 `Input`，等宽字体、代码底色、圆角 4、1px 边框，
/// 关闭拼写检查与自动纠错。高度随内容在 `min_h`..`max_h` 之间增长，超出即在框内滚动（RichEdit 自己滚）。
/// `value()` 读取即订阅：外部重置草稿信号（重新读取 / 恢复默认 / 拉到日志）时文本跟着换；
/// `readonly` 为真时只能选中复制、不能改（日志框）。`on_change` 报新文本（只读框不会触发）。
pub fn text_area(
    value: impl Fn() -> String + 'static,
    min_h: f32,
    max_h: f32,
    readonly: bool,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    text_area_placeholder(value, min_h, max_h, readonly, "", on_change)
}

/// [`text_area`] 的带占位符版（IPC 调试窗的请求体框：空时提示「JSON 请求体，可留空」）。
pub fn text_area_placeholder(
    value: impl Fn() -> String + 'static,
    min_h: f32,
    max_h: f32,
    readonly: bool,
    placeholder: impl Into<SharedString>,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let placeholder: SharedString = placeholder.into();
    view()
        .w_full()
        .rounded(px(4.0))
        .border_1()
        .border_color(widgets::border())
        .bg(widgets::code_background())
        .px(px(8.4))
        .py(px(7.0))
        .child(
            nsh_base::input()
                .value(value)
                .multiline(true)
                .readonly(readonly)
                .spell_check(false)
                .auto_correct(false)
                .placeholder(placeholder.to_string())
                .placeholder_color(move || color(widgets::mute()()))
                .on_change(on_change)
                .font_family(move || widgets::mono_family())
                .text_size(px(11.2))
                .line_height(px(15.4))
                .text_color(widgets::foreground())
                .caret_color(move || color(theme().foreground))
                .selection_color(move || color(theme().primary.opacity(0.35)))
                .w_full()
                .min_h(px(min_h))
                .max_h(px(max_h)),
        )
        .into_element()
}

/// 代码编辑框（键位页的 `keymap.jsonc` 编辑器，旧版 `textarea.cx-editor` 的 min-height 300px）：可编辑。
pub fn code_editor(value: impl Fn() -> String + 'static, on_change: impl Fn(&str) + 'static) -> AnyElement {
    text_area(value, 300.0, 420.0, false, on_change)
}

/// 只读日志框（高级页「查看引擎日志」，旧版 `pre#logbox` 的 max-height 240px）：可选可复制，不可编辑。
pub fn log_box(value: impl Fn() -> String + 'static) -> AnyElement {
    text_area(value, 28.0, 240.0, true, |_| {})
}

/// 一排拼接按钮（旧版键位页的层按钮 `.buttons.has-addons`，选中项 primary）：与 [`segmented`] 同样子，
/// 但选项是运行时数据（层名）——`labels()` 读当前全部选项（配置变了就重画），`selected()` 读选中下标，
/// 点击回调新下标。层多时自动换行。
pub fn choice_buttons(
    labels: impl Fn() -> Vec<String> + 'static,
    selected: impl Fn() -> usize + 'static,
    on_pick: impl Fn(usize) + 'static,
) -> AnyElement {
    let labels: Rc<dyn Fn() -> Vec<String>> = Rc::new(labels);
    let selected: Rc<dyn Fn() -> usize> = Rc::new(selected);
    let on_pick: Rc<dyn Fn(usize)> = Rc::new(on_pick);
    dynamic(move || {
        let names = labels();
        let count = names.len();
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .children(names.into_iter().enumerate().map({
                let selected = selected.clone();
                let on_pick = on_pick.clone();
                move |(index, name)| {
                    let selected = selected.clone();
                    let on_pick = on_pick.clone();
                    segment_button(
                        move || name.clone(),
                        move || selected() == index,
                        index == 0,
                        index + 1 == count,
                        move || on_pick(index),
                    )
                }
            }))
            .into_element()
    })
}

/// 简单表格（旧版 `.table.is-fullwidth.is-narrow`）：`headers` 是 `(列宽, 源文案)`，最后一列吃掉剩余宽度；
/// `rows` 是每行各格的元素（列数少了就空着）。表头下常规分隔线、行间浅分隔线，格内上下 .25em 内边距。
pub fn table(headers: &'static [(f32, &'static str)], rows: Vec<Vec<AnyElement>>) -> AnyElement {
    let columns = headers.len();
    let count = rows.len();
    let head = view()
        .flex_row()
        .items_center()
        .border_b_1()
        .border_color(widgets::border())
        .pb(px(5.0))
        .children(headers.iter().enumerate().map(|(index, &(width, label))| {
            table_cell(
                index,
                columns,
                width,
                text(l10n::tr(label))
                    .text_size(px(SMALL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(widgets::secondary())
                    .into_element(),
            )
        }))
        .into_element();
    let body = view()
        .flex_col()
        .w_full()
        .children(rows.into_iter().enumerate().map(|(index, cells)| {
            let last = index + 1 == count;
            view()
                .flex_row()
                .items_center()
                .py(px(5.0))
                .map(|v| if last { v } else { v.border_b_1().border_color(widgets::border_light()) })
                .children(
                    cells
                        .into_iter()
                        .chain(std::iter::repeat_with(|| view().into_element()))
                        .take(columns)
                        .enumerate()
                        .map(|(column, content)| table_cell(column, columns, headers[column].0, content)),
                )
                .into_element()
        }))
        .into_element();
    view().flex_col().w_full().child(head).child(body).into_element()
}

/// 表格的一格：前 n-1 列定宽，最后一列 `flex_1`；右内边距隔开相邻格。
fn table_cell(index: usize, columns: usize, width: f32, content: AnyElement) -> AnyElement {
    let cell = view().flex_row().items_center().gap(px(3.5)).min_w(px(0.0)).pr(px(7.0));
    if index + 1 == columns { cell.flex_1() } else { cell.w(px(width)) }.child(content).into_element()
}

/// 下拉选择（[`select`] 的动态选项版）：选项是运行时的名字列表（层名、方案名，原样显示不翻译），
/// 值与文案相同；`selected()` 读当前值，选中回调新值。列表为空时显示占位。
pub fn select_named(
    names: impl Fn() -> Vec<String> + 'static,
    selected: impl Fn() -> String + 'static,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let open = signal(false);
    let trigger = element_ref();
    let names: Rc<dyn Fn() -> Vec<String>> = Rc::new(names);
    let selected: Rc<dyn Fn() -> String> = Rc::new(selected);
    let on_change: Rc<dyn Fn(&str)> = Rc::new(on_change);
    let current = {
        let selected = selected.clone();
        move || selected().to_owned()
    };
    let toggle = open.clone();
    view()
        .w(px(260.0))
        .child(
            view()
                .element_ref(&trigger)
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
                .child(
                    widgets::mono(move || {
                        let value = current();
                        if value.is_empty() { l10n::translate("（无）") } else { value }
                    })
                    .text_size(px(SMALL))
                    .text_color(widgets::foreground())
                    .truncate(),
                )
                .child(text("▾").text_size(px(8.0)).text_color(widgets::mute())),
        )
        .child(when(open, move || {
            let selected_list = selected.clone();
            let rows = names().into_iter().map({
                    let selected_list = selected_list.clone();
                    let on_change = on_change.clone();
                    let open = open.clone();
                    move |name| {
                        let label = Rc::new(name);
                        let shown = label.clone();
                        let current = label.clone();
                        let picked = label.clone();
                        let selected_list = selected_list.clone();
                        let on_change = on_change.clone();
                        let open = open.clone();
                        option_row(
                            move || shown.as_str().to_owned(),
                            move || selected_list() == current.as_str(),
                            move || {
                                on_change(picked.as_str());
                                open.set(false);
                            },
                        )
                    }
                }).collect();
            popup_list(&trigger, open.clone(), |card| card.w(px(260.0)).max_h(px(200.0)).overflow_hidden(), rows)
        }))
        .into_element()
}

/// 可输入也可下拉的框（旧版 `<input list=…>` + `<datalist>`，IPC 调试窗的路由框）：单行等宽文本框 + 「▾」按钮，
/// 弹出列表（NSH `overlay`，同 [`select`]）只列**包含当前文本**的建议（大小写不敏感），可滚动；选一条即写入文本并关闭。
/// `value()` 读当前文本（读取即订阅：回显最后一条时框跟着换），`on_change` 报用户输入 / 选中的新文本。
/// `suggestions` 原样显示（路由名不翻译）。
pub fn combo_field(
    value: impl Fn() -> String + 'static,
    placeholder: impl Into<SharedString>,
    suggestions: &'static [&'static str],
    width: f32,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let open = signal(false);
    let trigger = element_ref();
    let value: Rc<dyn Fn() -> String> = Rc::new(value);
    let on_change: Rc<dyn Fn(&str)> = Rc::new(on_change);
    let toggle = open.clone();
    let placeholder: SharedString = placeholder.into();
    let field_value = value.clone();
    let field_change = on_change.clone();
    view()
        .element_ref(&trigger)
        .flex_row()
        .items_center()
        .w(px(width))
        .gap(px(3.5))
        .child(text_field_with(
            move || field_value(),
            placeholder,
            width - CONTROL - 3.5,
            || false,
            move |s: &str| field_change(s),
        ))
        .child(
            view()
                .size(px(CONTROL))
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(widgets::border())
                .bg(widgets::code_background())
                .cursor(Cursor::Pointer)
                .hover(|s| s.opacity(0.85))
                .on_press(move || toggle.update(|o| *o = !*o))
                .child(text("▾").text_size(px(8.0)).text_color(widgets::mute())),
        )
        .child(when(open, move || {
            let query = value().trim().to_lowercase();
            let rows = suggestions
                .iter()
                .filter(|s| query.is_empty() || s.to_lowercase().contains(&query))
                .map(|s| {
                    let picked = on_change.clone();
                    let open = open.clone();
                    let current = value.clone();
                    let label: &'static str = s;
                    option_row(
                        move || label.to_owned(),
                        move || current().trim() == label,
                        move || {
                            picked(label);
                            open.set(false);
                        },
                    )
                })
                .collect::<Vec<_>>();
            let outside = open.clone();
            let empty = rows.is_empty();
            overlay()
                .anchor(&trigger)
                .placement(Placement::Bottom)
                .align(Align::Start)
                .offset(px(2.0))
                .on_press_outside(move |_: &Point<Points>| outside.set(false))
                .child(
                    view()
                        .w(px(width))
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
                        .child(if empty {
                            text(l10n::translate("（空）")).text_size(px(SMALL)).text_color(widgets::mute()).px(px(8.0)).into_element()
                        } else {
                            scroll().max_h(px(220.0)).flex_col().children(rows).into_element()
                        }),
                )
                .into_element()
        }))
        .into_element()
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
