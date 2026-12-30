//! 主题：`CK_THEME` 环境变量（`light` / 其他一律 `dark`，默认 `dark`）决定 NSH 的 Appearance；
//! 设计 token 来自 theme.json（README §5 的深色 / 浅色两套），启动时整份交给 `Root::tokens`。
//!
//! 注意 NSH 的 AdaptiveColor 自带 light / dark 两个值，系统切外观时会原生跟随；
//! 而 QuickCaps 的主题由引擎的 `CK_THEME` 决定，所以这里用固定 Appearance 把它钉死。
use nsh_core::platform::Appearance;

/// theme.json 的内容（编译期嵌入，发布包不需要额外文件）。
pub const JSON: &str = include_str!("../theme.json");

/// `"light"` 或 `"dark"`。
pub fn preferred() -> &'static str {
    match std::env::var("CK_THEME") {
        Ok(v) if v.eq_ignore_ascii_case("light") => "light",
        _ => "dark",
    }
}

pub fn is_light() -> bool {
    preferred() == "light"
}

pub fn appearance() -> Appearance {
    if is_light() { Appearance::Light } else { Appearance::Dark }
}

/// 解析 theme.json（shadcn cssVars 格式，叠加在 NSH 默认主题之上）。
pub fn load() -> Result<nsh_base::Theme, nsh_base::ThemeError> {
    nsh_base::Theme::from_json(JSON)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_json_parses_and_carries_quick_caps_tokens() {
        let theme = load().expect("theme.json 有效");
        // 主色深浅色一致
        assert_eq!(theme.primary.light.to_hex(), "#0E72B4");
        assert_eq!(theme.primary.dark.to_hex(), "#0E72B4");
        // 背景深色 #111、浅色 #fff
        assert_eq!(theme.background.dark.to_hex(), "#111111");
        assert_eq!(theme.background.light.to_hex(), "#FFFFFF");
        // 自定义 token 也能按名字取到
        assert!(theme.color("success").is_some(), "success");
        assert!(theme.color("text-mute").is_some(), "text-mute");
    }
}
