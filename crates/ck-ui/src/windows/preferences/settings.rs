//! 偏好设置与各窗口共用的表单件（圆角、系统字体、卡片分组）。
//!
//! 都是普通函数（不是组件）：当元素直接用，内部状态（草稿、下拉开合）用闭包里的信号；
//! 外部数据一律用「读取即订阅」的闭包传进来，换语言 / 换主题 / 设置变了都会原地重绘。
//!
//! 视觉：卡片 14px 圆角、浅边框与轻阴影；控件高 30px、圆角 8px；正文 13.5px，说明 11.5px。
//! NSH 的 view() 默认纵向布局，所有横排 / 固定高度控件都显式写 flex_row + items_center，
//! 文字带行高，避免文字贴在控件顶部。
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::json;

use super::{l10n, store};
use crate::widgets;

/// 控件高度。
pub const CONTROL: f32 = 30.0;
/// 控件字号。
pub const SMALL: f32 = 12.5;
/// 说明文字字号。
pub const HELP: f32 = 11.5;
/// 行标题字号。
pub const LABEL: f32 = 13.5;
/// 行标题行高。
const LABEL_LINE: f32 = 19.0;

/// 卡片（白底、圆角 14、细边框、轻阴影、内边距 18×14）。
pub fn box_card() -> View {
    view()
        .flex_col()
        .w_full()
        .rounded(px(widgets::RADIUS_CARD))
        .border_1()
        .border_color(widgets::border_light())
        .bg(move || theme().card)
        .shadow(widgets::soft_shadow())
        .px(px(18.0))
        .py(px(14.0))
}

/// 页标题（24px、600）。
pub fn page_title(title: impl IntoReactive<SharedString>) -> AnyElement {
    text(title)
        .text_size(px(24.0))
        .line_height(px(30.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(widgets::strong())
        .into_element()
}

/// 区块：卡片上方的标题 + 卡片。标题在卡片外，像 macOS 设置分组。
pub fn section(title: impl IntoReactive<SharedString>, body: impl IntoElement) -> AnyElement {
    view()
        .flex_col()
        .w_full()
        .gap(px(8.0))
        .child(section_title(title))
        .child(box_card().child(body))
        .into_element()
}

/// 区块标题（15px、600）。
pub fn section_title(title: impl IntoReactive<SharedString>) -> AnyElement {
    text(title)
        .text_size(px(15.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(widgets::strong())
        .px(px(2.0))
        .into_element()
}

/// 说明文字（11.5px、次级灰、行高 16）。
pub fn help_text(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(HELP))
        .line_height(px(16.0))
        .text_color(widgets::secondary())
        .into_element()
}

/// 表单下方的小字说明（11px、弱化灰）。
pub fn field_help(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(11.0))
        .line_height(px(15.0))
        .text_color(widgets::mute())
        .pt(px(4.0))
        .into_element()
}

/// 行标签块：标题（13.5、500、强调色）+ 可选说明（11.5、次级灰）；占满剩余宽度。
pub fn row_label(label: impl IntoReactive<SharedString>, help: Option<AnyElement>) -> AnyElement {
    view()
        .flex_1()
        .flex_col()
        .min_w(px(0.0))
        .gap(px(3.0))
        .child(
            text(label)
                .text_size(px(LABEL))
                .line_height(px(LABEL_LINE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(widgets::strong()),
        )
        .children(help)
        .into_element()
}

/// 设置行：标签块 + 尾部控件（无分隔线，分隔线由 rows 统一画）。
pub fn row(label: impl IntoReactive<SharedString>, help: Option<impl IntoElement>, trailing: impl IntoElement) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .py(px(11.0))
        .child(row_label(label, help.map(IntoElement::into_element)))
        .child(trailing)
        .into_element()
}

/// 带分隔线的自定义行（第一行 first 为真时不画顶部线）。
pub fn row_with(label: impl IntoElement, trailing: impl IntoElement, first: bool) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .py(px(11.0))
        .map(|v| if first { v } else { v.border_t_1().border_color(widgets::border_light()) })
        .child(label)
        .child(trailing)
        .into_element()
}

/// 一组设置行：行与行之间画 1px 浅分隔线。
pub fn rows(items: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_col()
        .w_full()
        .children(items.into_iter().enumerate().flat_map(|(index, item)| {
            let mut parts = Vec::new();
            if index > 0 {
                parts.push(
                    view()
                        .w_full()
                        .h(px(1.0))
                        .bg(widgets::border_light())
                        .into_element(),
                );
            }
            parts.push(item);
            parts
        }))
        .into_element()
}

/// 开关（轨道 40×24、圆点 20；开启为主色/绿色轨道）。on 读当前值，翻转时回调新值。
pub fn toggle(on: impl Fn() -> bool + 'static, on_change: impl Fn(bool) + 'static) -> AnyElement {
    let on: Rc<dyn Fn() -> bool> = Rc::new(on);
    let on_bg = on.clone();
    let on_ml = on.clone();
    view()
        .w(px(40.0))
        .h(px(24.0))
        .rounded(px(12.0))
        .p(px(2.0))
        .flex_row()
        .items_center()
        .bg(move || {
            if on_bg() {
                widgets::success()()
            } else {
                widgets::switch_off()()
            }
        })
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.75))
        .cursor(Cursor::Pointer)
        .on_press(move || on_change(!on()))
        .child(
            view()
                .size(px(20.0))
                .rounded(px(10.0))
                .bg(widgets::switch_knob())
                .shadow([BoxShadow {
                    offset_x: px(0.0),
                    offset_y: px(1.0),
                    blur: px(2.0),
                    spread: px(0.0),
                    color: rgba(0x00000040).into(),
                    inset: false,
                }])
                // 开时圆点靠右（轨道 40、内边距 2、圆点 20：位移 16）
                .ml(move || if on_ml() { px(16.0) } else { px(0.0) })
                ,
        )
        .into_element()
}

