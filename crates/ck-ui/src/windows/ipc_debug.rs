//! IPC 调试窗口（Phase 0 占位：见 super::stub）。
use nsh_core::prelude::*;

/// `ipc-debug` 窗口的内容。
#[component]
pub fn IpcDebug() -> impl IntoElement {
    super::stub::stub("ipc-debug")
}
