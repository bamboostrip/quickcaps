//! 主题：启动时先按 `CK_THEME` 环境变量（`light` / 其他一律 `dark`，默认 `dark`）决定 NSH 的 Appearance；
//! 设计 token 来自 theme.json（README §5 的深色 / 浅色两套），启动时整份交给 `Root::tokens`。
//!
//! 注意 NSH 的 AdaptiveColor 自带 light / dark 两个值，系统切外观时会原生跟随。引擎拉起界面时会传
//! 解析后的 `CK_THEME`；界面自己启动时，根组件在打开第一个窗口前读一次 `general.theme` 并应用
//! （`system` / `light` / `dark`），所以从托盘直接打开速查表等窗口也会是正确的外观。
//! 偏好设置里的「主题」在运行时经 [`apply`] 切换：`set_color_scheme` 改的就是这份 Appearance，
//! 主题色、`dark()` 与系统标题栏都原地跟随（见 docs/NSH_API_NOTES.md §15）。
use nsh_core::platform::Appearance;
use nsh_core::prelude::set_color_scheme;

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

/// 用户设置里的主题偏好（`general.theme`）规范化为 `system` / `light` / `dark`；其它值按 `system`。
pub fn parse_pref(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

/// 偏好 → NSH Appearance：`system` 跟随系统（Windows 上 NSH 读注册表 AppsUseLightTheme，
/// 并随 WM_SETTINGCHANGE 更新），其余按字面。
pub fn appearance_for(pref: &str) -> Appearance {
    match parse_pref(pref) {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::System,
    }
}

/// 运行时切换外观（引擎线程调用；任何时刻都可以，侦听器与 spawn 任务里都行）。
/// 返回实际生效的偏好名。不依赖 CK_THEME，所以设置页改主题后立即生效、无需重启。
pub fn apply(pref: &str) -> &'static str {
    let pref = parse_pref(pref);
    let appearance = appearance_for(pref);
    log::info!("界面外观切换: {pref} ({appearance:?})");
    set_color_scheme(appearance);
    pref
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
        // Apple 风格主色：浅色 #007AFF、深色 #0A84FF
        assert_eq!(theme.primary.light.to_hex(), "#007AFF");
        assert_eq!(theme.primary.dark.to_hex(), "#0A84FF");
        // 窗口底色：深色 #1C1C1E、浅色 #F5F5F7
        assert_eq!(theme.background.dark.to_hex(), "#1C1C1E");
        assert_eq!(theme.background.light.to_hex(), "#F5F5F7");
        // 卡片、侧栏、分段控件等自定义 token 也能按名字取到
        for name in ["card", "sidebar", "sidebar-active", "segment", "segment-selected", "field", "switch-off", "switch-knob", "border-light", "text-strong"] {
            assert!(theme.color(name).is_some(), "{name}");
        }
        assert!(theme.color("success").is_some(), "success");
        assert!(theme.color("text-mute").is_some(), "text-mute");
    }

    #[test]
    fn prefs_normalize_and_map_to_appearance() {
        assert_eq!(parse_pref("system"), "system");
        assert_eq!(parse_pref(" Light "), "light");
        assert_eq!(parse_pref("DARK"), "dark");
        assert_eq!(parse_pref(""), "system");
        assert_eq!(parse_pref("weird"), "system");
        assert_eq!(appearance_for("system"), Appearance::System);
        assert_eq!(appearance_for("light"), Appearance::Light);
        assert_eq!(appearance_for("dark"), Appearance::Dark);
        assert_eq!(appearance_for("nope"), Appearance::System);
    }
}
