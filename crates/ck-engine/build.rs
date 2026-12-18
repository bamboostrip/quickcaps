// 给引擎 exe 加图标和版本信息（cargo 直接构建不会自动带，Tauri 那边是 tauri-build 生成的）
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.ico");

    #[cfg(windows)]
    {
        // 找 Windows SDK 的 rc.exe
        let candidates = [
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.19041.0\x64\rc.exe",
        ];
        let Some(rc) = candidates.iter().find(|p| Path::new(p).exists()) else {
            println!("cargo:warning=没找到 rc.exe，跳过图标资源");
            return;
        };
        let out = std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into());
        let res = Path::new(&out).join("app.res");
        let status = Command::new(rc)
            .current_dir("res")
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("app.rc")
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg={}", res.display());
            }
            _ => println!("cargo:warning=rc.exe 编译图标资源失败"),
        }
    }
}
