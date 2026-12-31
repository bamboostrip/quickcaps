//! 共享外观件：浮层小窗外壳、键帽、图标、搜索框，以及主题 token 的取值助手。
//!
//! 视觉语言：浅灰窗口底 + 白色圆角卡片（14px）+ 细边框，控件圆角 8px，正文用系统字体
//! （Segoe UI / Microsoft YaHei UI），等宽用 Cascadia Mono。所有颜色来自 theme.json 的 token，
//! 深浅两套由 NSH 的 AdaptiveColor 自动切换。
//!
//! NSH 的 view() 默认是纵向布局（flex_direction: column），所以横排控件必须显式
//! .flex_row()，固定高度里垂直居中要 .items_center()（横排）或 .justify_center()（纵排）。
//! 这里所有固定高度的控件都显式写清楚方向，文字也带显式行高，避免文字贴顶或基线漂移。
use nsh_base::theme;
use nsh_core::prelude::*;
// 本模块自己有个按名字取主题色的 color(name)，遮住了 prelude 的 color(AdaptiveColor) -> Hsla（按外观解析）：别名引进来
use nsh_core::prelude::color as resolve_color;

use crate::{locale, windows};

/// 卡片圆角。
pub const RADIUS_CARD: f32 = 14.0;
/// 控件圆角。
pub const RADIUS_CONTROL: f32 = 8.0;
/// 小件圆角。
pub const RADIUS_SMALL: f32 = 6.0;

macro_rules! icon_uri {
    ($body:literal) => {
        concat!(
            "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round'>",
            $body,
            "</svg>"
        )
    };
}

pub const ICON_X: &str = icon_uri!("<path d='M18 6 6 18M6 6l12 12'/>");
pub const ICON_CHECK: &str = icon_uri!("<path d='M20 6 9 17l-5-5'/>");
pub const ICON_CHEVRON_DOWN: &str = icon_uri!("<path d='m6 9 6 6 6-6'/>");
pub const ICON_CHEVRON_LEFT: &str = icon_uri!("<path d='m15 18-6-6 6-6'/>");
pub const ICON_CHEVRON_RIGHT: &str = icon_uri!("<path d='m9 18 6-6-6-6'/>");
pub const ICON_SEARCH: &str = icon_uri!("<circle cx='11' cy='11' r='7'/><path d='m21 21-4.3-4.3'/>");
pub const ICON_SLIDERS: &str = icon_uri!("<path d='M20 7h-9M14 17H4'/><circle cx='17' cy='17' r='3'/><circle cx='7' cy='7' r='3'/>");
pub const ICON_KEYBOARD: &str = icon_uri!("<rect width='20' height='16' x='2' y='4' rx='2'/><path d='M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10'/>");
pub const ICON_LAYERS: &str = icon_uri!("<path d='m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z'/><path d='m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65'/><path d='m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65'/>");
pub const ICON_SLIDERS_VERTICAL: &str = icon_uri!("<path d='M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M2 14h4M10 8h4M18 16h4'/>");
pub const ICON_GRID: &str = icon_uri!("<rect width='7' height='7' x='3' y='3' rx='1'/><rect width='7' height='7' x='14' y='3' rx='1'/><rect width='7' height='7' x='14' y='14' rx='1'/><rect width='7' height='7' x='3' y='14' rx='1'/>");
pub const ICON_INFO: &str = icon_uri!("<circle cx='12' cy='12' r='10'/><path d='M12 16v-4M12 8h.01'/>");

/// 一个线性图标（SVG，currentColor 跟随 .text_color()）。
pub fn icon(src: &'static str, size: f32) -> Svg {
    svg(src).size(px(size))
}

/// 卡片/浮层的轻阴影（固定色：深浅外观下都足够淡）。
pub fn soft_shadow() -> [BoxShadow; 1] {
    [BoxShadow {
        offset_x: px(0.0),
        offset_y: px(2.0),
        blur: px(10.0),
        spread: px(0.0),
        color: rgba(0x0000002E).into(),
        inset: false,
    }]
}

/// 等宽字体栈：Cascadia Mono → Consolas（主题的 font-mono，Windows 后端取第一个已安装的）。
pub fn mono_family() -> SharedString {
    theme()
        .font_mono
        .clone()
        .unwrap_or_else(|| "Consolas".into())
}

/// 主题里按名字取的色（自定义 token 如 text-mute），没有就退回前景色。闭包里读主题：换主题即重绘。
pub fn color(name: &'static str) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or_else(|| theme().foreground)
}

/// 主题里按名字取的色，取不到时用给定值（用于背景、轨道等）。
pub fn token(name: &'static str, fallback: fn() -> AdaptiveColor) -> impl Fn() -> AdaptiveColor {
    move || theme().color(name).unwrap_or_else(fallback)
}

