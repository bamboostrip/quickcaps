//! 给 QuickCapsUI.exe 嵌入图标、版本信息和应用程序清单（Common-Controls 6.0 + PerMonitorV2 DPI）。
//!
//! 与 crates/ck-engine/build.rs 同一套做法：用 Windows SDK 的 rc.exe 把 res/app.rc 编成 .res，
//! 再用 `cargo:rustc-link-arg-bins` 链进二进制。NSH 作为库不会替我们嵌资源
//! （website/docs/windows.md「Using your own Rust executable」）：窗口类图标读资源 id 1，
//! 清单让系统对话框有视觉样式、进程一开始就是 PerMonitorV2 DPI 感知。
//!
//! rc.exe 按「当前目录」解析资源里引用的文件名，所以先把 app.rc / app.manifest / icon.ico
//! 都拷进 OUT_DIR 再编，不动源码目录。
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.manifest");
    println!("cargo:rerun-if-changed=icons/icon.ico");

    #[cfg(windows)]
    {
        // 找 Windows SDK 的 rc.exe（与引擎同一份候选列表）
        let candidates = [
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.19041.0\x64\rc.exe",
        ];
        let Some(rc) = candidates.iter().find(|p| Path::new(p).exists()) else {
            println!("cargo:warning=没找到 rc.exe，跳过图标/清单资源");
            return;
        };
        let out = std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into());
        let out = Path::new(&out);
        let copy = |from: &str, to: &str| std::fs::copy(from, out.join(to)).map(|_| ()).map_err(|e| e.to_string());
        let prepared = copy("res/app.rc", "app.rc")
            .and_then(|_| copy("res/app.manifest", "app.manifest"))
            .and_then(|_| copy("icons/icon.ico", "app.ico"));
        if let Err(e) = prepared {
            println!("cargo:warning=准备资源文件失败: {e}");
            return;
        }
        let res = out.join("app.res");
        let status = Command::new(rc)
            .current_dir(out)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("app.rc")
            .status();
        match status {
            Ok(s) if s.success() => {
                // 只链到本包的 bin（QuickCapsUI），不污染 rlib
                println!("cargo:rustc-link-arg-bins={}", res.display());
            }
            _ => println!("cargo:warning=rc.exe 编译资源失败"),
        }
    }
}