/// 开关行：读 settings.<ns>.<key>，翻转即保存，失败弹提示（设置没变，开关自动回弹）。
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
                    alert_raw(l10n::tr_format("保存失败: {}", &[&e])).await;
                }
            });
        }
    };
    row(label, Some(help_text(help)), toggle(read, flip))
}

/// 数字输入框：草稿随 value() 重置，非法（非数字 / 负数 / 溢出）时红框。
pub fn number_field(
    value: impl Fn() -> String + 'static,
    width: f32,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    // 用 computed 收窄到这一个字符串，再派生草稿：父级全局状态每秒 tick 不会冲掉正在输入的内容。
    let saved = computed(value);
    let draft = nsh_core::element::linked_signal(move || saved.get());
    let valid = {
        let draft = draft.clone();
        move || parse_u32(&draft.get()).is_some()
    };
    let change = move |s: &str| on_change(s);
    view()
        .w(px(width))
        .h(px(CONTROL))
        .flex_row()
        .items_center()
        .rounded(px(widgets::RADIUS_CONTROL))
        .border_1()
        .border_color(move || {
            if valid() { theme().input } else { theme().destructive }
        })
        .bg(widgets::field_bg())
        .px(px(10.0))
        .child(
            nsh_base::input()
                .value(move || draft.get())
                .on_change(move |s: &str| {
                    draft.set(s.to_owned());
                    change(s);
                })
                .keyboard_type(KeyboardType::Number)
                .text_size(px(SMALL))
                .line_height(px(16.0))
                .text_color(widgets::foreground())
                .caret_color(move || color(theme().foreground))
                .flex_1()
                .h(px(CONTROL - 2.0)),
        )
        .into_element()
}

/// 单行文本框（同 number_field，不校验）。
pub fn text_field(
    value: impl Fn() -> String + 'static,
    placeholder: impl Into<SharedString>,
    width: f32,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    text_field_with(value, placeholder, width, || false, on_change)
}

