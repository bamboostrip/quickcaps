//! 「应用规则」标签页的占位（Phase 2b 实现：键位 / 高级 / 应用规则）。
use nsh_core::prelude::*;

use super::{l10n, settings};

pub fn tab() -> AnyElement {
    view()
        .flex_col()
        .w_full()
        .gap(px(21.0))
        .child(settings::page_title(l10n::tr("应用规则")))
        .child(settings::section(l10n::tr("应用规则"), settings::help_text(l10n::tr("（下一阶段实现）"))))
        .into_element()
}
