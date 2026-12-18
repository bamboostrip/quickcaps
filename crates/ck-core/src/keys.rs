//! 键位 DSL —— 写法遵循 `keymap.schema.json`。
//!
//! 写法示例（`quickcaps_1.0.windows.jsonc` / `showcase.windows.jsonc`）：
//! ```text
//! cx-h            别名修饰键（custom_modifiers 里的 alias）+ 键
//! cx-shift-a      多个修饰符用 `-` 连接
//! shift-ctrl-left 修饰符顺序随意
//! down*5          重复
//! (ctrl-[ f)*5    分组重复
//! "end enter"     空格分隔 = 多段序列
//! cx-m>           结尾 `>` 表示它是前缀（嵌套块里放续接键）
//! ctrl-a          Windows/Linux
//! cmd-a           macOS 写法，Windows 上等价于 win-a
//! ```
use std::fmt;

pub const MOD_CTRL: u8 = 1 << 0;
pub const MOD_SHIFT: u8 = 1 << 1;
pub const MOD_ALT: u8 = 1 << 2;
pub const MOD_WIN: u8 = 1 << 3;
/// 由 `custom_modifiers` 的 alias 触发（`cx-`）。引擎侧要求“别名修饰键正被按住”。
pub const MOD_ALIAS: u8 = 1 << 4;

pub const MAX_REPEAT: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub mods: u8,
    /// 虚拟键码；0 表示“输入文本”（配合 text 使用）
    pub vk: u16,
    pub text: Option<String>,
}

