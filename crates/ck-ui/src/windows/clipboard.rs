//! 剪贴板历史窗口：旧版 `renderClipboard` / `drawClip` 的移植。
//!
//! 小窗外壳（标题「剪贴板历史」+ 右上角「清空」浅色按钮 + 关闭按钮）+ 列表：`/qxe/clipboard/list {limit: 80}`，
//! 每条 = 内容 + 右下角两行（来源说明 + 序号：第一条「最近」，其余 `#<id>`）。图片条目显示引擎给的 PNG 缩略图
//! （`thumb_b64` → `data:image/png;base64,..`，最高 110、圆角 6；没有缩略图显示「（图片）」），文字条目显示文字
//! （最多约 3 行）。点一条：先把本窗口藏起来（焦点回到原来的应用），再 `/qxe/clipboard/paste {id}`——顺序同旧版，
//! 引擎那边等焦点稳定后做「临时粘贴 → 还原剪贴板」事务。「清空」不弹确认（旧版如此）：`/qxe/clipboard/clear` 后重拉。
//!
//! 刷新：打开时拉一次；`/qxf/clipboard/updated` 事件、引擎再次 show 本窗口时重拉。没记录显示「还没有历史记录 /
//! 复制一段文字或一张图片试试」。接线方式同 which-key。
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{
    ipc,
    widgets,
    windows::{
        cheat_sheet::is_show_event_for,
        preferences::{l10n, settings::{self, ButtonKind}},
    },
};

/// 列表上限（旧版 `{ limit: 80 }`）。
pub const LIMIT: u64 = 80;
/// 文字条目最多显示的字符数（引擎的摘要本身有上限，这里再兜一道，免得超长文本拖慢排版）。
pub const PREVIEW_MAX: usize = 400;

/// `/qxe/clipboard/list` 的一条：`{id, kind, content, meta, created_at, thumb_b64}`。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ClipItem {
    pub id: i64,
    /// `text` / `image` / `files`……
    pub kind: String,
    pub content: String,
    /// 来源说明（可为空）。
    pub meta: String,
    /// PNG 缩略图的 base64（引擎只给前 24 条里的图片）。
    pub thumb_b64: Option<String>,
}

impl ClipItem {
    /// 旧版只特判 `kind === "image"`，其它（含 files）都按文字显示。
    pub fn is_image(&self) -> bool {
        self.kind == "image"
    }

    /// 缩略图的 data URL；不是图片或引擎没给缩略图为 None。
    pub fn thumb(&self) -> Option<String> {
        if self.is_image() {
            self.thumb_b64.as_deref().filter(|b| !b.is_empty()).map(data_url)
        } else {
            None
        }
    }

    /// 显示用的文字：超过 [`PREVIEW_MAX`] 个字符截断加「…」（按字符数切，不切坏中文）。
    pub fn preview(&self) -> String {
        if self.content.chars().count() <= PREVIEW_MAX {
            return self.content.clone();
        }
        let mut out: String = self.content.chars().take(PREVIEW_MAX).collect();
        out.push('…');
        out
    }
}

/// `thumb_b64` → `<img src>`。
pub fn data_url(b64: &str) -> String {
    format!("data:image/png;base64,{b64}")
}