/// text_field 的校验变体：invalid() 为真时红框。
pub fn text_field_with(
    value: impl Fn() -> String + 'static,
    placeholder: impl Into<SharedString>,
    width: f32,
    invalid: impl Fn() -> bool + 'static,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let saved = computed(value);
    let draft = nsh_core::element::linked_signal(move || saved.get());
    view()
        .w(px(width))
        .h(px(CONTROL))
        .flex_row()
        .items_center()
        .rounded(px(widgets::RADIUS_CONTROL))
        .border_1()
        .border_color(move || if invalid() { theme().destructive } else { theme().input })
        .bg(widgets::field_bg())
        .px(px(10.0))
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
                .line_height(px(16.0))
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

/// 解析整数（i64）：允许前导 -，其余同 parse_u32。
pub fn parse_i64(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<i64>().ok()
}

/// 按钮样子：primary 主色实心；light 默认描边；dangerLight 浅红底红字。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Light,
    DangerLight,
}

/// 按钮（高 30、圆角 8、内边距 14、字号 12.5）。
pub fn button(label: impl IntoReactive<SharedString>, kind: ButtonKind, on_press: impl Fn() + 'static) -> AnyElement {
    button_content(label, kind, None, on_press)
}

/// 带线性图标的按钮（图标 14px，跟随按钮文字色）。
pub fn button_icon(
    label: impl IntoReactive<SharedString>,
    kind: ButtonKind,
    icon: &'static str,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    button_content(label, kind, Some(icon), on_press)
}

fn button_content(
    label: impl IntoReactive<SharedString>,
    kind: ButtonKind,
    icon: Option<&'static str>,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let base = view()
        .h(px(CONTROL))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(14.0))
        .rounded(px(widgets::RADIUS_CONTROL))
        .border_1()
        .border_color(move || match kind {
            ButtonKind::Primary => theme().primary,
            ButtonKind::DangerLight => theme().destructive.opacity(0.22),
            ButtonKind::Light => theme().input,
        })
        .bg(move || match kind {
            ButtonKind::Primary => theme().primary,
            ButtonKind::DangerLight => theme().destructive.opacity(0.10),
            ButtonKind::Light => theme().card,
        })
        .text_color(move || match kind {
            ButtonKind::Primary => theme().primary_foreground,
            ButtonKind::DangerLight => theme().destructive,
            ButtonKind::Light => theme().foreground,
        })
        .hover(|s| match kind {
            ButtonKind::Primary => s.opacity(0.90),
            ButtonKind::DangerLight => s.bg(theme().destructive.opacity(0.16)),
            ButtonKind::Light => s.bg(theme().muted),
        })
        .active(|s| s.opacity(0.75))
        .cursor(Cursor::Pointer)
        .on_press(on_press);
    let base = if let Some(icon) = icon {
        base.child(widgets::icon(icon, 14.0))
    } else {
        base
    };
    base.child(
        text(label)
            .text_size(px(SMALL))
            .line_height(px(16.0))
            .font_weight(FontWeight::MEDIUM),
    )
    .into_element()
}

/// 分段选择器：灰色轨道 + 白色选中块（macOS 风格）。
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
        .gap(px(1.0))
        .p(px(2.0))
        .rounded(px(10.0))
        .bg(widgets::segment_bg())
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

/// 分段里的一格：选中时为白色凸起，未选中透明。
fn segment_button(
    label: impl Fn() -> String + 'static,
    selected: impl Fn() -> bool + 'static,
    _first: bool,
    _last: bool,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let selected: Rc<dyn Fn() -> bool> = Rc::new(selected);
    let selected_bg = selected.clone();
    let selected_fg = selected.clone();
    let selected_border = selected.clone();
    view()
        .h(px(26.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || if selected_border() { theme().border } else { AdaptiveColor::TRANSPARENT })
        .bg(move || if selected_bg() { widgets::segment_selected()() } else { AdaptiveColor::TRANSPARENT })
        .text_color(move || if selected_fg() { widgets::strong()() } else { widgets::secondary()() })
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.75))
        .cursor(Cursor::Pointer)
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(SMALL))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .into_element()
}