/// 固定色（不随主题）：0xRRGGBB，深浅外观一样。
pub const fn fixed(hex: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(hex, hex)
}

/// 正文色。
pub fn foreground() -> impl Fn() -> AdaptiveColor {
    move || theme().foreground
}

/// 强调字色（标题、标签）。
pub fn strong() -> impl Fn() -> AdaptiveColor {
    color("text-strong")
}

/// 弱化字色。
pub fn mute() -> impl Fn() -> AdaptiveColor {
    color("text-mute")
}

/// 次级字色（说明文字）。
pub fn secondary() -> impl Fn() -> AdaptiveColor {
    move || theme().muted_foreground
}

/// 常规边框。
pub fn border() -> impl Fn() -> AdaptiveColor {
    move || theme().border
}

/// 浅分隔线。
pub fn border_light() -> impl Fn() -> AdaptiveColor {
    color("border-light")
}

/// 键帽 / 代码底色。
pub fn code_background() -> impl Fn() -> AdaptiveColor {
    color("code-background")
}

/// 侧栏底色。
pub fn sidebar_bg() -> impl Fn() -> AdaptiveColor {
    token("sidebar", || theme().background)
}

/// 侧栏选中项底色。
pub fn sidebar_active() -> impl Fn() -> AdaptiveColor {
    token("sidebar-active", || theme().muted)
}

/// 侧栏悬停底色。
pub fn sidebar_hover() -> impl Fn() -> AdaptiveColor {
    token("sidebar-hover", || theme().accent)
}

/// 输入框底色。
pub fn field_bg() -> impl Fn() -> AdaptiveColor {
    token("field", || theme().card)
}

/// 分段控件轨道底色。
pub fn segment_bg() -> impl Fn() -> AdaptiveColor {
    token("segment", || theme().muted)
}

/// 分段控件选中项底色。
pub fn segment_selected() -> impl Fn() -> AdaptiveColor {
    token("segment-selected", || theme().card)
}

/// 开关关闭时的轨道色。
pub fn switch_off() -> impl Fn() -> AdaptiveColor {
    token("switch-off", || theme().border)
}

/// 开关圆点色。
pub fn switch_knob() -> impl Fn() -> AdaptiveColor {
    token("switch-knob", || theme().primary_foreground)
}

/// 成功色。
pub fn success() -> impl Fn() -> AdaptiveColor {
    token("success", || theme().primary)
}

/// HUD 的文字阴影：HUD 直接画在透明窗口上，没阴影压不住底下的内容。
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

/// 浮层小窗外壳（铺满窗口）：圆角卡片 = 标题行 + 主体。
pub fn mini(
    title: impl IntoReactive<SharedString>,
    trailing: Option<AnyElement>,
    body: impl IntoElement,
) -> AnyElement {
    card().child(head(title, trailing)).child(body).into_element()
}

/// 浮层卡片本身：列向、圆角、细边框、卡片底色、轻阴影。
pub fn card() -> View {
    view()
        .flex_1()
        .flex_col()
        .rounded(px(RADIUS_CARD))
        .border_1()
        .border_color(border())
        .bg(move || theme().card.opacity(0.97))
        .shadow(soft_shadow())
        .text_color(foreground())
}

/// 标题行：标题 + 弹性空隙 + 可选尾部元素（标签 / 关闭按钮），底部浅分隔线。
pub fn head(title: impl IntoReactive<SharedString>, trailing: Option<AnyElement>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(11.0))
        // 自绘标题栏：拖动标题区移动窗口（带 on_press 的子控件仍优先响应点击）。
        .window_drag(true)
        .border_b_1()
        .border_color(border_light())
        .child(
            text(title)
                .text_size(px(13.5))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(strong()),
        )
        .child(view().flex_1())
        .children(trailing)
}

/// 可滚动的主体，内边距 12×16。
pub fn mini_body(content: impl IntoElement) -> AnyElement {
    scroll()
        .flex_1()
        .px(px(16.0))
        .py(px(12.0))
        .child(content)
        .into_element()
}

/// 等宽小标签：胶囊形、muted 底、次级字色。
pub fn mono_tag(content: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .h(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(9.0))
        .rounded(px(11.0))
        .bg(move || theme().muted)
        .text_color(secondary())
        .child(mono(content).text_size(px(11.0)).line_height(px(14.0)))
        .into_element()
}

