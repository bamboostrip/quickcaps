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
    // 先排计时再开窗：窗口没开成（headless / 被拒）时到点的 hide 也只是空操作
    spawn(async move {
        timer(Duration::from_millis(duration_ms(duration))).await;
        // 期间又来了新 toast：这次到点不算，由新计时负责
        if GENERATION.with(|g| g.get()) == generation {
            super::hide("toast");
        }
    });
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
