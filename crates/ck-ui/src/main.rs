//! 快键 QuickCaps —— 界面进程入口（NSH，纯 Rust）
//! 关键：GUI 子系统，引擎拉起时不会闪出一个控制台窗口
#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    ck_ui_lib::run()
}
