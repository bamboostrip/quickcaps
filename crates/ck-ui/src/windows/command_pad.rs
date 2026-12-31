//! 命令面板窗口（`command-pad`，Popup 680×520）：旧版 `renderCommandPad` 的移植。
//!
//! 小窗外壳（标题「命令面板」+ 关闭按钮）+ 搜索框（出现即聚焦）+ 候选列表：`/qxe/commands` 的条目按关键字过滤
//! （keys / 层名大小写不敏感，动作说明 `describeAction` 按旧版**大小写敏感**的 `includes`），每行 = 键帽（按空格切段，
//! 每段一整块，见 [`widgets::chord_chips`]）+ 动作说明 + 层名；没有匹配显示「没有匹配的命令」。
//!
//! 键盘同旧版：↑ / ↓ 移动选中（到头停住，不循环），Enter 执行，Escape 收起；点一行即执行。
//! 搜索框是原生 `Input`：Windows 上它把方向键 / Enter / Escape 留在自己手里（不上报 `on_key_press`，也不冒泡给
//! 祖先的 `on_key_down`），所以这四个键走应用键位表 [`on_key_with`] + [`When::Always`]（输入框聚焦时也触发，
//! 且早于输入框处理：光标不动、也不会触发窗口的 Escape 关闭）。
//!
//! 执行 = **先收起面板再** `/qxe/action/run {layer, keys}`。旧版是先 `pad_fire` 再 hide（期间还原前窗焦点）；
//! 这里反过来：面板先走，焦点落回原来的应用，动作执行时目标窗口已经在前台（`send_keys` 不会打进面板自己）。
//! 前窗簿记（旧版 `pad_capture_prev_app` / `pad_restore_prev_app`）：面板打开前一刻记下本进程里持焦点的那个窗口，
//! 关闭按钮 / Escape 收起时若它还开着就 `focus()` 回去（尽力而为；没有就交给系统，Windows 会激活下一个窗口）。
//! 执行命令时**不**还原前窗，否则 `send_keys` 会打进 QuickCaps 自己的窗口。
//!
//! 纯逻辑（过滤 / 选中移动 / 请求体）不依赖 NSH，可以单测。
use std::cell::RefCell;

use nsh_base::theme;
use nsh_core::{keymap::When, prelude::*};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{
    ipc,
    widgets,
    windows::{
        cheat_sheet::{self, CommandItem, is_show_event_for},
        preferences::{keymap, l10n, settings},
    },
};

/// 面板当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PadState {
    /// 拉过一次（成功或失败）。
    pub loaded: bool,
    pub items: Vec<CommandItem>,
    /// 最近一次拉取的失败原因（横幅原样显示）。
    pub error: Option<String>,
    /// 搜索框里的关键字（原样，不 trim）。
    pub keyword: String,
    /// 选中行在过滤结果里的下标。
    pub selected: usize,
}

/// 选中项移动方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<PadState> {
    global::<PadState>()
}

/// 旧版 `filtered(kw)`：空关键字全匹配；keys / 层名小写包含；动作说明 `tr(describeAction(..))` 原样（大小写敏感）包含。
pub fn filter(items: &[CommandItem], keyword: &str) -> Vec<CommandItem> {
    if keyword.is_empty() {
        return items.to_vec();
    }
    let lower = keyword.to_lowercase();
    items
        .iter()
        .filter(|item| {
            item.keys.to_lowercase().contains(&lower)
                || l10n::translate(&keymap::describe_action(&item.action)).contains(keyword)
                || item.layer.to_lowercase().contains(&lower)
        })
        .cloned()
        .collect()
}

/// 选中下标夹到 `0..len-1`（旧版 draw 里的 `sel = Math.min(sel, Math.max(items.length - 1, 0))`）。
pub fn clamp_selection(selected: usize, len: usize) -> usize {
    selected.min(len.saturating_sub(1))
}

/// ↑ / ↓ 之后的新下标（旧版：到头停住，不循环）。
pub fn move_selection(selected: usize, len: usize, step: Step) -> usize {
    match step {
        Step::Down => if len == 0 { 0 } else { (selected + 1).min(len - 1) },
        Step::Up => if len == 0 { 0 } else { selected.min(len - 1).saturating_sub(1) },
    }
}

/// `/qxe/action/run` 的请求体（旧版 `pad_fire`）。
pub fn run_payload(item: &CommandItem) -> Value {
    json!({ "layer": item.layer, "keys": item.keys })
}

