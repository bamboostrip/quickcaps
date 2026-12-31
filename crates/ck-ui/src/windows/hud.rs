//! HUD 浮层（透明、鼠标穿透、固定 320×72、不居中）：一行按键轨迹 + 按下一下键分列的候选菜单。
//! 和旧版 `renderHud` 一样直接画在透明窗口上：白字 + 阴影，没有卡片底色，空的时候什么都不画。
//!
//! 数据：`/qxe/key-sequence/status` 起步（另拉 `/qxe/layer-stack` 取当前层，旧版只靠事件），
//! EVT_KEY_SEQUENCE 合并 matched / candidates，EVT_LAYER_CHANGED 换层。接线方式同 which-key。
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::{
    ipc::{self, Candidate},
    widgets,
    windows::preferences::l10n,
};

/// HUD 当前状态（全局信号，引擎线程读写）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudState {
    pub matched: Vec<String>,
    pub candidates: Vec<Candidate>,
    /// 当前层名；`base` / 空时轨迹前缀显示 `cx`。
    pub layer: String,
}

/// 候选菜单的一列：同一个键的说明（最多 3 条）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudColumn {
    pub key: String,
    pub labels: Vec<String>,
}

impl HudState {
    /// 轨迹：前缀 = 层名（`base` / 空时为 `cx`），后接已按的键，空格连接。
    pub fn trail_text(&self) -> String {
        let prefix = if self.layer.is_empty() || self.layer == "base" {
            "cx"
        } else {
            self.layer.as_str()
        };
        std::iter::once(prefix)
            .chain(self.matched.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// 按 `next || keys || ·` 分列，说明 = `label || keys`，每列最多 3 条（旧版 `labels.slice(0, 3)`）。
    pub fn columns(&self) -> Vec<HudColumn> {
        let mut columns: Vec<HudColumn> = Vec::new();
        for c in &self.candidates {
            let key = [c.next.as_str(), c.keys.as_str()]
                .into_iter()
                .find(|k| !k.is_empty())
                .unwrap_or("·");
            let index = match columns.iter().position(|col| col.key == key) {
                Some(index) => index,
                None => {
                    columns.push(HudColumn {
                        key: key.to_owned(),
                        labels: Vec::new(),
                    });
                    columns.len() - 1
                }
            };
            let column = &mut columns[index];
            if column.labels.len() < 3 {
                column
                    .labels
                    .push(if c.label.is_empty() { c.keys.clone() } else { c.label.clone() });
            }
        }
        columns
    }

    /// EVT_KEY_SEQUENCE / 状态回复：合并（旧版 `{ ...state, ...data }`，候选整份替换）。
    pub fn merge(&mut self, data: &Value) {
        let seq = ipc::key_sequence(data);
        self.matched = seq.matched;
        self.candidates = seq.candidates;
    }
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<HudState> {
    global::<HudState>()
}

/// 跟进引擎：拉当前层与序列状态，再订阅 EVT_KEY_SEQUENCE / EVT_LAYER_CHANGED。
async fn follow(state: Signal<HudState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    // 先订阅再拉初始状态：避免两个请求期间到达的事件被丢掉。
    let mut events = handle.subscribe();
    if let Ok(v) = handle
        .request(ck_core::ipc::routes::LAYER_STACK, Value::Null)
        .await
    {
        if let Some(current) = v["current"].as_str() {
            let layer = current.to_owned();
            state.update(|s| s.layer = layer);
        }
    }
    if let Ok(v) = handle
        .request(ck_core::ipc::routes::KEY_SEQUENCE_STATUS, Value::Null)
        .await
    {
        state.update(|s| s.merge(&v));
    }
    loop {
        match events.recv().await {
            Ok(v) => match v["path"].as_str().unwrap_or("") {
                ck_core::ipc::routes::EVT_KEY_SEQUENCE => {
                    state.update(|s| s.merge(&v["data"]));
                }
                ck_core::ipc::routes::EVT_LAYER_CHANGED => {
                    let layer = v["data"]["layer"].as_str().unwrap_or("base").to_owned();
                    state.update(|s| s.layer = layer);
                }
                _ => {}
            },
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// `hud` 窗口的内容。
#[component]
pub fn Hud() -> impl IntoElement {
    let state = state();
    spawn(follow(state));
    let trail = state;
    let menu = state;
    widgets::overlay_root(
        view()
            .flex_1()
            .flex_row()
            .items_start()
            .gap(px(8.4))
            .px(px(7.0))
            .py(px(4.9))
            .text_color(widgets::fixed(0xffffff))
            .text_shadow(widgets::hud_shadow())
            // 轨迹：600 0.82rem/1.3 等宽
            .child(
                widgets::mono(move || trail.with(|s| s.trail_text()))
                    .text_size(px(11.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_shadow(widgets::hud_shadow()),
            )
            .child(
                view()
                    .flex_row()
                    .gap(px(7.7))
                    .child(each(
                        move || menu.with(|s| s.columns()),
                        |column: &HudColumn| column.key.clone(),
                        |column, _| hud_column(column),
                    )),
            ),
    )
}

/// 一列（`.hud__col`）：键位段（主色底、700 0.78rem 等宽）+ 最多 3 条说明（0.72rem，90% 白）。
fn hud_column(column: ReadSignal<HudColumn>) -> AnyElement {
    let key = column;
    let labels = column;
    view()
        .flex_col()
        .gap(px(1.4))
        .child(
            view()
                .rounded(px(6.0))
                .px(px(5.0))
                .py(px(2.0))
                .bg(move || theme().primary.opacity(0.88))
                .child(
                    widgets::mono(move || key.with(|c| c.key.clone()))
                        .text_size(px(10.9))
                        .line_height(px(13.1))
                        .font_weight(FontWeight::BOLD)
                        .text_shadow(widgets::hud_shadow()),
                ),
        )
        .child(each(
            move || labels.with(|c| c.labels.clone()),
            |label: &String| label.clone(),
            |label, _| {
                text(move || {
                    crate::locale::signal().get();
                    l10n::translate(&label.get())
                })
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(widgets::fixed(0xffffff).opacity(0.9))
                .text_shadow(widgets::hud_shadow())
            },
        ))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(next: &str, keys: &str, label: &str) -> Candidate {
        Candidate {
            keys: keys.to_owned(),
            label: label.to_owned(),
            is_prefix: false,
            next: next.to_owned(),
        }
    }

    #[test]
    fn trail_uses_layer_name_unless_base() {
        let mut state = HudState::default();
        assert_eq!(state.trail_text(), "cx");
        state.layer = "base".into();
        state.matched = vec!["m".into(), "a".into()];
        assert_eq!(state.trail_text(), "cx m a");
        state.layer = "nav".into();
        assert_eq!(state.trail_text(), "nav m a");
        state.layer = String::new();
        assert_eq!(state.trail_text(), "cx m a");
    }

    #[test]
    fn columns_group_by_next_then_keys_cap_at_three() {
        let state = HudState {
            candidates: vec![
                candidate("a", "cx-a", "全选"),
                candidate("a", "cx-a-2", "另存"),
                candidate("a", "cx-a-3", "第三"),
                candidate("a", "cx-a-4", "第四（截掉）"),
                candidate("", "cx-b", ""),
                candidate("", "", "无键"),
            ],
            ..Default::default()
        };
        let columns = state.columns();
        assert_eq!(columns.len(), 3);
        assert_eq!(columns[0].key, "a");
        assert_eq!(columns[0].labels, vec!["全选", "另存", "第三"], "每列最多 3 条");
        assert_eq!(columns[1].key, "cx-b", "next 空就用 keys");
        assert_eq!(columns[1].labels, vec!["cx-b"], "label 空就用 keys");
        assert_eq!(columns[2].key, "·");
        assert_eq!(columns[2].labels, vec!["无键"]);
        assert!(HudState::default().columns().is_empty());
    }

    #[test]
    fn merge_replaces_sequence_and_keeps_layer() {
        let mut state = HudState {
            layer: "nav".into(),
            ..Default::default()
        };
        state.merge(&serde_json::json!({
            "matched": ["m"],
            "candidates": [{ "keys": "cx-m-a", "label": "全选", "is_prefix": false, "next": "a" }],
        }));
        assert_eq!(state.layer, "nav", "序列事件不碰层");
        assert_eq!(state.trail_text(), "nav m");
        assert_eq!(state.columns().len(), 1);
        state.merge(&serde_json::json!({ "matched": [], "candidates": [] }));
        assert!(state.columns().is_empty(), "空候选 = 什么都不画");
        assert_eq!(state.trail_text(), "nav");
    }
}