/// 下拉选择（触发按钮 + 浮层选项列表）。options 文案经 l10n 翻译；selected 读当前值。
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
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(widgets::RADIUS_CONTROL))
                .border_1()
                .border_color(move || theme().input)
                .bg(widgets::field_bg())
                .cursor(Cursor::Pointer)
                .hover(|s| s.border_color(theme().primary))
                .on_press(move || toggle.update(|o| *o = !*o))
                .child(
                    text(current)
                        .text_size(px(SMALL))
                        .line_height(px(16.0))
                        .text_color(widgets::foreground()),
                )
                .child(widgets::icon(widgets::ICON_CHEVRON_DOWN, 12.0).text_color(widgets::mute())),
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
            popup_list(&trigger, open.clone(), |card| card.min_w(px(140.0)), rows)
        }))
        .into_element()
}

/// 下拉里的一行：悬停底色、选中打勾。
fn option_row(
    label: impl Fn() -> String + 'static,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(6.0))
        .mx(px(4.0))
        .rounded(px(7.0))
        .cursor(Cursor::Pointer)
        .hover(|s| s.bg(theme().accent))
        .on_press(on_press)
        .child(
            view()
                .w(px(14.0))
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    widgets::icon(widgets::ICON_CHECK, 13.0)
                        .text_color(move || theme().primary)
                        .opacity(move || if selected() { 1.0_f32 } else { 0.0_f32 }),
                ),
        )
        .child(
            text(label)
                .text_size(px(SMALL))
                .line_height(px(16.0))
                .text_color(widgets::foreground()),
        )
        .into_element()
}

/// 下拉的弹出列表：NSH overlay 锚在触发按钮下方；圆角卡片 + 轻阴影。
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
        .offset(px(4.0))
        .on_press_outside(move |_: &Point<Points>| outside.set(false))
        .child(
            size(view())
                .rounded(px(12.0))
                .border_1()
                .border_color(widgets::border())
                .bg(move || theme().popover)
                .shadow(widgets::soft_shadow())
                .py(px(4.0))
                .flex_col()
                .children(rows),
        )
        .into_element()
}

/// 内联标签：success 绿、danger 红、light 灰；胶囊形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    Success,
    Danger,
    Light,
}

/// 小标签（高 22、圆角 11、字号 11）。
pub fn tag(content: impl IntoReactive<SharedString>, kind: TagKind) -> AnyElement {
    let (bg, fg): (Box<dyn Fn() -> AdaptiveColor>, Box<dyn Fn() -> AdaptiveColor>) = match kind {
        TagKind::Success => (
            Box::new(move || widgets::success()().opacity(0.14)),
            Box::new(move || widgets::success()()),
        ),
        TagKind::Danger => (
            Box::new(move || theme().destructive.opacity(0.14)),
            Box::new(move || theme().destructive),
        ),
        TagKind::Light => (
            Box::new(move || theme().muted),
            Box::new(move || theme().muted_foreground),
        ),
    };
    view()
        .h(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(8.0))
        .rounded(px(11.0))
        .bg(bg)
        .text_color(fg)
        .child(
            text(content)
                .text_size(px(11.0))
                .line_height(px(14.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .into_element()
}

/// 键值表：左列灰字标签（宽 label_width），右列等宽正文；行间浅分隔线。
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
                .gap(px(12.0))
                .py(px(6.0))
                .map(|v| if last { v } else { v.border_b_1().border_color(widgets::border_light()) })
                .child(
                    text(label)
                        .w(px(label_width))
                        .text_size(px(SMALL))
                        .line_height(px(18.0))
                        .text_color(widgets::secondary()),
                )
                .child(
                    widgets::mono(value)
                        .text_size(px(SMALL))
                        .line_height(px(18.0))
                        .text_color(widgets::foreground())
                        .flex_1(),
                )
                .into_element()
        }))
        .into_element()
}

