//! which-key 候选浮层：标题行「which-key」+ 等宽标签（`cx` + 已按的序列），主体是按下一下键分组的候选。
//!
//! 数据与旧版 `renderWhichKey` / `drawWk` 一致：打开时先拉 `/qxe/key-sequence/status`（候选非空才画），
//! 之后靠 EVT_KEY_SEQUENCE（`/qxf/key-sequence/progress`）事件；没拿到数据前显示「等待按键…」，
//! 拿到但候选为空显示「没有后续按键」。每个候选 = 键帽 `next` + 去重后的说明（` / ` 连接）+ 前缀组的 `›`。
//! 纯展示：旧版就没有点击处理，这里也不加。
//!
//! 接线：组件体里起一个任务（随窗口生命周期），在 NSH 引擎线程上 await IPC 广播，写全局信号 [`state`]；
//! 视图只读信号。窗口透明、BoxNone：卡片可点、空白穿透（见 `windows::mod.rs`）。
use nsh_core::prelude::*;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::{
    ipc::{self, Candidate},
    widgets,
    windows::preferences::l10n,
};

/// 浮层当前显示的状态（全局信号，引擎线程读写）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WkState {
    /// 已经按下的序列（不含 cx）。
    pub matched: Vec<String>,
    pub candidates: Vec<Candidate>,
    /// 收到过数据没有：没有之前显示「等待按键…」。
    pub loaded: bool,
}

/// 一个候选组：同一下一键 `next` 的说明合并成一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WkGroup {
    pub next: String,
    /// 去重、按首次出现排序的说明。
    pub labels: Vec<String>,
    /// 组里有前缀候选（按了还有下一层）。
    pub prefix: bool,
}