/// 清掉关键字与选中项（旧版每次打开都重渲染，所以总是干净的）。
pub fn reset(state: Signal<PadState>) {
    if state.with_untracked(|s| !s.keyword.is_empty() || s.selected != 0) {
        state.update(|s| {
            s.keyword = String::new();
            s.selected = 0;
        });
    }
}

/// 拉一次 `/qxe/commands` 写进状态（保留当前关键字）。
pub async fn fetch(state: Signal<PadState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    match handle.request(ck_core::ipc::routes::COMMANDS, Value::Null).await {
        Ok(reply) => {
            let items = cheat_sheet::parse_items(&reply);
            // 反复 show（比如快速连按快捷键）时列表多半没变：不写信号就不触发整窗重建。
            let unchanged = state.with_untracked(|s| s.loaded && s.error.is_none() && s.items == items);
            if unchanged {
                log::debug!("命令面板: {} 条命令（无变化）", items.len());
            } else {
                log::info!("命令面板: {} 条命令", items.len());
                state.update(|s| {
                    s.items = items;
                    s.loaded = true;
                    s.error = None;
                    // 配置重载后列表可能变短，选中项要夹回范围内，否则回车无反应、高亮也消失。
                    s.selected = clamp_selection(s.selected, filter(&s.items, &s.keyword).len());
                });
            }
        }
        Err(e) => {
            log::warn!("读取命令列表失败: {e}");
            state.update(|s| {
                s.loaded = true;
                s.error = Some(e);
            })
        }
    }
}

// ────────────── 前窗簿记 ──────────────

thread_local! {
    /// 打开面板前持焦点的 QuickCaps 窗口（旧版 `PAD_PREV_WINDOW`）。
    static PREV_WINDOW: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 记下本进程里此刻持焦点的窗口（`self_name` 是面板自己，不算）。旧版 `pad_capture_prev_app` 同样只在
/// QuickCaps 自己的窗口里找。必须在面板抢到焦点**之前**调用：窗口内容在建窗时构建，正好早于激活。
pub fn capture_prev(self_name: &str) -> Option<String> {
    let found = super::open_names()
        .into_iter()
        .filter(|name| name != self_name)
        .find(|name| super::opened(name).and_then(|w| w.state()).is_some_and(|s| s.focused));
    PREV_WINDOW.with(|p| *p.borrow_mut() = found.clone());
    found
}

/// 把焦点还给之前记下的窗口（旧版 `pad_restore_prev_app`）：窗口还开着才还；返回是否还了。
pub fn restore_prev() -> bool {
    let Some(name) = PREV_WINDOW.with(|p| p.borrow_mut().take()) else {
        return false;
    };
    // 只还给仍然可见的窗口：被互斥面板顶掉后隐藏的窗口不能又被 focus 回来。
    match super::opened(&name) {
        Some(window) if super::is_visible(&name) => {
            window.focus();
            log::info!("命令面板关闭，焦点还给 {name}");
            true
        }
        _ => false,
    }
}

/// 丢掉记下的前窗（被别的面板顶掉时用，不还原焦点）。
pub fn forget_prev() {
    PREV_WINDOW.with(|p| *p.borrow_mut() = None);
}

/// 收起面板（关闭按钮 / Escape）：先还原前窗，再隐藏，顺手清空关键字与选中项。
pub fn hide_pad() {
    restore_prev();
    forget_prev();
    hide_and_reset();
}

fn hide_and_reset() {
    if let Err(e) = super::apply_action("command-pad", "hide") {
        log::warn!("隐藏命令面板失败: {e}");
    }
    reset(state());
}

/// 执行选中命令：先收起面板（不还原前窗），再让引擎跑这条键位的动作。
pub fn run(item: CommandItem) {
    PREV_WINDOW.with(|p| *p.borrow_mut() = None);
    hide_and_reset();
    log::info!("命令面板执行: {} → {}", item.keys, keymap::describe_action(&item.action));
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        if let Err(e) = handle.request(ck_core::ipc::routes::RUN_ACTION, run_payload(&item)).await {
            log::warn!("执行命令失败: {e}");
            settings::toast_raw(&e);
        }
    });
}