/// 复选框（16×16、圆角 5，选中为主色块 + 白色勾）。
pub fn checkbox(checked: impl Fn() -> bool + 'static, on_change: impl Fn(bool) + 'static) -> AnyElement {
    let checked: Rc<dyn Fn() -> bool> = Rc::new(checked);
    let read = checked.clone();
    let tick_fg = checked.clone();
    let tick_bg = checked.clone();
    let tick_border = checked.clone();
    view()
        .size(px(16.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .border_1()
        .border_color(move || if tick_border() { theme().primary } else { theme().input })
        .bg(move || if tick_bg() { theme().primary } else { widgets::field_bg()() })
        .cursor(Cursor::Pointer)
        .hover(|s| s.opacity(0.85))
        .on_press(move || on_change(!read()))
        .child(
            widgets::icon(widgets::ICON_CHECK, 11.0)
                .text_color(move || theme().primary_foreground)
                .opacity(move || if tick_fg() { 1.0_f32 } else { 0.0_f32 }),
        )
        .into_element()
}

/// 一组按钮（间距 8，顶部留白 12）。
pub fn button_group(buttons: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .pt(px(12.0))
        .children(buttons)
        .into_element()
}

/// 危险色横幅（圆角 10、浅红底）。
pub fn danger_banner(content: impl IntoReactive<SharedString>) -> AnyElement {
    danger_banner_with_action(content, None)
}

/// 带一个尾部动作的危险横幅：文案占满一行（可换行），右侧放按钮。
pub fn danger_banner_with_action(
    content: impl IntoReactive<SharedString>,
    action: Option<AnyElement>,
) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .rounded(px(10.0))
        .bg(move || theme().destructive.opacity(0.10))
        .px(px(14.0))
        .py(px(11.0))
        .child(
            text(content)
                .flex_1()
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(move || theme().destructive),
        )
        .children(action)
        .into_element()
}

/// 弹一个确认框：message 是源串（翻译后显示）。返回用户是否按了确认。
pub async fn confirm(message: String, confirm_label: &'static str) -> bool {
    let answer = nsh_base::alert_dialog()
        .title(l10n::translate("快键 QuickCaps"))
        .description(l10n::translate(&message))
        .cancel("cancel", l10n::translate("取消"))
        .destructive("ok", l10n::translate(confirm_label))
        .show();
    matches!(answer.await, Ok(result) if result.action.as_deref() == Some("ok"))
}

/// 弹一个提示框。
pub async fn alert(message: String) {
    let _ = nsh_base::alert_dialog()
        .title(l10n::translate("快键 QuickCaps"))
        .description(l10n::translate(&message))
        .action("ok", l10n::translate("确定"))
        .show()
        .await;
}

/// toast：源串翻译后交给本地 toast 窗口。
pub fn toast(message: &str) {
    crate::windows::toast::show(l10n::translate(message), None);
}

/// 已经翻译好 / 动态拼好的 toast 文案：不再过翻译表（否则会把引擎错误串或用户输入里的词二次替换）。
pub fn toast_raw(message: &str) {
    crate::windows::toast::show(message.to_owned(), None);
}

/// 弹一个提示框，但不再翻译文案（用于已拼好的动态文本）。
pub async fn alert_raw(message: String) {
    let _ = nsh_base::alert_dialog()
        .title(l10n::translate("快键 QuickCaps"))
        .description(message)
        .action("ok", l10n::translate("确定"))
        .show()
        .await;
}

/// 多行文本区：等宽、字段底色、圆角 10、1px 边框；高度在 min_h..max_h 之间。
pub fn text_area(
    value: impl Fn() -> String + 'static,
    min_h: f32,
    max_h: f32,
    readonly: bool,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    text_area_placeholder(value, min_h, max_h, readonly, "", on_change)
}

/// text_area 的带占位符版。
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
        .rounded(px(10.0))
        .border_1()
        .border_color(widgets::border())
        .bg(widgets::code_background())
        .px(px(12.0))
        .py(px(9.0))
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
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(widgets::foreground())
                .caret_color(move || color(theme().foreground))
                .selection_color(move || color(theme().primary.opacity(0.35)))
                .w_full()
                .min_h(px(min_h))
                .max_h(px(max_h)),
        )
        .into_element()
}

/// 代码编辑框（键位页的 keymap.jsonc 编辑器）。
pub fn code_editor(value: impl Fn() -> String + 'static, on_change: impl Fn(&str) + 'static) -> AnyElement {
    // 180..260 而不是旧版的 300..420：在 700 高的窗口里给下方「当前生效的键位」表格留出可见空间，
    // 超出部分由编辑框自己的滚动条滚动。
    text_area(value, 180.0, 260.0, false, on_change)
}