/// 关闭按钮：26×26，按下执行自定义动作。
pub fn close_button_action(on_press: impl Fn() + 'static) -> AnyElement {
    view()
        .w(px(26.0))
        .h(px(26.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .hover(|s| s.bg(theme().accent))
        .cursor(Cursor::Pointer)
        .on_press(on_press)
        .child(icon(ICON_X, 13.0).text_color(secondary()))
        .into_element()
}

/// 关闭按钮：26×26，按下即隐藏窗口 window（不关闭，下次 show 还在）。
pub fn close_button(window: &'static str) -> AnyElement {
    close_button_action(move || {
        if let Err(e) = windows::apply_action(window, "hide") {
            log::warn!("隐藏窗口 {window} 失败: {e}");
        }
    })
}

/// 键帽：等宽、code 底色、1px 边框、圆角 6、至少 20 宽、文字居中。
pub fn kbd(key: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .min_w(px(20.0))
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(5.0))
        .py(px(2.0))
        .rounded(px(RADIUS_SMALL))
        .bg(code_background())
        .border_1()
        .border_color(border_light())
        .text_color(strong())
        .child(mono(key).text_size(px(11.0)).line_height(px(14.0)))
        .into_element()
}

/// 空状态提示：居中灰字，上下 2rem、左右 1rem。
pub fn empty_hint(content: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .w_full()
        .items_center()
        .justify_center()
        .py(px(28.0))
        .px(px(14.0))
        .child(
            text(content)
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(mute()),
        )
        .into_element()
}

/// 等宽文本。
pub fn mono(content: impl IntoReactive<SharedString>) -> Text {
    text(content).font_family(move || mono_family())
}

/// 品牌行：30×30 圆角主色方块 + 名称（600）+ 版本（弱化）。
pub fn brand_row(name: impl IntoReactive<SharedString>, version: impl IntoReactive<SharedString>) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            view()
                .size(px(30.0))
                .rounded(px(9.0))
                .bg(move || theme().primary)
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    text("快")
                        .text_size(px(15.0))
                        .line_height(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || theme().primary_foreground),
                ),
        )
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    text(name)
                        .text_size(px(15.0))
                        .line_height(px(19.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(strong()),
                )
                .child(
                    text(version)
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .text_color(mute()),
                ),
        )
        .into_element()
}

/// 列表行：横排、顶对齐、浅边框、圆角 12、卡片底色。可点的行由调用方加 .on_press(..)。
pub fn list_item() -> View {
    view()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .mb(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(border_light())
        .bg(move || theme().card)
        .hover(|s| s.border_color(theme().input))
}

/// 键位切分：空格 → 序列里的各段（chord），- → 段内的键；空串丢弃。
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

/// 两段序列之间的「+」。
fn chord_sep() -> AnyElement {
    text("+")
        .text_size(px(10.5))
        .line_height(px(14.0))
        .text_color(mute())
        .mx(px(1.0))
        .into_element()
}

/// 一条键位的键帽（split_chords 的切分，段间画 +）；不收缩、可换行、最宽 45%。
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

/// 命令面板的键帽：只按空格切成段，每段一整块键帽，段间没有 +。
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

/// chord_chips 的切分：只按空格分段，每段整块，空段丢弃。
pub fn chords(keys: &str) -> Vec<String> {
    keys.split(' ').filter(|c| !c.is_empty()).map(str::to_owned).collect()
}

/// 列表行右下角的来源说明 / 序号（一行，弱化、不换行）。
pub fn index_badge(content: impl IntoReactive<SharedString>) -> AnyElement {
    text(content)
        .text_size(px(10.5))
        .line_height(px(14.0))
        .text_color(mute())
        .number_of_lines(1)
        .into_element()
}

/// 列表行右下角的两行（来源说明 + 序号 / 最近），右对齐、不收缩。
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

/// 搜索框（高 34、圆角 10、细边框、左侧放大镜）。on_change 收到当前整段文本。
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

/// search_box 的受控版：文本跟着 value() 走（外部重置关键字时输入框同步清空）。
pub fn search_box_with(
    value: impl Fn() -> String + 'static,
    placeholder: impl Fn() -> String + 'static,
    auto_focus: bool,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    view()
        .w_full()
        .h(px(34.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().input)
        .bg(field_bg())
        .px(px(10.0))
        .child(icon(ICON_SEARCH, 14.0).text_color(secondary()))
        .child(
            nsh_base::input()
                .value(move || value())
                .placeholder(move || placeholder())
                .placeholder_color(move || resolve_color(secondary()()))
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(foreground())
                .caret_color(move || resolve_color(theme().foreground))
                .auto_focus(auto_focus)
                .on_change(on_change)
                .flex_1()
                .h(px(32.0)),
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

    #[test]
    fn icons_are_inline_svg_with_current_color() {
        for icon in [ICON_X, ICON_CHECK, ICON_CHEVRON_DOWN, ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT, ICON_SEARCH, ICON_SLIDERS, ICON_KEYBOARD, ICON_LAYERS, ICON_SLIDERS_VERTICAL, ICON_GRID, ICON_INFO] {
            assert!(icon.starts_with("data:image/svg+xml,<svg "), "{icon}");
            assert!(icon.contains("currentColor"), "{icon}");
            assert!(icon.ends_with("</svg>"), "{icon}");
        }
    }
}
