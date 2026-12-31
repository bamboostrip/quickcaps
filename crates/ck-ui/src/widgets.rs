//! 共享外观件：后续各阶段（速查表、剪贴板、命令面板……）复用的「小窗」外壳、键帽等。
//! 尺寸、配色都从旧版 `web/app.css` 搬过来（html 根字号 14px，所以 rem × 14 = px）：
//! - [`overlay_root`]：透明浮层的根视图（不铺底色、BoxNone），只有画了东西的卡片接收指针；
//! - [`mini`] / [`head`] / [`mini_body`]：旧版 `.mini` / `.mini-head` / `.mini-body`；
//! - [`mono_tag`] / [`close_button`]：标题行尾部的等宽标签（`.tag.is-light.mono`）与关闭按钮（`.mini-close`）；
//! - [`kbd`]：键帽；[`empty_hint`]：`.cx-empty` 空提示；[`mono`]：`.mono` 等宽文本；[`hud_shadow`]：HUD 的文字阴影；
//! - [`tr`]：随语言信号重绘的文案；`foreground` / `strong` / `mute` / `border_light` …：主题 token 的响应式取值。
//!
//! 都是普通函数（不是组件）：当元素直接用，颜色一律取 `theme()` 的 token。
//!
//! 旧版 CSS 变量 → theme.json token：`--text` = foreground，`--text-strong` / `--code` = text-strong，
//! `--text-mute` = text-mute，`--text-secondary` ≈ muted-foreground，`--background-2` = card，
//! `--border` = border，`--border-light` = border-light，`--code-background` = code-background。
use nsh_base::theme;
use nsh_core::prelude::*;
// 本模块自己有个按名字取主题色的 `color(name)`，遮住了 prelude 的 `color(AdaptiveColor) -> Hsla`（按外观解析）：别名引进来
use nsh_core::prelude::color as resolve_color;

use crate::{locale, windows};

/// 旧版 `.mono` 的字体栈：Source Code Pro（内嵌，启动时 [`crate::register_fonts`] 注册）→ Cascadia Mono → Consolas。
/// Windows 后端按逗号拆 `font_family` 的栈、用第一个装了的（`nsh-platform-windows/src/text.rs::family_names`），
/// 主题没设 `font-mono` 就用 Windows 自带的等宽 Consolas。
pub fn mono_family() -> SharedString {
    theme()
        .font_mono
        .clone()
        .unwrap_or_else(|| "Consolas".into())
}

/// 主题里按名字取的色（自定义 token 如 `text-mute`），没有就退回前景色。闭包里读主题：换主题即重绘。
pub fn color(name: &'static str) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or_else(|| theme().foreground)
}

/// 固定色（不随主题）：`0xRRGGBB`，深浅外观一样。
pub const fn fixed(hex: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(hex, hex)
}

/// 正文色（`--text`）。
pub fn foreground() -> impl Fn() -> AdaptiveColor {
    move || theme().foreground
}

/// 强调字色（`--text-strong` / `--code`）。
pub fn strong() -> impl Fn() -> AdaptiveColor {
    color("text-strong")
}

/// 弱化字色（`--text-mute`）。
pub fn mute() -> impl Fn() -> AdaptiveColor {
    color("text-mute")
}

/// 次级字色（`--text-secondary`）。
pub fn secondary() -> impl Fn() -> AdaptiveColor {
    move || theme().muted_foreground
}

/// 常规边框（`--border`）。
pub fn border() -> impl Fn() -> AdaptiveColor {
    move || theme().border
}

/// 浅分隔线（`--border-light`）。
pub fn border_light() -> impl Fn() -> AdaptiveColor {
    color("border-light")
}

/// 键帽底色（`--code-background`）。
pub fn code_background() -> impl Fn() -> AdaptiveColor {
    color("code-background")
}

/// HUD 的文字阴影（`0 1px 3px rgba(0,0,0,.8)`）：HUD 直接画在透明窗口上，没阴影压不住底下的内容。
pub fn hud_shadow() -> [TextShadow; 1] {
    [TextShadow {
        color: rgba(0x000000CC).into(),
        offset_x: px(0.0),
        offset_y: px(1.0),
        radius: px(3.0),
    }]
}

/// 透明浮层的根：不铺底色、自身不收指针（BoxNone），只有里面画了东西的视图可点；空白处穿透。
pub fn overlay_root(child: impl IntoElement) -> AnyElement {
    view()
        .flex_1()
        .pointer_events(PointerEvents::BoxNone)
        .child(child)
        .into_element()
}

