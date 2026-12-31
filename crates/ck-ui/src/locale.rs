//! 运行时语言：启动时读 `CK_LOCALE` / `LOCALE` 环境变量，引擎通过 `/qxf/locale`（EVT_LOCALE）事件在线切换。
//!
//! 两份状态各管一边：
//! - `RUNTIME_LOCALE`（Mutex）：任何线程都能读，tokio 线程上的错误文案（`tr`）也走它；
//! - `LocaleState` 信号：给 NSH 组件做响应式（标题、文案随语言重绘），只能在引擎线程写。
//! 两者都由 [`apply`] 一起更新。翻译表复用 ck-core 的 i18n。
use nsh_core::prelude::*;
use parking_lot::Mutex;

static RUNTIME_LOCALE: Mutex<Option<&'static str>> = Mutex::new(None);

/// 语言信号：初值取环境变量，之后由 EVT_LOCALE 事件覆盖。
#[derive(Clone, Copy, PartialEq)]
pub struct LocaleState(pub &'static str);

impl Default for LocaleState {
    fn default() -> Self {
        Self(env_locale())
    }
}

fn env_locale() -> &'static str {
    let raw = std::env::var("CK_LOCALE")
        .or_else(|_| std::env::var(ck_core::ipc::env_keys::LOCALE))
        .unwrap_or_else(|_| "zh-CN".into());
    ck_core::i18n::normalize(&raw)
}

/// 语言信号（引擎线程上读写）。读取会订阅：文案随语言变化重绘。
pub fn signal() -> Signal<LocaleState> {
    global::<LocaleState>()
}

/// 当前语言（任何线程可读）。
pub fn current() -> &'static str {
    RUNTIME_LOCALE.lock().unwrap_or_else(env_locale)
}

pub fn is_english(locale: &str) -> bool {
    ck_core::i18n::is_english(locale)
}

pub fn tr(source: impl AsRef<str>) -> String {
    ck_core::i18n::translate(current(), source.as_ref())
}

pub fn tr_format(template: &str, values: &[&str]) -> String {
    ck_core::i18n::translate_format(current(), template, values)
}

/// 更新运行时语言（引擎线程调用：要写信号）；返回是否真的变了。
pub fn apply(locale: &'static str) -> bool {
    let changed = {
        let mut runtime = RUNTIME_LOCALE.lock();
        if *runtime == Some(locale) {
            false
        } else {
            *runtime = Some(locale);
            true
        }
    };
    if changed {
        log::info!("界面语言切换: {locale}");
    }
    // 只在真的变了时写：这是 `global` 信号（`SignalEquals::Never`），每次写都会通知、同步重跑所有读它的
    // 组件——就算值相同。而 `Signal::update` 的闭包运行期间节点里没有值（NSH `take_signal_value`），
    // 此时若在别的信号的 update 里写它，重跑的读者会撞上「a signal always holds a value」。
    if changed {
        signal().set(LocaleState(locale));
    }
    changed
}

/// 读 environment 里的 locale 校准语言（重连 / 引擎重启后覆盖旧值）。
pub fn apply_environment(env: &serde_json::Value) {
    if let Some(raw) = env.get("locale").and_then(|v| v.as_str()) {
        apply(ck_core::i18n::normalize(raw));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_matches_core() {
        assert_eq!(ck_core::i18n::normalize("en"), "en-US");
        assert_eq!(ck_core::i18n::normalize("zh-CN"), "zh-CN");
        assert_eq!(ck_core::i18n::normalize("zh"), "zh-CN");
    }

    #[test]
    fn translates_with_current_locale() {
        let zh = ck_core::i18n::translate("zh-CN", "尚未连接到引擎（QuickCaps.exe 是否在运行？）");
        let en = ck_core::i18n::translate("en", "尚未连接到引擎（QuickCaps.exe 是否在运行？）");
        assert_eq!(zh, "尚未连接到引擎（QuickCaps.exe 是否在运行？）");
        assert_ne!(en, zh, "英语应有翻译");
    }

    #[test]
    fn current_locale_is_normalized() {
        assert!(matches!(current(), "zh-CN" | "en-US"));
        let source = "尚未连接到引擎（QuickCaps.exe 是否在运行？）";
        assert_eq!(tr(source), ck_core::i18n::translate(current(), source));
    }
}