/// 解析 `/qxe/clipboard/list` 的回复：`items[]` 里不是对象的跳过，缺的字段按空 / 0。
pub fn parse_items(reply: &Value) -> Vec<ClipItem> {
    reply["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|it| it.is_object())
                .map(|it| ClipItem {
                    id: it["id"].as_i64().unwrap_or(0),
                    kind: it["kind"].as_str().unwrap_or_default().to_owned(),
                    content: it["content"].as_str().unwrap_or_default().to_owned(),
                    meta: it["meta"].as_str().unwrap_or_default().to_owned(),
                    thumb_b64: it["thumb_b64"].as_str().map(str::to_owned),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 列表请求体。
pub fn list_payload() -> Value {
    json!({ "limit": LIMIT })
}

/// 粘贴请求体。
pub fn paste_payload(id: i64) -> Value {
    json!({ "id": id })
}

/// 右下角的序号：第一条「最近」，其余 `#<id>`（旧版 `i === 0 ? "最近" : "#" + it.id`）。
pub fn badge(index: usize, item: &ClipItem) -> String {
    if index == 0 {
        l10n::translate("最近")
    } else {
        format!("#{}", item.id)
    }
}

/// 剪贴板窗口当前状态（全局信号，引擎线程读写）。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ClipState {
    /// 拉过一次（成功或失败）。
    pub loaded: bool,
    pub items: Vec<ClipItem>,
    /// 最近一次拉取的失败原因（横幅原样显示）。
    pub error: Option<String>,
}

/// 全局状态信号（引擎线程）。
pub fn state() -> Signal<ClipState> {
    global::<ClipState>()
}

/// 拉一次列表写进状态。
pub async fn fetch(state: Signal<ClipState>) {
    let Some(handle) = ipc::handle() else {
        return;
    };
    match handle
        .request(ck_core::ipc::routes::CLIPBOARD_LIST, list_payload())
        .await
    {
        Ok(reply) => {
            let items = parse_items(&reply);
            // 反复 show（快速连按快捷键）时列表多半没变：不写信号就不触发整窗重建。
            let unchanged = state.with_untracked(|s| s.loaded && s.error.is_none() && s.items == items);
            if unchanged {
                log::debug!("剪贴板历史: {} 条（无变化）", items.len());
            } else {
                // 只记数量和类型，不记内容（剪贴板是用户隐私）
                let images = items.iter().filter(|it| it.is_image()).count();
                let thumbs = items.iter().filter(|it| it.thumb().is_some()).count();
                log::info!("剪贴板历史: {} 条（图片 {images}，缩略图 {thumbs}）", items.len());
                state.update(|s| {
                    s.items = items;
                    s.loaded = true;
                    s.error = None;
                })
            }
        }
        Err(e) => {
            log::warn!("读取剪贴板历史失败: {e}");
            state.update(|s| {
                s.loaded = true;
                s.error = Some(e);
            });
        }
    }
}

/// 跟进引擎：拉一次 → 订阅事件（`/qxf/clipboard/updated`、再次 show 时重拉）。
async fn follow(state: Signal<ClipState>) {
    let Some(handle) = ipc::handle() else {
        fetch(state).await;
        return;
    };
    // 先订阅再拉取，避免拉取与订阅之间到达的 clipboard/updated / show 事件被丢掉。
    let mut events = handle.subscribe();
    fetch(state.clone()).await;
    loop {
        match events.recv().await {
            Ok(v) if v["path"] == ck_core::ipc::routes::EVT_CLIPBOARD_UPDATED || is_show_event_for(&v, "clipboard") => {
                fetch(state.clone()).await
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// 点了一条：先藏窗口（焦点回到原应用），再让引擎粘贴（旧版先 hide 再 paste，引擎侧等焦点稳定）。
pub fn paste(id: i64) {
    if let Err(e) = super::apply_action("clipboard", "hide") {
        log::warn!("隐藏剪贴板窗口失败: {e}");
    }
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        if let Err(e) = handle
            .request(ck_core::ipc::routes::CLIPBOARD_PASTE, paste_payload(id))
            .await
        {
            log::warn!("粘贴剪贴板记录 #{id} 失败: {e}");
            settings::toast_raw(&e);
        }
    });
}

/// 「清空」：不弹确认（旧版如此），`/qxe/clipboard/clear` 后重拉列表。
pub fn clear(state: Signal<ClipState>) {
    spawn(async move {
        let Some(handle) = ipc::handle() else {
            return;
        };
        if let Err(e) = handle
            .request(ck_core::ipc::routes::CLIPBOARD_CLEAR, Value::Null)
            .await
        {
            log::warn!("清空剪贴板历史失败: {e}");
            settings::toast_raw(&e);
        }
        fetch(state).await;
    });
}

/// `clipboard` 窗口的内容。
#[component]
pub fn Clipboard() -> impl IntoElement {
    let state = state();
    super::bind_escape_to_hide("clipboard");
    spawn(follow(state.clone()));
    content(state)
}

/// 窗口主体：外壳 + 列表（测试里注入状态后直接挂这个）。
pub fn content(state: Signal<ClipState>) -> AnyElement {
    let clear_state = state.clone();
    let trailing = view()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .child(settings::button(
            l10n::tr("清空"),
            ButtonKind::Light,
            move || clear(clear_state.clone()),
        ))
        .child(widgets::close_button("clipboard"))
        .into_element();
    widgets::mini(
        l10n::tr("剪贴板历史"),
        Some(trailing),
        widgets::mini_body(dynamic(move || list(state.clone()))),
    )
}

/// 列表：没加载完「加载中…」；失败红色横幅；没有记录空状态；否则每条一行。整块随状态重画。
fn list(state: Signal<ClipState>) -> AnyElement {
    crate::locale::signal().get();
    let s = state.get();
    if !s.loaded {
        return widgets::empty_hint(l10n::tr("加载中…")).into_element();
    }
    let body = if s.items.is_empty() {
        empty_state()
    } else {
        view()
            .flex_col()
            .children(s.items.iter().enumerate().map(|(index, item)| row(index, item)))
            .into_element()
    };
    match &s.error {
        Some(err) => view()
            .flex_col()
            .child(settings::danger_banner(err.clone()))
            .child(body)
            .into_element(),
        None => body,
    }
}

/// 空状态（`.cx-empty`，两行）：还没有历史记录 / 复制一段文字或一张图片试试。
fn empty_state() -> AnyElement {
    view()
        .w_full()
        .flex_col()
        .items_center()
        .justify_center()
        .py(px(28.0))
        .px(px(14.0))
        .child(text(l10n::tr("还没有历史记录")).text_size(px(12.5)).line_height(px(18.0)).text_color(widgets::mute()))
        .child(text(l10n::tr("复制一段文字或一张图片试试")).text_size(px(12.5)).line_height(px(18.0)).text_color(widgets::mute()))
        .into_element()
}

/// 一条记录（`.cx-list-item`，可点）：图片 = 缩略图（或「（图片）」），其它 = 文字；右下角来源 + 序号。
fn row(index: usize, item: &ClipItem) -> AnyElement {
    let meta = item.meta.clone();
    let badge = badge(index, item);
    let id = item.id;
    let main = match item.thumb() {
        Some(url) => view()
            .flex_1()
            .min_w(px(0.0))
            .items_start()
            .child(
                image(url)
                    .max_w_full()
                    .max_h(px(110.0))
                    .rounded(px(8.0))
                    .object_fit(ResizeMode::Contain),
            )
            .into_element(),
        None if item.is_image() => view()
            .flex_1()
            .min_w(px(0.0))
            .child(text(l10n::tr("（图片）")).text_size(px(11.5)).line_height(px(16.0)).text_color(widgets::secondary()))
            .into_element(),
        None => text(item.preview())
            .flex_1()
            .min_w(px(0.0))
            .text_size(px(12.5))
            .line_height(px(18.0))
            .text_color(widgets::foreground())
            .number_of_lines(3)
            .into_element(),
    };
    widgets::list_item()
        .cursor(Cursor::Pointer)
        .on_press(move || paste(id))
        .child(main)
        .child(widgets::meta_block(meta, badge))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, kind: &str, content: &str, thumb: Option<&str>) -> ClipItem {
        ClipItem {
            id,
            kind: kind.to_owned(),
            content: content.to_owned(),
            meta: String::new(),
            thumb_b64: thumb.map(str::to_owned),
        }
    }

    #[test]
    fn item_model_parses_leniently_and_builds_thumb_data_url() {
        let items = parse_items(&json!({ "items": [
            { "id": 7, "kind": "image", "content": "", "meta": "png 800x600", "thumb_b64": "AAAA" },
            { "id": "x", "kind": "text", "content": "hello" },
            { "id": 5, "kind": "image", "thumb_b64": null },
            "junk",
        ], "count": 3 }));
        assert_eq!(items.len(), 3, "不是对象的跳过");
        assert!(items[0].is_image());
        assert_eq!(items[0].meta, "png 800x600");
        assert_eq!(items[0].thumb().as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(items[1].id, 0, "id 不是数字按 0");
        assert!(!items[1].is_image());
        assert_eq!(items[1].thumb(), None, "文字条目即使有缩略图也不当图片");
        assert_eq!(items[2].thumb(), None, "图片但没缩略图");
        assert_eq!(data_url("QUJD"), "data:image/png;base64,QUJD");
        assert!(parse_items(&Value::Null).is_empty());
        assert!(parse_items(&json!({ "items": [] })).is_empty());
    }

    #[test]
    fn preview_truncates_by_chars_and_badges_follow_legacy() {
        let short = item(1, "text", "hello\nworld", None);
        assert_eq!(short.preview(), "hello\nworld");
        let long: String = "中".repeat(PREVIEW_MAX + 10);
        let preview = item(1, "text", &long, None).preview();
        assert_eq!(preview.chars().count(), PREVIEW_MAX + 1, "截到上限再加省略号");
        assert!(preview.ends_with('…'));
        assert_eq!(item(1, "text", "", None).preview(), "");

        assert_eq!(badge(0, &item(882, "text", "", None)), "最近");
        assert_eq!(badge(1, &item(881, "text", "", None)), "#881");
        assert_eq!(badge(79, &item(803, "text", "", None)), "#803");
        assert_eq!(l10n::translate_in("en-US", &badge(0, &item(1, "text", "", None))), "Newest");
    }

    #[test]
    fn request_payloads_match_legacy() {
        assert_eq!(list_payload(), json!({ "limit": 80 }));
        assert_eq!(paste_payload(12), json!({ "id": 12 }));
    }

    /// 注入通道：headless 下把状态从测试线程送进组件（信号只能在引擎线程写，所以经任务转手）。
    static INJECT: parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<ClipState>>> =
        parking_lot::Mutex::new(None);

    #[component]
    pub fn InjectedClipboard() -> impl IntoElement {
        let injected = INJECT.lock().take().and_then(|mut rx| rx.try_recv().ok());
        if let Some(injected) = injected {
            state().set(injected);
        }
        view().flex_1().child(content(state()))
    }

    fn mount(injected: ClipState) -> nsh_testing::Headless {
        *INJECT.lock() = None;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<ClipState>();
        *INJECT.lock() = Some(rx);
        tx.send(injected).expect("注入");
        drop(tx);
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<InjectedClipboard>());
        config.viewport = size(px(460.0), px(560.0));
        nsh_testing::Headless::start(config).expect("headless 启动")
    }

    #[test]
    fn clipboard_renders_text_image_rows_and_empty_state_headless() {
        // 1x1 透明 PNG 的 base64：data URL 给 Image 元素（headless 不解码，只要能建树）
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let items = vec![
            item(882, "text", "第一条 **粗体** not italic!", None),
            ClipItem { id: 881, kind: "image".into(), content: String::new(), meta: "png 1920x1080".into(), thumb_b64: Some(png.to_owned()) },
            item(880, "image", "", None),
            item(879, "files", "C:/a.txt", None),
        ];
        let mut app = mount(ClipState { loaded: true, items, error: None });
        app.wait_for("剪贴板历史").expect("标题");
        let texts = app.screen().texts().join(" | ");
        for expected in ["清空", "第一条 **粗体** not italic!", "最近", "#881", "png 1920x1080", "（图片）", "#880", "C:/a.txt", "#879"] {
            assert!(texts.contains(expected), "缺 {expected:?}: {texts}");
        }
        drop(app);

        let mut app = mount(ClipState { loaded: true, items: vec![], error: None });
        app.wait_for("还没有历史记录").expect("空状态");
        app.wait_for("复制一段文字或一张图片试试").expect("空状态第二行");
        drop(app);

        let mut app = mount(ClipState::default());
        app.wait_for("加载中…").expect("加载中");
        drop(app);
        let mut app = mount(ClipState { loaded: true, error: Some("boom".into()), ..Default::default() });
        app.wait_for("boom").expect("失败横幅");
    }
}