/// 旧版 `.mini` 外壳（铺满窗口）：卡片 = 标题行 + 主体。卡片带 92% 不透明的卡片底色、圆角 10、1px 边框。
pub fn mini(
    title: impl IntoReactive<SharedString>,
    trailing: Option<AnyElement>,
    body: impl IntoElement,
) -> AnyElement {
    card().child(head(title, trailing)).child(body).into_element()
}

/// `.mini` 卡片本身：列向、圆角 10、1px 边框、半透明卡片底色、正文色。
pub fn card() -> View {
    view()
        .flex_1()
        .flex_col()
        .rounded(px(10.0))
        .border_1()
        .border_color(border())
        .bg(move || theme().card.opacity(0.92))
        .text_color(foreground())
}

/// `.mini-head`：标题（0.85rem，text-strong）+ 弹性空隙 + 可选尾部元素（标签 / 关闭按钮），底部 1px 分隔线。
pub fn head(title: impl IntoReactive<SharedString>, trailing: Option<AnyElement>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .px(px(11.2))
        .py(px(7.0))
        .border_b_1()
        .border_color(border_light())
        .child(text(title).text_size(px(11.9)).text_color(strong()))
        .child(view().flex_1())
        .children(trailing)
}

/// `.mini-body`：可滚动的主体，内边距 0.6rem 0.8rem。
pub fn mini_body(content: impl IntoElement) -> AnyElement {
    scroll()
        .flex_1()
        .px(px(11.2))
        .py(px(8.4))
        .child(content)
        .into_element()
}

/// 等宽小标签（`.tag.is-light.mono`）：2em 高、圆角 4、muted 底、灰字、0.75rem。
pub fn mono_tag(content: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .h(px(21.0))
        .items_center()
        .px(px(10.5))
        .rounded(px(4.0))
        .bg(move || theme().muted)
        .text_color(secondary())
        .child(mono(content).text_size(px(10.5)))
        .into_element()
}

/// 关闭按钮（`.mini-close`）：22×22，按下即隐藏窗口 `window`（不关闭，下次 show 还在）。
pub fn close_button(window: &'static str) -> AnyElement {
    view()
        .w(px(22.0))
        .h(px(22.0))
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(border_light())
        .text_color(secondary())
        .on_press(move || {
            if let Err(e) = windows::apply_action(window, "hide") {
                log::warn!("隐藏窗口 {window} 失败: {e}");
            }
        })
        .child(text("×").text_size(px(13.0)))
        .into_element()
}

/// 键帽（`kbd`）：等宽 0.78rem、code 底色、1px 边框、圆角 5、至少 1.6em 宽、文字居中。
pub fn kbd(key: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .min_w(px(17.5))
        .items_center()
        .justify_center()
        .px(px(4.9))
        .py(px(1.1))
        .rounded(px(5.0))
        .bg(code_background())
        .border_1()
        .border_color(border())
        .text_color(strong())
        .child(mono(key).text_size(px(10.9)))
        .into_element()
}

/// 空状态提示（`.cx-empty`）：居中灰字 0.85rem，上下 2rem、左右 1rem。
pub fn empty_hint(content: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .w_full()
        .items_center()
        .justify_center()
        .py(px(28.0))
        .px(px(14.0))
        .child(text(content).text_size(px(11.9)).text_color(mute()))
        .into_element()
}

/// 等宽文本（`.mono`）。
pub fn mono(content: impl IntoReactive<SharedString>) -> Text {
    text(content).font_family(move || mono_family())
}

/// `.cx-brand`：品牌行——28×28 圆角 8 的主色方块（旧版是 logo 图，这里画一个「快」）+ 名称（600、text-strong）
/// + 版本（0.72rem、text-mute）。
pub fn brand_row(name: impl IntoReactive<SharedString>, version: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(8.4))
        .child(
            view()
                .size(px(28.0))
                .rounded(px(8.0))
                .bg(move || theme().primary)
                .items_center()
                .justify_center()
                .child(
                    text("快")
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || theme().primary_foreground),
                ),
        )
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    text(name)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(15.4))
                        .text_color(strong()),
                )
                .child(text(version).text_size(px(10.1)).text_color(mute())),
        )
        .into_element()
}

/// `.cx-list-item`：列表行（顶对齐、1px 浅边框、圆角 8、卡片底色、下边距 0.45rem）。可点的行由调用方加
/// `.cursor(Cursor::Pointer)` 与 `.on_press(..)`；旧版 `.cs-row` 就是 `cursor: default`。
pub fn list_item() -> View {
    view()
        .flex_row()
        .items_start()
        .gap(px(8.4))
        .px(px(9.8))
        .py(px(7.7))
        .mb(px(6.3))
        .rounded(px(8.0))
        .border_1()
        .border_color(border_light())
        .bg(move || theme().card)
        .hover(|s| s.border_color(border()))
}