/// 执行当前选中行（Enter）。
pub fn run_selected(state: Signal<PadState>) {
    let s = state.get();
    let items = filter(&s.items, &s.keyword);
    if let Some(item) = items.get(s.selected).cloned() {
        run(item);
    }
}

/// 键位表：↑ / ↓ / Enter / Escape（见模块说明）。
fn bind_keys(state: Signal<PadState>) {
    let keys = KeyOptions { when: When::Always, ..KeyOptions::default() };
    let down = state.clone();
    on_key_with("down", keys, move |_: &str| {
        down.update(|s| s.selected = move_selection(s.selected, filter(&s.items, &s.keyword).len(), Step::Down))
    });
    let up = state.clone();
    on_key_with("up", keys, move |_: &str| {
        up.update(|s| s.selected = move_selection(s.selected, filter(&s.items, &s.keyword).len(), Step::Up))
    });
    let enter = state.clone();
    on_key_with("enter", keys, move |_: &str| run_selected(enter.clone()));
    on_key_with("escape", keys, move |_: &str| hide_pad());
}

/// 跟进引擎：拉一次 → 订阅事件（配置重载重拉；引擎再次 show 本窗口时重拉并清空上次的关键字）。
async fn follow(state: Signal<PadState>) {
    let Some(handle) = ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的 show / 重载事件被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CONFIG_RELOADED => fetch(state.clone()).await,
            // 隐藏 ≠ 关闭：窗口内容不会重建，这里把上次的关键字清掉
            Ok(v) if is_show_event_for(&v, "command-pad") => {
                reset(state.clone());
                fetch(state.clone()).await;
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `command-pad` 窗口的内容。
#[component]
pub fn CommandPad() -> impl IntoElement {
    let state = state();
    // 前窗簿记在 windows::apply_action 显示/聚焦面板之前做（组件体只在首次建窗时跑一次，
    // 窗口隐藏后再显示不会重建，放在这里第二次打开就拿不到前窗了）。
    bind_keys(state.clone());
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 搜索框 + 候选列表（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<PadState>) -> AnyElement {
    let keyword_state = state.clone();
    let search = widgets::search_box_with(
        move || keyword_state.with(|s| s.keyword.clone()),
        l10n::tr("搜索键位 / 动作…"),
        true,
        move |text: &str| {
            keyword_state.update(|s| {
                s.keyword = text.to_owned();
                s.selected = clamp_selection(s.selected, filter(&s.items, text).len());
            })
        },
    );
    widgets::mini(
        l10n::tr("命令面板"),
        // 关闭按钮与 Escape 走同一条路径：还原前窗焦点、清空关键字与选中项。
        Some(widgets::close_button_action(hide_pad)),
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

/// 候选列表：随状态整块重画（数据量小，重建最省事）。
fn list(state: Signal<PadState>) -> AnyElement {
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
            .child(placeholder("没有匹配的命令"))
            .into_element();
    }
    let items = filter(&s.items, &s.keyword);
    if items.is_empty() {
        return placeholder("没有匹配的命令");
    }
    view()
        .flex_col()
        .children(items.iter().enumerate().map(|(index, item)| row(index == s.selected, item)))
        .into_element()
}

/// 一行（`.cx-list-item`，可点）：键帽 + 动作说明（最多 3 行）+ 层名；选中行边框变主色（`.is-selected`）。
fn row(selected: bool, item: &CommandItem) -> AnyElement {
    let pressed = item.clone();
    widgets::list_item()
        .cursor(Cursor::Pointer)
        .map(|v| if selected { v.border_color(move || theme().primary) } else { v })
        .on_press(move || run(pressed.clone()))
        .child(widgets::chord_chips(&item.keys))
        .child(
            text(keymap::describe_action(&item.action))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(widgets::foreground())
                .number_of_lines(3),
        )
        .child(widgets::index_badge(item.layer.clone()))
        .into_element()
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(layer: &str, keys: &str, action: &str) -> CommandItem {
        CommandItem { layer: layer.to_owned(), keys: keys.to_owned(), label: String::new(), action: json!(action) }
    }

    fn items() -> Vec<CommandItem> {
        vec![
            item("QuickCaps 1.0 (Windows)", "cx-.", "shift-ctrl-right"),
            item("QuickCaps 1.0 (Windows)", "cx-0", "activate_window"),
            item("", "cx-m-a ctrl-b", "ctrl-a"),
            item("nav", "cx-j", "layer_pop"),
        ]
    }

    #[test]
    fn filter_follows_legacy_case_rules() {
        let all = items();
        assert_eq!(filter(&all, "").len(), 4, "空关键字全匹配");
        // keys / 层名大小写不敏感
        assert_eq!(filter(&all, "CX-M-A").len(), 1);
        assert_eq!(filter(&all, "windows").len(), 2, "层名");
        // 动作说明：tr(describeAction) 原样（大小写敏感）
        assert_eq!(filter(&all, "shift-ctrl-right").len(), 1, "说明里的动态键名");
        assert_eq!(filter(&all, "SHIFT-CTRL-RIGHT").len(), 0, "说明匹配大小写敏感（旧版如此）");
        assert_eq!(filter(&all, "激活窗口").len(), 1);
        assert_eq!(filter(&all, "退出当前层").len(), 1);
        // 旧版不 trim：单个空格匹配带空格的键序列，也匹配层名里带空格的（QuickCaps 1.0 (Windows)）
        assert_eq!(filter(&all, " ").len(), 3);
        assert!(filter(&all, "zzz").is_empty());
    }

    #[test]
    fn selection_clamps_at_the_ends_without_wrapping() {
        assert_eq!(move_selection(0, 3, Step::Up), 0, "到顶停住");
        assert_eq!(move_selection(2, 3, Step::Down), 2, "到底停住");
        assert_eq!(move_selection(1, 3, Step::Down), 2);
        assert_eq!(move_selection(1, 3, Step::Up), 0);
        assert_eq!(move_selection(5, 0, Step::Down), 0, "没有候选时停在 0");
        assert_eq!(move_selection(5, 2, Step::Up), 0, "越界选中先夹回末尾再上移");
        assert_eq!(move_selection(4, 2, Step::Up), 0, "越界选中上移不跳过末尾项");
        assert_eq!(move_selection(4, 0, Step::Up), 0, "没有候选时停在 0");
        // 过滤后变短：选中下标夹回去
        assert_eq!(clamp_selection(3, 2), 1);
        assert_eq!(clamp_selection(0, 0), 0);
    }

    #[test]
    fn run_payload_matches_pad_fire() {
        assert_eq!(
            run_payload(&item("base", "cx-a", "noop")),
            json!({ "layer": "base", "keys": "cx-a" })
        );
    }

    #[test]
    fn chord_chips_keep_whole_chords() {
        assert_eq!(widgets::chords("cx-shift-f1 ctrl-b"), vec!["cx-shift-f1".to_owned(), "ctrl-b".to_owned()], "每段整块，不拆键");
        assert_eq!(widgets::chords("  a  "), vec!["a".to_owned()], "空段丢弃");
        assert!(widgets::chords("").is_empty());
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<PadState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedPad() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: PadState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PadState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedPad>());
        config.viewport = size(px(680.0), px(520.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    #[test]
    fn palette_renders_rows_selection_filter_and_empty_state_headless() {
        let mut app = mount(PadState { loaded: true, items: items(), selected: 1, ..Default::default() });
        app.wait_for("命令面板").expect("标题");
        let texts = app.screen().texts().join(" | ");
        // 键帽按空格切段、每段整块（cx-m-a 不拆成 cx / m / a）
        for expected in ["cx-.", "发送按键 shift-ctrl-right", "激活窗口", "cx-0", "cx-m-a", "ctrl-b", "发送按键 ctrl-a", "cx-j", "退出当前层", "nav"] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        assert!(!app.screen().texts().iter().any(|t| *t == "shift"), "键帽不拆键: {texts}");
        assert!(app.screen().matches("text:搜索键位 / 动作…").expect("selector"), "搜索框占位符: {texts}");
        drop(app);

        // 关键字过滤 + 没有匹配
        let mut app = mount(PadState { loaded: true, items: items(), keyword: "cx-m".into(), ..Default::default() });
        app.wait_for("发送按键 ctrl-a").expect("过滤后的行");
        let texts = app.screen().texts().join(" | ");
        assert!(!texts.contains("激活窗口"), "不匹配的行不显示: {texts}");
        drop(app);
        let mut app = mount(PadState { loaded: true, items: items(), keyword: "zzz".into(), ..Default::default() });
        app.wait_for("没有匹配的命令").expect("无匹配");
        drop(app);

        let mut app = mount(PadState::default());
        app.wait_for("加载中…").expect("加载中");
    }
}