impl Chord {
    pub fn key(vk: u16) -> Self {
        Self { mods: 0, vk, text: None }
    }
    pub fn text(s: impl Into<String>) -> Self {
        Self { mods: 0, vk: 0, text: Some(s.into()) }
    }
    pub fn label(&self) -> String {
        if let Some(t) = &self.text {
            return t.clone();
        }
        let mut parts: Vec<&str> = Vec::new();
        if self.mods & MOD_ALIAS != 0 {
            parts.push("cx");
        }
        if self.mods & MOD_CTRL != 0 {
            parts.push("ctrl");
        }
        if self.mods & MOD_SHIFT != 0 {
            parts.push("shift");
        }
        if self.mods & MOD_ALT != 0 {
            parts.push("alt");
        }
        if self.mods & MOD_WIN != 0 {
            parts.push("win");
        }
        let key = vk_name(self.vk);
        if parts.is_empty() {
            key
        } else {
            format!("{}-{}", parts.join("-"), key)
        }
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

/// 键名 → 虚拟键码
pub fn parse_key_name(name: &str) -> Option<u16> {
    let n = name.trim().to_ascii_lowercase();
    let vk = match n.as_str() {
        "backspace" | "bs" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "esc" | "escape" => 0x1B,
        "space" | "spacebar" => 0x20,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        "help" => 0x2F,
        "capslock" | "caps" => 0x14,
        "numlock" => 0x90,
        "scrolllock" => 0x91,
        "printscreen" | "prtsc" => 0x2C,
        "pause" => 0x13,
        "apps" | "menu" => 0x5D,
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" | "opt" | "option" => 0x12,
        "win" | "super" | "meta" | "cmd" | "lwin" => 0x5B,
        "rwin" => 0x5C,
        "vol_up" | "volume_up" => 0xAF,
        "vol_down" | "volume_down" => 0xAE,
        "mute" => 0xAD,
        "media_next" => 0xB0,
        "media_prev" => 0xB1,
        "media_play" => 0xB3,
        "minus" => 0xBD,
        "equals" | "equal" => 0xBB,
        "comma" => 0xBC,
        "period" | "dot" => 0xBE,
        "slash" => 0xBF,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "quote" => 0xDE,
        "backtick" | "grave" => 0xC0,
        "lbracket" => 0xDB,
        "rbracket" => 0xDD,
        "kp_decimal" => 0x6E,
        "kp_multiply" => 0x6A,
        "kp_plus" => 0x6B,
        "kp_minus" => 0x6D,
        "kp_divide" => 0x6F,
        "kp_enter" => 0x0D,
        "kp_clear" => 0x0C,
        "kp_equal" => 0x92,
        // 键名表末尾四项：JIS 布局键。
        // VK 取 Windows 标准：OEM_102=0xE2，KANA=0x15，KANJI=0x19，
        // 小键盘逗号复用 VK_OEM_102（布局键，无独立 VK）。
        "iso_section" => 0xE2,
        "jis_yen" => 0xDC,
        "jis_underscore" => 0xE2,
        "jis_kp_comma" => 0xBE,
        "jis_eisu" => 0x19,
        "jis_kana" => 0x15,
        _ => {
            if let Some(rest) = n.strip_prefix("kp_") {
                if let Ok(d) = rest.parse::<u16>() {
                    if d <= 9 {
                        return Some(0x60 + d);
                    }
                }
            }
            if n.len() == 1 {
                let c = n.chars().next().unwrap();
                if c.is_ascii_lowercase() {
                    return Some(c.to_ascii_uppercase() as u16);
                }
                if c.is_ascii_digit() {
                    return Some(c as u16);
                }
                return match c {
                    ';' => Some(0xBA),
                    '=' => Some(0xBB),
                    ',' => Some(0xBC),
                    '-' => Some(0xBD),
                    '.' => Some(0xBE),
                    '/' => Some(0xBF),
                    '`' => Some(0xC0),
                    '[' => Some(0xDB),
                    '\\' => Some(0xDC),
                    ']' => Some(0xDD),
                    '\'' => Some(0xDE),
                    _ => None,
                };
            }
            if let Some(rest) = n.strip_prefix('f') {
                if let Ok(num) = rest.parse::<u16>() {
                    // 键名表到 f20 为止
                    if (1..=20).contains(&num) {
                        return Some(0x70 + num - 1);
                    }
                }
            }
            return None;
        }
    };
    Some(vk)
}

pub fn vk_name(vk: u16) -> String {
    let s = match vk {
        0x08 => "backspace",
        0x09 => "tab",
        0x0D => "enter",
        0x1B => "esc",
        0x20 => "space",
        0x21 => "pageup",
        0x22 => "pagedown",
        0x23 => "end",
        0x24 => "home",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x2D => "insert",
        0x2E => "delete",
        0x2F => "help",
        0x14 => "capslock",
        0x10 => "shift",
        0x11 => "ctrl",
        0x12 => "alt",
        0x5B => "win",
        0x5C => "rwin",
        0xAD => "mute",
        0xAE => "vol_down",
        0xAF => "vol_up",
        0xBD => "minus",
        0xBB => "equals",
        0xBC => "comma",
        0xBE => "period",
        0xBF => "slash",
        0xC0 => "backtick",
        0xBA => "semicolon",
        0xDE => "quote",
        0xDB => "lbracket",
        0xDD => "rbracket",
        0xDC => "backslash",
        0x60..=0x69 => return format!("kp_{}", vk - 0x60),
        0x70..=0x87 => return format!("f{}", vk - 0x70 + 1),
        0x30..=0x39 => return ((vk as u8) as char).to_string(),
        0x41..=0x5A => return ((vk as u8).to_ascii_lowercase() as char).to_string(),
        _ => return format!("vk_{vk:02x}"),
    };
    s.to_string()
}

fn mod_bit(name: &str) -> Option<u8> {
    // 修饰词表：
    // caps ctrl ctrl_left ctrl_right alt alt_left alt_right opt opt_left opt_right
    // shift shift_left shift_right super super_left super_right cmd cmd_left cmd_right
    // win win_left win_right meta meta_left meta_right
    match name.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "ctrl_left" | "ctrl_right" => Some(MOD_CTRL),
        "shift" | "shift_left" | "shift_right" => Some(MOD_SHIFT),
        "alt" | "opt" | "option" | "alt_left" | "alt_right" | "opt_left" | "opt_right" => {
            Some(MOD_ALT)
        }
        "win" | "super" | "meta" | "cmd" | "win_left" | "win_right" | "super_left"
        | "super_right" | "cmd_left" | "cmd_right" | "meta_left" | "meta_right" => Some(MOD_WIN),
        _ => None,
    }
}

/// 解析键序列（不带别名上下文，等价于没有 custom_modifiers）
pub fn parse_keyset(src: &str) -> Result<Vec<Chord>, String> {
    parse_keyset_ctx(src, &[])
}

/// 带别名上下文解析：`aliases` 是 custom_modifiers 的 alias（如 `["cx"]`）
pub fn parse_keyset_ctx(src: &str, aliases: &[String]) -> Result<Vec<Chord>, String> {
    let mut pos = 0usize;
    let out = parse_seq(src, &mut pos, aliases)?;
    skip_ws(src, &mut pos);
    if pos < src.len() {
        return Err(format!("多余的字符: `{}`", &src[pos..]));
    }
    if out.is_empty() {
        return Err("空键序列".into());
    }
    Ok(out)
}

fn skip_ws(src: &str, pos: &mut usize) {
    while *pos < src.len() && src.as_bytes()[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_seq(src: &str, pos: &mut usize, aliases: &[String]) -> Result<Vec<Chord>, String> {
    parse_seq_inner(src, pos, aliases, false)
}

fn parse_seq_inner(
    src: &str,
    pos: &mut usize,
    aliases: &[String],
    nested: bool,
) -> Result<Vec<Chord>, String> {
    let mut out = Vec::new();
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() || src.as_bytes()[*pos] == b')' {
            break;
        }
        if src.as_bytes()[*pos] == b'(' {
            // 报错文案：`nested parentheses are not supported`
            if nested {
                return Err("nested parentheses are not supported".into());
            }
            *pos += 1;
            let inner = parse_seq_inner(src, pos, aliases, true)?;
            skip_ws(src, pos);
            if *pos >= src.len() || src.as_bytes()[*pos] != b')' {
                return Err("括号未闭合".into());
            }
            *pos += 1;
            let n = parse_repeat(src, pos)?;
            for _ in 0..n {
                out.extend(inner.iter().cloned());
            }
            continue;
        }
        let start = *pos;
        while *pos < src.len() {
            let c = src.as_bytes()[*pos] as char;
            if c.is_ascii_whitespace() || c == '(' || c == ')' {
                break;
            }
            *pos += 1;
        }
        let tok = &src[start..*pos];
        if tok.is_empty() {
            return Err(format!("无法解析的位置: {start}"));
        }
        let (body, n) = match tok.rfind('*') {
            Some(i) => {
                let n: u32 = tok[i + 1..]
                    .parse()
                    .map_err(|_| format!("重复次数非法: `{tok}`"))?;
                if n == 0 || n > MAX_REPEAT {
                    return Err(format!("重复次数需在 1..={MAX_REPEAT} 之间: `{tok}`"));
                }
                (&tok[..i], n)
            }
            None => (tok, 1),
        };
        let chord = parse_chord(body, aliases)?;
        for _ in 0..n {
            out.push(chord.clone());
        }
    }
    Ok(out)
}

fn parse_repeat(src: &str, pos: &mut usize) -> Result<u32, String> {
    skip_ws(src, pos);
    if *pos < src.len() && src.as_bytes()[*pos] == b'*' {
        *pos += 1;
        let start = *pos;
        while *pos < src.len() && src.as_bytes()[*pos].is_ascii_digit() {
            *pos += 1;
        }
        if start == *pos {
            return Err("`*` 后应为数字".into());
        }
        let n: u32 = src[start..*pos].parse().map_err(|_| "重复次数非法")?;
        if n == 0 || n > MAX_REPEAT {
            return Err(format!("重复次数需在 1..={MAX_REPEAT} 之间"));
        }
        return Ok(n);
    }
    Ok(1)
}

/// 单个组合：`cx-shift-a`、`ctrl-left`、`f5`
fn parse_chord(tok: &str, aliases: &[String]) -> Result<Chord, String> {
    let mut mods = 0u8;
    // 主分隔符 `-`；同时兼容 `+`
    let parts: Vec<&str> = tok
        .split(['-', '+'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(format!("键名为空: `{tok}`"));
    }
    let mut key: Option<u16> = None;
    for (i, p) in parts.iter().enumerate() {
        let lower = p.to_ascii_lowercase();
        if aliases.iter().any(|a| a.eq_ignore_ascii_case(&lower)) {
            mods |= MOD_ALIAS;
            continue;
        }
        if let Some(m) = mod_bit(p) {
            mods |= m;
            continue;
        }
        if let Some(vk) = parse_key_name(p) {
            if key.is_some() {
                return Err(format!("一个组合里只能有一个主键: `{tok}`"));
            }
            key = Some(vk);
            continue;
        }
        // 允许 `+`/`-` 本身作为主键（例如 `ctrl--`、`ctrl-+`）
        if i == parts.len() - 1 {
            if let Some(vk) = parse_key_name(p) {
                key = Some(vk);
                continue;
            }
        }
        return Err(format!("未知键名 `{p}`（在 `{tok}` 中）"));
    }
    let vk = key.ok_or_else(|| format!("缺少主键: `{tok}`"))?;
    Ok(Chord { mods, vk, text: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_and_mods() {
        let k = parse_keyset_ctx("cx-h", &["cx".into()]).unwrap();
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].mods, MOD_ALIAS);
        assert_eq!(k[0].vk, 'H' as u16);

        let k = parse_keyset_ctx("cx-shift-a", &["cx".into()]).unwrap();
        assert_eq!(k[0].mods, MOD_ALIAS | MOD_SHIFT);

        let k = parse_keyset("shift-ctrl-left").unwrap();
        assert_eq!(k[0].mods, MOD_SHIFT | MOD_CTRL);
        assert_eq!(k[0].vk, 0x25);
    }

    #[test]
    fn sequences_and_repeat() {
        assert_eq!(parse_keyset("end enter").unwrap().len(), 2);
        assert_eq!(parse_keyset("down*5").unwrap().len(), 5);
        assert_eq!(parse_keyset("(ctrl-[ f)*5").unwrap().len(), 10);
    }

    #[test]
    fn cmd_maps_to_win() {
        let k = parse_keyset("cmd-a").unwrap();
        assert_eq!(k[0].mods, MOD_WIN);
        assert_eq!(k[0].vk, 'A' as u16);
    }

    #[test]
    fn errors() {
        assert!(parse_keyset("(left").is_err());
        assert!(parse_keyset("left*0").is_err());
        assert!(parse_keyset("nope-x").is_err());
    }
}
