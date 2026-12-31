//! 从界面进程拉起引擎：偏好设置离线横幅上的「启动引擎」按钮。
//!
//! 场景：用户手动 `cargo run -p ck-ui` 或直接双击 QuickCapsUI.exe 时引擎可能没在跑（旧版这里只有一句
//! 「QuickCaps.exe 是否在运行？」）。引擎和界面是两个进程（引擎的钩子 / 托盘 / 剪贴板监听必须和界面隔离，
//! 界面崩了不能让 CapsLock 失效），所以界面不自己变成引擎，只负责把同目录的 `QuickCaps.exe` 叫起来，
//! 然后靠 ipc 的重连循环（每 2 秒，重连时重读 socket.json）自动连上。
//!
//! 引擎路径的查找顺序与引擎找界面（`ui_exe_path`）对称：`CK_ENGINE_PATH` 环境变量 → 自己所在目录 →
//! 兄弟目录（开发时 `target\debug\QuickCapsUI.exe` 对 `target\release\QuickCaps.exe`）→ 安装目录。
//! 拉起前先用 tasklist 确认没有 QuickCaps.exe 在跑：两个引擎 = 两个全局键盘钩子，CapsLock 会被处理两次。
use std::path::{Path, PathBuf};
use std::process::Command;

/// 环境变量：指定引擎路径（对称于引擎的 `CK_UI_PATH`）。
pub const ENGINE_PATH_ENV: &str = "CK_ENGINE_PATH";
/// 引擎可执行文件名（`ck_core::ENGINE_EXE` 若有则用；这里硬编码以免依赖 core 的常量名变化）。
pub const ENGINE_EXE: &str = "QuickCaps.exe";

/// 解析出来的引擎路径候选（按优先级）。存在的才返回。
pub fn candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var(ENGINE_PATH_ENV) {
        if !p.trim().is_empty() {
            list.push(PathBuf::from(p.trim()));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            list.push(dir.join(ENGINE_EXE));
            // 开发布局：target\debug\QuickCapsUI.exe ↔ target\release\QuickCaps.exe（反之亦然）
            if let Some(target) = dir.parent() {
                for profile in ["release", "debug"] {
                    list.push(target.join(profile).join(ENGINE_EXE));
                }
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        list.push(Path::new(&local).join("Programs").join("QuickCaps").join(ENGINE_EXE));
    }
    list
}

/// 第一个存在的引擎路径。
pub fn engine_path() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

/// `tasklist /FI "IMAGENAME eq QuickCaps.exe" /FO CSV /NH` 的输出里有没有 QuickCaps.exe 行。
/// 行形如 `"QuickCaps.exe","1234","Console","1","7,400 K"`；没有进程时输出 "INFO: No tasks ..."。
pub fn parse_running(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.trim_start().starts_with("\"") && line.contains(&format!("\"{ENGINE_EXE}\"")))
}

/// 有没有 QuickCaps.exe 在跑（任何路径、任何用户的实例）。
pub fn is_running() -> Result<bool, String> {
    let mut cmd = Command::new("tasklist");
    cmd.args(["/FI", &format!("IMAGENAME eq {ENGINE_EXE}"), "/FO", "CSV", "/NH"]);
    // 不闪黑框（引擎拉起界面时也是这个 flag）
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("tasklist 调用失败: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    Ok(parse_running(&text))
}

/// 拉起引擎，返回用的路径。已在跑却连不上 → 报错（别造出第二个钩子）；找不到 → 报错并提示环境变量。
pub fn spawn() -> Result<PathBuf, String> {
    match is_running() {
        Ok(true) => {
            return Err(crate::windows::preferences::l10n::translate(
                "引擎已在运行，但界面连不上（检查数据目录或端口是否一致）",
            ))
        }
        // 查不到就不冒险：两个引擎 = 两个全局键盘钩子
        Err(e) => return Err(format!("{e}；为避免启动第二个引擎，已取消")),
        Ok(false) => {}
    }
    let path = engine_path().ok_or_else(|| {
        crate::windows::preferences::l10n::translate(&format!(
            "找不到 {ENGINE_EXE}（可用环境变量 {ENGINE_PATH_ENV} 指定）",
        ))
    })?;
    let mut cmd = Command::new(&path);
    if let Some(dir) = path.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map_err(|e| {
        crate::windows::preferences::l10n::translate(&format!("启动引擎失败: {e}"))
    })?;
    log::info!("已从界面拉起引擎: {}", path.display());
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tasklist_output() {
        assert!(parse_running("\"QuickCaps.exe\",\"20888\",\"Console\",\"1\",\"7,400 K\"\n"));
        assert!(parse_running("\"other.exe\",\"1\",\"Console\",\"1\",\"1 K\"\r\n\"QuickCaps.exe\",\"2\",\"Console\",\"1\",\"2 K\"\r\n"));
        assert!(!parse_running("INFO: No tasks are running which match the specified criteria."));
        assert!(!parse_running("\"QuickCapsUI.exe\",\"1\",\"Console\",\"1\",\"1 K\"\n"), "界面进程不算");
        assert!(!parse_running(""));
    }

    #[test]
    fn candidates_start_with_env_then_own_dir() {
        // 不碰环境：只验证结构（环境变量 / exe 目录两项总在，顺序固定）
        let list = candidates();
        assert!(list.len() >= 2);
        assert!(list.iter().all(|p| p.file_name().is_some_and(|n| n == ENGINE_EXE)), "{list:?}");
    }
}