/// 只读日志框。
pub fn log_box(value: impl Fn() -> String + 'static) -> AnyElement {
    text_area(value, 28.0, 240.0, true, |_| {})
}

/// 一排分段按钮（运行时数据）：层按钮 / 方案选择，选中项白色凸起。层多时自动换行。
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
            .gap(px(1.0))
            .p(px(2.0))
            .rounded(px(10.0))
            .bg(widgets::segment_bg())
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

/// 简单表格：表头下分隔线、行间浅分隔线。
pub fn table(headers: &'static [(f32, &'static str)], rows: Vec<Vec<AnyElement>>) -> AnyElement {
    let columns = headers.len();
    let count = rows.len();
    let head = view()
        .flex_row()
        .items_center()
        .border_b_1()
        .border_color(widgets::border())
        .pb(px(8.0))
        .children(headers.iter().enumerate().map(|(index, &(width, label))| {
            table_cell(
                index,
                columns,
                width,
                text(l10n::tr(label))
                    .text_size(px(HELP))
                    .line_height(px(16.0))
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
                .py(px(8.0))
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

/// 表格的一格：前 n-1 列定宽，最后一列 flex_1；右内边距隔开相邻格。
fn table_cell(index: usize, columns: usize, width: f32, content: AnyElement) -> AnyElement {
    let cell = view().flex_row().items_center().gap(px(6.0)).min_w(px(0.0)).pr(px(8.0));
    if index + 1 == columns { cell.flex_1() } else { cell.w(px(width)) }.child(content).into_element()
}

/// 下拉选择（动态选项）：选项是运行时的名字列表（层名、方案名，原样显示不翻译）。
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
        .w(px(280.0))
        .child(
            view()
                .element_ref(&trigger)
                .h(px(CONTROL))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(widgets::RADIUS_CONTROL))
                .border_1()
                .border_color(move || theme().input)
                .bg(widgets::field_bg())
                .cursor(Cursor::Pointer)
                .hover(|s| s.border_color(theme().primary))
                .on_press(move || toggle.update(|o| *o = !*o))
                .child(
                    widgets::mono(move || {
                        let value = current();
                        if value.is_empty() { l10n::translate("（无）") } else { value }
                    })
                    .text_size(px(SMALL))
                    .line_height(px(16.0))
                    .text_color(widgets::foreground())
                    .flex_1()
                    .truncate(),
                )
                .child(widgets::icon(widgets::ICON_CHEVRON_DOWN, 12.0).text_color(widgets::mute())),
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
            popup_list(&trigger, open.clone(), |card| card.w(px(280.0)).max_h(px(220.0)).overflow_hidden(), rows)
        }))
        .into_element()
}

/// 可输入也可下拉的框：单行等宽文本框 + 下拉按钮，列表只列包含当前文本的建议。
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
        .gap(px(6.0))
        .child(text_field_with(
            move || field_value(),
            placeholder,
            width - CONTROL - 6.0,
            || false,
            move |s: &str| field_change(s),
        ))
        .child(
            view()
                .size(px(CONTROL))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(widgets::RADIUS_CONTROL))
                .border_1()
                .border_color(move || theme().input)
                .bg(widgets::field_bg())
                .cursor(Cursor::Pointer)
                .hover(|s| s.border_color(theme().primary))
                .on_press(move || toggle.update(|o| *o = !*o))
                .child(widgets::icon(widgets::ICON_CHEVRON_DOWN, 12.0).text_color(widgets::mute())),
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
                .offset(px(4.0))
                .on_press_outside(move |_: &Point<Points>| outside.set(false))
                .child(
                    view()
                        .w(px(width))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(widgets::border())
                        .bg(move || theme().popover)
                        .shadow(widgets::soft_shadow())
                        .py(px(4.0))
                        .flex_col()
                        .child(if empty {
                            text(l10n::translate("（空）"))
                                .text_size(px(SMALL))
                                .line_height(px(16.0))
                                .text_color(widgets::mute())
                                .px(px(10.0))
                                .py(px(6.0))
                                .into_element()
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