impl WkState {
    /// 标题行标签：`["cx", ...matched].join(" ")`。
    pub fn seq_text(&self) -> String {
        std::iter::once("cx")
            .chain(self.matched.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `/qxe/key-sequence/status` 的回复：候选非空才画（旧版 `r.candidates.length && drawWk(r)`）。
    pub fn apply_status(&mut self, data: &Value) {
        let seq = ipc::key_sequence(data);
        if seq.candidates.is_empty() {
            return;
        }
        self.matched = seq.matched;
        self.candidates = seq.candidates;
        self.loaded = true;
    }

    /// EVT_KEY_SEQUENCE 事件：整份替换（候选为空 → 「没有后续按键」）。
    pub fn apply_event(&mut self, data: &Value) {
        let seq = ipc::key_sequence(data);
        self.matched = seq.matched;
        self.candidates = seq.candidates;
        self.loaded = true;
    }
}

/// 按 `c.next`（空则 `·`）分组，保持首次出现的顺序；说明去重；组里有前缀候选就标 prefix。
pub fn group_candidates(cands: &[Candidate]) -> Vec<WkGroup> {
    let mut groups: Vec<WkGroup> = Vec::new();
    for c in cands {
        let next = if c.next.is_empty() { "·" } else { c.next.as_str() };
        let index = match groups.iter().position(|g| g.next == next) {
            Some(index) => index,
            None => {
                groups.push(WkGroup {
                    next: next.to_owned(),
                    labels: Vec::new(),
                    prefix: false,
                });
                groups.len() - 1
            }
        };
        let group = &mut groups[index];
        if !c.label.is_empty() && !group.labels.contains(&c.label) {
            group.labels.push(c.label.clone());
        }
        group.prefix |= c.is_prefix;
    }
    groups
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<WkState> {
    global::<WkState>()
}

/// 跟进引擎：先拉状态，再订阅 EVT_KEY_SEQUENCE 事件，写进 `state`。
async fn follow(state: Signal<WkState>) {
    // 测试 / 没起 IPC 线程时 handle 为空：只显示「等待按键…」
    let Some(handle) = ipc::handle() else {
        return;
    };
    // 先订阅再拉状态：避免两者之间到达的 key-sequence 事件被丢掉。
    let mut events = handle.subscribe();
    if let Ok(v) = handle
        .request(ck_core::ipc::routes::KEY_SEQUENCE_STATUS, Value::Null)
        .await
    {
        state.update(|s| s.apply_status(&v));
    }
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_KEY_SEQUENCE => {
                state.update(|s| s.apply_event(&v["data"]))
            }
            Ok(_) => {}
            // 慢了丢几条不要紧：下一条事件会整份替换状态
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `which-key` 窗口的内容。
#[component]
pub fn WhichKey() -> impl IntoElement {
    let state = state();
    spawn(follow(state));
    let tag = state;
    widgets::overlay_root(widgets::mini(
        "which-key",
        Some(widgets::mono_tag(move || tag.with(|s| s.seq_text()))),
        widgets::mini_body(candidate_list(state)),
    ))
}

/// 候选列表：随状态整块重画（数据量很小，重建最省事，也不用维护行键）。
fn candidate_list(state: Signal<WkState>) -> AnyElement {
    dynamic(move || {
        // 切换语言时候选说明要重画。
        crate::locale::signal().get();
        let s = state.get();
        if !s.loaded {
            return widgets::empty_hint(widgets::tr("等待按键…"));
        }
        let groups = group_candidates(&s.candidates);
        if groups.is_empty() {
            return widgets::empty_hint(widgets::tr("没有后续按键"));
        }
        let last = groups.len() - 1;
        view()
            .flex_col()
            .children(
                groups
                    .into_iter()
                    .enumerate()
                    .map(|(index, group)| item(group, index == last)),
            )
            .into_element()
    })
}

/// 一行候选（`.wk-item`）：键帽 + 说明（单行省略）+ 可选的 `›`；最后一行没有分隔线。
fn item(group: WkGroup, last: bool) -> AnyElement {
    let WkGroup {
        next,
        labels,
        prefix,
    } = group;
    // 引擎候选说明是中文源串，英文界面下按当前语言翻译。
    let labels: Vec<String> = labels.iter().map(|label| l10n::translate(label)).collect();
    let more = prefix.then(|| {
        widgets::icon(widgets::ICON_CHEVRON_RIGHT, 12.0)
            .text_color(widgets::mute())
            .into_element()
    });
    view()
        .flex_row()
        .items_center()
        .gap(px(8.4))
        .py(px(6.0))
        .px(px(2.8))
        .when(!last, |row| {
            row.border_b_1().border_color(widgets::border_light())
        })
        .child(widgets::kbd(move || next.clone()))
        .child(
            text(labels.join(" / "))
                .flex_1()
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(widgets::foreground())
                .truncate(),
        )
        .children(more)
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(next: &str, label: &str, is_prefix: bool) -> Candidate {
        Candidate {
            keys: format!("cx-m-{next}"),
            label: label.to_owned(),
            is_prefix,
            next: next.to_owned(),
        }
    }

    #[test]
    fn seq_text_prefixes_cx() {
        let state = WkState::default();
        assert_eq!(state.seq_text(), "cx");
        let state = WkState {
            matched: vec!["m".into(), "a".into()],
            ..Default::default()
        };
        assert_eq!(state.seq_text(), "cx m a");
    }

    #[test]
    fn groups_by_next_dedupes_labels_and_marks_prefixes() {
        let groups = group_candidates(&[
            candidate("a", "全选", false),
            candidate("a", "Select all", false),
            candidate("a", "全选", true),
            candidate("b", "加粗", false),
            candidate("", "", false),
            candidate("", "未知", false),
        ]);
        assert_eq!(groups.len(), 3, "按 next 分三组，保持首次出现顺序");
        assert_eq!(groups[0].next, "a");
        assert_eq!(groups[0].labels, vec!["全选".to_owned(), "Select all".to_owned()], "说明去重");
        assert!(groups[0].prefix, "组里有一个前缀候选就算前缀");
        assert_eq!(groups[1].labels, vec!["加粗".to_owned()]);
        assert!(!groups[1].prefix);
        assert_eq!(groups[2].next, "·", "没有 next 的归到 ·");
        assert_eq!(groups[2].labels, vec!["未知".to_owned()], "空说明不收");
        assert!(group_candidates(&[]).is_empty());
    }

    #[test]
    fn status_only_counts_with_candidates_events_always_do() {
        let mut state = WkState::default();
        state.apply_status(&serde_json::json!({ "matched": ["m"], "candidates": [] }));
        assert!(!state.loaded, "状态里没有候选就不画，继续显示等待");
        state.apply_status(&serde_json::json!({
            "matched": ["m"],
            "candidates": [{ "keys": "cx-m-a", "label": "全选", "is_prefix": false, "next": "a" }],
        }));
        assert!(state.loaded);
        assert_eq!(state.seq_text(), "cx m");
        assert_eq!(state.candidates.len(), 1);
        // hide_which_key 推的空序列：整份清空，但仍是「已拿到数据」
        state.apply_event(&serde_json::json!({ "matched": [], "candidates": [], "outcome": "Completed" }));
        assert!(state.loaded);
        assert!(state.candidates.is_empty());
        assert_eq!(state.seq_text(), "cx");
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<WkState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedWhichKey() -> impl IntoElement {
        let rx = INJECT.lock().take();
        spawn(async move {
            if let Some(mut rx) = rx {
                if let Some(injected) = rx.recv().await {
                    state().set(injected);
                }
            }
        });
        which_key()
    }

    /// 两个 headless 场景放在一个测试里：它们共用 INJECT，并行会互相吃掉对方的接收端。
    #[test]
    fn which_key_body_headless_waiting_then_injected_candidates() {
        // 1. 没有数据：显示「等待按键…」，不显示「没有后续按键」
        *INJECT.lock() = None;
        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_platform_windows::Root::of::<InjectedWhichKey>(),
        ))
        .expect("headless 启动");
        app.wait_for("等待按键…").expect("拿到数据前显示等待");
        assert!(app.shows("which-key"));
        assert!(!app.shows("没有后续按键"));
        drop(app);

        // 2. 注入一条序列：标签、分组、去重、前缀标记、· 兜底都画出来
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<WkState>();
        *INJECT.lock() = Some(rx);
        tx.send(WkState {
            matched: vec!["m".into()],
            candidates: vec![
                candidate("a", "全选", false),
                candidate("a", "Select all", false),
                candidate("b", "加粗", true),
                candidate("", "其它", false),
            ],
            loaded: true,
        })
        .expect("注入");
        drop(tx);
        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_platform_windows::Root::of::<InjectedWhichKey>(),
        ))
        .expect("headless 启动");
        app.wait_for("全选 / Select all").expect("候选说明出现");
        let texts = app.screen().texts().join(" | ");
        assert!(texts.contains("which-key"), "{texts}");
        assert!(texts.contains("cx m"), "标签 = cx + 已按的序列: {texts}");
        assert!(texts.contains("全选 / Select all"), "{texts}");
        assert!(texts.contains("加粗"), "{texts}");
        // 前缀组现在用 SVG 箭头图标，不再是字符。
        assert!(texts.contains("·"), "没有 next 的显示 ·: {texts}");
        assert!(!texts.contains("等待按键…"), "{texts}");

        // 3. 注入已加载但候选为空的序列（hide_which_key 之后的状态）：换成「没有后续按键」
        drop(app);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<WkState>();
        *INJECT.lock() = Some(rx);
        tx.send(WkState { loaded: true, ..Default::default() }).expect("注入");
        drop(tx);
        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_platform_windows::Root::of::<InjectedWhichKey>(),
        ))
        .expect("headless 启动");
        app.wait_for("没有后续按键").expect("空候选显示没有后续按键");
        assert!(app.shows("cx"), "序列标签回到 cx: {}", app.screen().texts().join(" | "));
        assert!(!app.shows("等待按键…"));
    }
}