/// 旧版 `kbdChips` 的切分：空格 → 序列里的各段（chord），`-` → 段内的键；空串丢弃。
/// `"cx-shift-f1 ctrl-b"` → `[[cx, shift, f1], [ctrl, b]]`。
pub fn split_chords(keys: &str) -> Vec<Vec<String>> {
    keys.split(' ')
        .filter(|chord| !chord.is_empty())
        .map(|chord| {
            chord
                .split('-')
                .filter(|key| !key.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .collect()
}

/// `.cs-sep`：两段序列之间的「+」。
fn chord_sep() -> AnyElement {
    text("+")
        .text_size(px(9.8))
        .text_color(mute())
        .mx(px(1.4))
        .into_element()
}

/// `.cs-keys`：一条键位的键帽（[`split_chords`] 的切分，段间画 `+`）；不收缩、可换行、最宽 45%。
pub fn kbd_chips(keys: &str) -> AnyElement {
    let mut chips = Vec::new();
    for (index, chord) in split_chords(keys).into_iter().enumerate() {
        if index > 0 {
            chips.push(chord_sep());
        }
        chips.extend(chord.into_iter().map(|key| kbd(key).into_element()));
    }
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .max_w(nsh_core::geometry::relative(0.45))
        .children(chips)
        .into_element()
}

/// 命令面板的键帽（旧版 renderCommandPad）：只按空格切成段，每段**一整块**键帽（`cx-shift-f1` 不再拆键），
/// 段间没有 `+`。不收缩、可换行。
pub fn chord_chips(keys: &str) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .children(chords(keys).into_iter().map(|chord| kbd(chord).into_element()))
        .into_element()
}

/// [`chord_chips`] 的切分：只按空格分段，每段整块（`"cx-shift-f1 ctrl-b"` → `["cx-shift-f1", "ctrl-b"]`），空段丢弃。
pub fn chords(keys: &str) -> Vec<String> {
    keys.split(' ').filter(|c| !c.is_empty()).map(str::to_owned).collect()
}

/// `.cx-meta` 的一行：来源说明 / 序号（0.72rem、text-mute、不换行）。
pub fn index_badge(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(10.1))
        .text_color(mute())
        .number_of_lines(1)
        .into_element()
}

/// `.cx-meta`：列表行右下角的两行（来源说明 + 序号 / 「最近」），右对齐、不收缩。
pub fn meta_block(meta: impl IntoReactive<SharedString>, badge: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .flex_col()
        .items_end()
        .flex_shrink_0()
        .gap(px(2.0))
        .child(index_badge(meta))
        .child(index_badge(badge))
        .into_element()
}

/// 搜索框（`.input.is-small`）：高 28、圆角 6、1px 边框、code 底色；`auto_focus` 为真时出现即聚焦
/// （旧版 `q.focus()`）。`on_change` 收到的是当前整段文本。
pub fn search_box(
    placeholder: impl Fn() -> String + 'static,
    auto_focus: bool,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    let draft = signal(String::new());
    search_box_with(
        move || draft.get(),
        placeholder,
        auto_focus,
        move |s: &str| {
            draft.set(s.to_owned());
            on_change(s);
        },
    )
}

/// [`search_box`] 的受控版：文本跟着 `value()` 走（外部重置关键字时输入框同步清空），
/// 用户输入经 `on_change` 报给调用方落盘。外观同 `.input.is-small`。
pub fn search_box_with(
    value: impl Fn() -> String + 'static,
    placeholder: impl Fn() -> String + 'static,
    auto_focus: bool,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    view()
        .w_full()
        .h(px(28.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(border())
        .bg(code_background())
        .px(px(9.8))
        .child(
            nsh_base::input()
                .value(move || value())
                .placeholder(move || placeholder())
                .placeholder_color(move || resolve_color(mute()()))
                .text_size(px(11.5))
                .text_color(foreground())
                .caret_color(move || resolve_color(theme().foreground))
                .auto_focus(auto_focus)
                .on_change(on_change)
                .flex_1()
                .h(px(26.0)),
        )
        .into_element()
}

/// 随语言切换重绘的文案：先读一下语言信号（建立订阅），再按当前语言翻译源串。
pub fn tr(source: &'static str) -> impl Fn() -> String {
    move || {
        locale::signal().get();
        locale::tr(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_colors_ignore_appearance() {
        let white = fixed(0xffffff);
        assert_eq!(white.light.to_hex(), "#FFFFFF");
        assert_eq!(white.dark.to_hex(), "#FFFFFF");
        assert!((white.opacity(0.5).light.a - 0.5).abs() < 1e-6);
        assert!((white.opacity(0.5).dark.a - 0.5).abs() < 1e-6);
        assert_eq!(white.light.a, 1.0);
    }
}
