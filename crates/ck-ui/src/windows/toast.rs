//! toast 浮层（透明、不居中、360×84）：只显示引擎推来的 `/qxf/toast` 文案，到时自动隐藏。
//!
//! 引擎优先用自己的原生 Win32 toast，失败才回落到事件；文案已是最终语言，这里绝不翻译。
//! 单进程里收到事件时 toast 窗口可能还没开，所以事件由 App 根（lib.rs）处理 → [`show`]：
//! 写全局文案信号 → `apply_action("toast", "show")`（浮层永不 focus）→ 在引擎线程上用 NSH 的 `timer`
//! 排一次自动隐藏，新 toast 重置计时。窗口组件只渲染信号。
//!
//! 计时必须在引擎线程用 NSH 自己的 API（`spawn` + `timer`）：那条线程没有 tokio 运行时。
use std::cell::Cell;
use std::time::Duration;

use nsh_core::prelude::*;
use tokio::sync::mpsc;

use crate::widgets;

/// 没给或给了 0 时的显示时长（旧版默认）。
pub const DEFAULT_DURATION_MS: u64 = 2400;

/// 当前文案（全局信号，引擎线程读写；旧版 `#msg`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToastMessage(pub String);

/// 事件里的 duration：正数就用，否则默认 2400（旧版 `Number(duration) > 0 ? Number(duration) : 2400`）。
pub fn duration_ms(raw: Option<u64>) -> u64 {
    raw.filter(|ms| *ms > 0).unwrap_or(DEFAULT_DURATION_MS)
}

thread_local! {
    /// 到目前为止第几条 toast：计时到点时只有最新一条才隐藏（后来的重置计时）。
    static GENERATION: Cell<u64> = Cell::new(0);
}

/// 待隐藏请求 (generation, duration_ms)：计时任务由根组件持有，不随触发 toast 的窗口销毁。
type ToastRequest = (u64, u64);
type RequestSlot = Option<(mpsc::UnboundedSender<ToastRequest>, Option<mpsc::UnboundedReceiver<ToastRequest>>)>;
static REQUESTS: parking_lot::Mutex<RequestSlot> = parking_lot::Mutex::new(None);

fn request_tx() -> mpsc::UnboundedSender<ToastRequest> {
    REQUESTS
        .lock()
        .get_or_insert_with(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            (tx, Some(rx))
        })
        .0
        .clone()
}

/// 取走隐藏请求的接收端（只有根组件拿）。
pub fn take_requests() -> Option<mpsc::UnboundedReceiver<ToastRequest>> {
    request_tx();
    REQUESTS.lock().as_mut().and_then(|slot| slot.1.take())
}

/// 根组件里的 toast 计时循环：每个请求起一个归根组件的计时任务，到点时只有最新一代才隐藏。
/// 之前计时任务挂在触发 toast 的窗口上，窗口一关/切换标签页计时就被取消，toast 会一直留在屏幕上。
pub async fn run_requests(mut requests: mpsc::UnboundedReceiver<ToastRequest>) {
    while let Some(mut latest) = requests.recv().await {
        // 合并已经排队的请求：只保留最新的 (generation, duration)。
        // 不能只把旧的丢掉——那样最新 toast 的隐藏计时会丢失，toast 会一直留在屏幕上。
        while let Ok(next) = requests.try_recv() {
            latest = next;
        }
        let (generation, ms) = latest;
        spawn(async move {
            timer(Duration::from_millis(ms)).await;
            if GENERATION.with(|g| g.get()) == generation {
                super::hide("toast");
            }
        });
    }
}

/// 全局文案信号（引擎线程）。
pub fn message() -> Signal<ToastMessage> {
    global::<ToastMessage>()
}

/// 显示一条 toast（引擎线程调用）：写文案 → 显示窗口（不 focus）→ 排自动隐藏。
pub fn show(text: String, duration: Option<u64>) {
    message().set(ToastMessage(text));
    let generation = GENERATION.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    // 计时请求交给根组件：即使触发 toast 的窗口随后关闭，toast 也会按时隐藏。
    // 窗口没开成（headless / 被拒）时到点的 hide 也只是空操作。
    let _ = request_tx().send((generation, duration_ms(duration)));
    if let Err(e) = super::apply_action("toast", "show") {
        log::warn!("显示 toast 失败: {e}");
    }
}

/// `toast` 窗口的内容。
#[component]
pub fn Toast() -> impl IntoElement {
    let message = message();
    // 旧版 .toast-card：深色底（浅色主题下也不变）、白字、圆角 10、1px 半透明白边，铺满窗口
    widgets::overlay_root(
        view()
            .flex_1()
            .items_center()
            .px(px(14.0))
            .rounded(px(10.0))
            .bg(widgets::fixed(0x111111).opacity(0.92))
            .border_1()
            .border_color(widgets::fixed(0xffffff).opacity(0.16))
            .child(
                text(move || message.with(|m| m.0.clone()))
                    .flex_1()
                    .text_size(px(13.0))
                    .text_color(widgets::fixed(0xffffff))
                    .truncate(),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_defaults_when_missing_or_zero() {
        assert_eq!(duration_ms(None), 2400);
        assert_eq!(duration_ms(Some(0)), 2400);
        assert_eq!(duration_ms(Some(1500)), 1500);
        assert_eq!(duration_ms(Some(u64::MAX)), u64::MAX);
    }

    /// 在引擎线程上（随任务）调 show：文案写进全局信号、窗口组件重绘；计时到点 hide 一个没开过的窗口
    /// 也只是空操作，不能 panic。headless 的时钟是假的，用 run_for 推过时长。
    #[component]
    pub fn ToastHost() -> impl IntoElement {
        spawn(async move {
            show("已复制".to_owned(), Some(100));
            show("第二条".to_owned(), None);
        });
        toast()
    }

    #[test]
    fn show_updates_message_and_timer_is_harmless_headless() {
        // 手动时钟：run_for 才能推过计时
        let mut config = nsh_engine::EngineConfig::new(nsh_platform_windows::Root::of::<ToastHost>());
        config.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now()).with_frames();
        let mut app = nsh_testing::Headless::start(config).expect("headless 启动");
        // 后一条覆盖前一条
        app.wait_for("第二条").expect("toast 文案出现");
        assert!(!app.shows("已复制"), "后来的 toast 覆盖前一条");
        app.run_for(Duration::from_millis(300)).expect("推过计时");
        app.run_for(Duration::from_millis(2500)).expect("推过默认时长");
        assert!(app.shows("第二条"), "窗口没开过，hide 是空操作，文案不变");
    }
}
