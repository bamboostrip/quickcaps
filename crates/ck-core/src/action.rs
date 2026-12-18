//! 动作模型 —— 动作统一序列化为 tagged enum，`action` 字段决定具体类型：
//! `send_keys / clipboard_copy / clipboard_cut / clipboard_paste / clipboard_paste_plain /
//!  bind_window / activate_window / layer_push / layer_toggle / layer_swap / layer_pop /
//!  shell_action / hotstring / wrap_selected_text_with_chars / action_sequence / noop`
//!
//! 另外保留 2.x 的 49 个旧动作 id（加载配置时把这些降级成键序列），
//! 方便直接吃老配置。
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::keys::parse_keyset;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    // ── 3.0 原生动作 ──────────────────────────────
    SendInput { keys: String },
    Hotstring { text: String },
    ClipboardCopy { slot: String },
    ClipboardCut { slot: String },
    ClipboardPaste { slot: String },
    ClipboardPastePlain { slot: String },
    BindWindow { slot: String },
    ActivateWindow { slot: String },
    LayerPush { layer: String },
    LayerToggle { layer: String },
    LayerSwap { layer: String },
    LayerPop,
    Shell { command: String },
    Open { resource_path: String },
    WrapSelectedTextWithChars { chars: String },
    ActionSequence { actions: Vec<Action> },

    // ── 界面 / 系统 ──────────────────────────────
    ShowPreferences,
    ShowCheatSheet,
    EditKeymap,
    ShowAppInfo,
    ShowKeyboardMap,
    ShowCommandPad,
    Hidden,
    ToggleCapsLock,

    // ── 编辑动作（QuickCaps 2.x 遗留 id，仍然可用）──
    MoveUp { n: u32 },
    MoveDown { n: u32 },
    MoveLeft { n: u32 },
    MoveRight { n: u32 },
    MoveLeftWords { n: u32 },
    MoveRightWords { n: u32 },
    MoveToLineBeginning,
    MoveToLineEnd,
    MoveToPageBeginning,
    MoveToPageEnd,
    SelectUp { n: u32 },
    SelectDown { n: u32 },
    SelectLeft { n: u32 },
    SelectRight { n: u32 },
    SelectLeftWords { n: u32 },
    SelectRightWords { n: u32 },
    SelectToLineBeginning,
    SelectToLineEnd,
    SelectToPageBeginning,
    SelectToPageEnd,
    SelectCurrentWord,
    SelectCurrentLine,
    ForwardDelete,
    DeleteWordForward,
    DeleteWord,
    DeleteToLineBeginning,
    DeleteToLineEnd,
    DeleteToPageBeginning,
    DeleteToPageEnd,
    DeleteLine,
    DeleteAll,
    InsertLineBelow,
    ExtraClipboardCut,
    ExtraClipboardCopy,
    ExtraClipboardPaste,
    ExtraClipboardPastePlainText,

    Noop,
}

fn default_slot() -> String {
    "1".into()
}

impl Action {
    /// 稳定性门控（`config.action_gated_by_stability`）：这些动作默认关闭，
    /// 需要在配置顶部写 `"experimental_actions": true` 才会生效，
    /// 否则解析期降级为 `noop` 并产出 gate 错误。
    pub fn is_experimental(&self) -> bool {
        matches!(
            self,
            Action::Shell { .. }
                | Action::Open { .. }
                | Action::Hotstring { .. }
                | Action::WrapSelectedTextWithChars { .. }
                | Action::ActionSequence { .. }
        )
    }

    fn from_plain_id(id: &str) -> Option<Action> {
        use Action::*;
        Some(match id {
            "show_preferences" => ShowPreferences,
            "show_cheat_sheet" => ShowCheatSheet,
            "edit_keymap" => EditKeymap,
            "show_app_info" => ShowAppInfo,
            "show_keyboard_map" => ShowKeyboardMap,
            "show_command_pad" | "command_pad" => ShowCommandPad,
            "hidden" => Hidden,
            "toggle_caps_lock" => ToggleCapsLock,
            "move_to_line_beginning" => MoveToLineBeginning,
            "move_to_line_end" => MoveToLineEnd,
            "move_to_page_beginning" => MoveToPageBeginning,
            "move_to_page_end" => MoveToPageEnd,
            "select_to_line_beginning" => SelectToLineBeginning,
            "select_to_line_end" => SelectToLineEnd,
            "select_to_page_beginning" => SelectToPageBeginning,
            "select_to_page_end" => SelectToPageEnd,
            "select_current_word" => SelectCurrentWord,
            "select_current_line" => SelectCurrentLine,
            "forward_delete" => ForwardDelete,
            "delete_word_forward" => DeleteWordForward,
            "delete_word_backward" | "delete_word_back" | "delete_word" => DeleteWord,
            "delete_to_line_beginning" => DeleteToLineBeginning,
            "delete_to_line_end" => DeleteToLineEnd,
            "delete_to_page_beginning" => DeleteToPageBeginning,
            "delete_to_page_end" => DeleteToPageEnd,
            "delete_line" => DeleteLine,
            "delete_all" => DeleteAll,
            "insert_line_below" => InsertLineBelow,
            "extra_clipboard_cut" => ExtraClipboardCut,
            "extra_clipboard_copy" => ExtraClipboardCopy,
            "extra_clipboard_paste" => ExtraClipboardPaste,
            "extra_clipboard_paste_plain_text" => ExtraClipboardPastePlainText,
            "layer_pop" => LayerPop,
            "noop" | "Noop" | "None" => Noop,
            _ => return None,
        })
    }

    fn dir_action(id: &str, n: u32) -> Option<Action> {
        use Action::*;
        Some(match id {
            "move_up" => MoveUp { n },
            "move_down" => MoveDown { n },
            "move_left" => MoveLeft { n },
            "move_right" => MoveRight { n },
            "move_left_words" => MoveLeftWords { n },
            "move_right_words" => MoveRightWords { n },
            "select_up" => SelectUp { n },
            "select_down" => SelectDown { n },
            "select_left" => SelectLeft { n },
            "select_right" => SelectRight { n },
            "select_left_words" => SelectLeftWords { n },
            "select_right_words" => SelectRightWords { n },
            _ => return None,
        })
    }

    /// 是否是“动作 id”（而不是键序列）
    pub fn is_action_id(s: &str) -> bool {
        Self::from_plain_id(s).is_some()
            || Self::dir_action(s, 1).is_some()
            || matches!(
                s,
                // `send_key` 是 2.x 遗留 id，加载配置时降级为 KeyAction
                "send_key"
                    | "send_keys"
                    | "send_key_sequence"
                    | "key_sequence"
                    | "send_input"
                    | "shell_action"
                    | "shell"
                    | "open"
                    | "hotstring"
                    | "clipboard_copy"
                    | "clipboard_cut"
                    | "clipboard_paste"
                    | "clipboard_paste_plain"
                    | "clipboard_paste_plain_text"
                    | "bind_window"
                    | "activate_window"
                    | "layer_push"
                    | "layer_toggle"
                    | "layer_swap"
                    | "wrap_selected_text_with_chars"
                    | "action_sequence"
            )
    }

    /// 解析：字符串 / 对象（`{"action": "...", ...}` 或 `{"type": "...", ...}`）
    pub fn parse(v: &Value) -> Result<Action, String> {
        match v {
            Value::String(s) => Self::parse_str(s),
            Value::Object(map) => {
                let ty = map
                    .get("action")
                    .or_else(|| map.get("type"))
                    .and_then(|t| t.as_str())
                    .ok_or_else(|| "动作对象缺少 `action` 字段".to_string())?;
                let n = map.get("n").and_then(|x| x.as_u64()).unwrap_or(1) as u32;
                if let Some(a) = Self::dir_action(ty, n.max(1)) {
                    return Ok(a);
                }
                if let Some(a) = Self::from_plain_id(ty) {
                    return Ok(a);
                }
                let s = |k: &str| -> Result<String, String> {
                    map.get(k)
                        .and_then(|x| x.as_str())
                        .map(|x| x.to_string())
                        .ok_or_else(|| format!("动作 `{ty}` 缺少字段 `{k}`"))
                };
                let slot = |k: &str| -> String {
                    map.get(k)
                        .and_then(|x| x.as_str().map(|s| s.to_string()).or_else(|| x.as_u64().map(|n| n.to_string())))
                        .unwrap_or_else(default_slot)
                };
                let slot_any = |keys: &[&str]| -> String {
                    for k in keys {
                        if let Some(v) = map.get(*k) {
                            return v.as_str().map(|s| s.to_string())
                                .or_else(|| v.as_u64().map(|n| n.to_string()))
                                .unwrap_or_else(default_slot);
                        }
                    }
                    default_slot()
                };
                let str_any = |keys: &[&str]| -> Result<String, String> {
                    for k in keys {
                        if let Some(v) = map.get(*k).and_then(|x| x.as_str()) {
                            return Ok(v.to_string());
                        }
                    }
                    Err(format!("动作 `{ty}` 缺少字段 `{}`", keys[0]))
                };
                Ok(match ty {
                    // 2.x 遗留 send_key，降级为键序列
                    "send_key" | "send_keys" | "send_key_sequence" | "key_sequence"
                    | "send_input" => {
                        let keys = str_any(&["KeySet", "key_set", "keys"])?;
                        let times = map.get("Times").or_else(|| map.get("times"))
                            .and_then(|x| x.as_u64()).unwrap_or(1).max(1) as u32;
                        let keys = if times > 1 { format!("({keys})*{times}") } else { keys };
                        Action::SendInput { keys }
                    }
                    "hotstring" => Action::Hotstring { text: s("text")? },
                    "clipboard_copy" => {
                        Action::ClipboardCopy { slot: slot_any(&["slot", "ExtraClipboardId", "extra_clipboard_id"]) }
                    }
                    "clipboard_cut" => {
                        Action::ClipboardCut { slot: slot_any(&["slot", "ExtraClipboardId", "extra_clipboard_id"]) }
                    }
                    "clipboard_paste" => {
                        Action::ClipboardPaste { slot: slot_any(&["slot", "ExtraClipboardId", "extra_clipboard_id"]) }
                    }
                    "clipboard_paste_plain" | "clipboard_paste_plain_text" => {
                        Action::ClipboardPastePlain { slot: slot_any(&["slot", "ExtraClipboardId", "extra_clipboard_id"]) }
                    }
                    "bind_window" => {
                        Action::BindWindow { slot: slot_any(&["slot", "WinBindId", "win_bind_id"]) }
                    }
                    "activate_window" => {
                        Action::ActivateWindow { slot: slot_any(&["slot", "WinBindId", "win_bind_id"]) }
                    }
                    "layer_push" => Action::LayerPush { layer: slot("target") },
                    "layer_toggle" => Action::LayerToggle { layer: slot("target") },
                    "layer_swap" => Action::LayerSwap { layer: slot("target") },
                    "layer_pop" => Action::LayerPop,
                    "shell_action" | "shell" => Action::Shell {
                        command: str_any(&["command", "ResourcePath", "resource_path"])?,
                    },
                    "open" => Action::Open {
                        resource_path: str_any(&["ResourcePath", "resource_path", "command"])?,
                    },
                    "wrap_selected_text_with_chars" | "wrap" => {
                        Action::WrapSelectedTextWithChars {
                            chars: str_any(&[
                                "chars",
                                "CharsToWrapSelectedTextWith",
                                "chars_to_wrap_selected_text_with",
                            ])?,
                        }
                    }
                    "action_sequence" => {
                        let arr = map
                            .get("actions")
                            .and_then(|x| x.as_array())
                            .ok_or_else(|| "`action_sequence` 缺少 `actions` 数组".to_string())?;
                        let actions = arr.iter().map(Action::parse).collect::<Result<Vec<_>, _>>()?;
                        Action::ActionSequence { actions }
                    }
                    other => return Err(format!("未知动作类型 `{other}`")),
                })
            }
            _ => Err("动作必须是字符串或对象".into()),
        }
    }

    fn parse_str(s: &str) -> Result<Action, String> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(Action::Noop);
        }
        if let Some(rest) = s.strip_prefix("shell:") {
            return Ok(Action::Shell { command: rest.to_string() });
        }
        if let Some(rest) = s.strip_prefix("hotstring:") {
            return Ok(Action::Hotstring { text: rest.to_string() });
        }
        if let Some(rest) = s.strip_prefix("type:") {
            return Ok(Action::Hotstring { text: rest.to_string() });
        }
        if s == "layer:pop" || s == "layer_pop" {
            return Ok(Action::LayerPop);
        }
        if let Some(a) = Self::from_plain_id(s) {
            return Ok(a);
        }
        if let Some(a) = Self::dir_action(s, 1) {
            return Ok(a);
        }
        if let Some((head, tail)) = s.rsplit_once('*') {
            if let Ok(n) = tail.parse::<u32>() {
                if let Some(a) = Self::dir_action(head, n.max(1)) {
                    return Ok(a);
                }
            }
        }
        match parse_keyset(s) {
            Ok(_) => Ok(Action::SendInput { keys: s.to_string() }),
            Err(e) => Err(format!("无法识别的动作 `{s}`: {e}")),
        }
    }

    /// 紧凑 JSON（写回 keymap 用）
    pub fn to_short(&self) -> Value {
        use Action::*;
        fn rep(id: &str, n: u32) -> Value {
            Value::String(if n <= 1 { id.to_string() } else { format!("{id}*{n}") })
        }
        match self {
            SendInput { keys } => Value::String(keys.clone()),
            Hotstring { text } => json!({"action": "hotstring", "text": text}),
            MoveUp { n } => rep("move_up", *n),
            MoveDown { n } => rep("move_down", *n),
            MoveLeft { n } => rep("move_left", *n),
            MoveRight { n } => rep("move_right", *n),
            MoveLeftWords { n } => rep("move_left_words", *n),
            MoveRightWords { n } => rep("move_right_words", *n),
            SelectUp { n } => rep("select_up", *n),
            SelectDown { n } => rep("select_down", *n),
            SelectLeft { n } => rep("select_left", *n),
            SelectRight { n } => rep("select_right", *n),
            SelectLeftWords { n } => rep("select_left_words", *n),
            SelectRightWords { n } => rep("select_right_words", *n),
            WrapSelectedTextWithChars { chars } => {
                json!({"action": "wrap_selected_text_with_chars", "chars": chars})
            }
            Shell { command } => json!({"action": "shell_action", "command": command}),
            Open { resource_path } => json!({"action": "open", "ResourcePath": resource_path}),
            LayerPush { layer } => json!({"action": "layer_push", "target": layer}),
            LayerToggle { layer } => json!({"action": "layer_toggle", "target": layer}),
            LayerSwap { layer } => json!({"action": "layer_swap", "target": layer}),
            LayerPop => Value::String("layer_pop".into()),
            BindWindow { slot } => json!({"action": "bind_window", "slot": slot}),
            ActivateWindow { slot } => json!({"action": "activate_window", "slot": slot}),
            ClipboardCopy { slot } => json!({"action": "clipboard_copy", "slot": slot}),
            ClipboardCut { slot } => json!({"action": "clipboard_cut", "slot": slot}),
            ClipboardPaste { slot } => json!({"action": "clipboard_paste", "slot": slot}),
            ClipboardPastePlain { slot } => json!({"action": "clipboard_paste_plain", "slot": slot}),
            ActionSequence { actions } => json!({
                "action": "action_sequence",
                "actions": actions.iter().map(|a| a.to_short()).collect::<Vec<_>>()
            }),
            other => Value::String(other.id()),
        }
    }

    pub fn id(&self) -> String {
        use Action::*;
        let s = match self {
            ShowPreferences => "show_preferences",
            ShowCheatSheet => "show_cheat_sheet",
            EditKeymap => "edit_keymap",
            ShowAppInfo => "show_app_info",
            ShowKeyboardMap => "show_keyboard_map",
            ShowCommandPad => "show_command_pad",
            Hidden => "hidden",
            ToggleCapsLock => "toggle_caps_lock",
            SendInput { .. } => "send_key_sequence",
            Hotstring { .. } => "hotstring",
            ClipboardCopy { .. } => "clipboard_copy",
            ClipboardCut { .. } => "clipboard_cut",
            ClipboardPaste { .. } => "clipboard_paste",
            ClipboardPastePlain { .. } => "clipboard_paste_plain",
            BindWindow { .. } => "bind_window",
            ActivateWindow { .. } => "activate_window",
            LayerPush { .. } => "layer_push",
            LayerToggle { .. } => "layer_toggle",
            LayerSwap { .. } => "layer_swap",
            LayerPop => "layer_pop",
            Shell { .. } => "shell_action",
            Open { .. } => "open",
            WrapSelectedTextWithChars { .. } => "wrap_selected_text_with_chars",
            ActionSequence { .. } => "action_sequence",
            Noop => "noop",
            MoveUp { .. } => "move_up",
            MoveDown { .. } => "move_down",
            MoveLeft { .. } => "move_left",
            MoveRight { .. } => "move_right",
            MoveLeftWords { .. } => "move_left_words",
            MoveRightWords { .. } => "move_right_words",
            MoveToLineBeginning => "move_to_line_beginning",
            MoveToLineEnd => "move_to_line_end",
            MoveToPageBeginning => "move_to_page_beginning",
            MoveToPageEnd => "move_to_page_end",
            SelectUp { .. } => "select_up",
            SelectDown { .. } => "select_down",
            SelectLeft { .. } => "select_left",
            SelectRight { .. } => "select_right",
            SelectLeftWords { .. } => "select_left_words",
            SelectRightWords { .. } => "select_right_words",
            SelectToLineBeginning => "select_to_line_beginning",
            SelectToLineEnd => "select_to_line_end",
            SelectToPageBeginning => "select_to_page_beginning",
            SelectToPageEnd => "select_to_page_end",
            SelectCurrentWord => "select_current_word",
            SelectCurrentLine => "select_current_line",
            ForwardDelete => "forward_delete",
            DeleteWordForward => "delete_word_forward",
            DeleteWord => "delete_word",
            DeleteToLineBeginning => "delete_to_line_beginning",
            DeleteToLineEnd => "delete_to_line_end",
            DeleteToPageBeginning => "delete_to_page_beginning",
            DeleteToPageEnd => "delete_to_page_end",
            DeleteLine => "delete_line",
            DeleteAll => "delete_all",
            InsertLineBelow => "insert_line_below",
            ExtraClipboardCut => "extra_clipboard_cut",
            ExtraClipboardCopy => "extra_clipboard_copy",
            ExtraClipboardPaste => "extra_clipboard_paste",
            ExtraClipboardPastePlainText => "extra_clipboard_paste_plain_text",
        };
        s.to_string()
    }

    pub fn label(&self) -> String {
        match self {
            Action::Shell { command } => format!("运行: {command}"),
            Action::Open { resource_path } => format!("打开: {resource_path}"),
            Action::Hotstring { text } => format!("输入: {text}"),
            Action::SendInput { keys } => format!("发送按键: {keys}"),
            Action::LayerPush { layer } => format!("进入层 {layer}"),
            Action::LayerToggle { layer } => format!("切换层 {layer}"),
            Action::LayerSwap { layer } => format!("替换层 {layer}"),
            Action::BindWindow { slot } => format!("绑定窗口到槽位 {slot}"),
            Action::ActivateWindow { slot } => format!("激活窗口槽位 {slot}"),
            Action::ClipboardCopy { slot } => format!("复制到槽位 {slot}"),
            Action::ClipboardCut { slot } => format!("剪切到槽位 {slot}"),
            Action::ClipboardPaste { slot } => format!("粘贴槽位 {slot}"),
            Action::ClipboardPastePlain { slot } => format!("无格式粘贴槽位 {slot}"),
            Action::WrapSelectedTextWithChars { chars } => format!("用 {chars} 包裹选区"),
            Action::ActionSequence { actions } => format!("动作序列（{} 个）", actions.len()),
            other => other.id(),
        }
    }

    pub fn is_passthrough(&self) -> bool {
        matches!(self, Action::Noop | Action::Hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn real_schema_actions() {
        assert_eq!(
            Action::parse(&json!({"action": "clipboard_copy", "slot": "2"})).unwrap(),
            Action::ClipboardCopy { slot: "2".into() }
        );
        assert_eq!(
            Action::parse(&json!({"action": "send_keys", "keys": "ctrl-a"})).unwrap(),
            Action::SendInput { keys: "ctrl-a".into() }
        );
        assert_eq!(
            Action::parse(&json!({"action": "layer_push", "target": "showcase"})).unwrap(),
            Action::LayerPush { layer: "showcase".into() }
        );
        assert_eq!(
            Action::parse(&json!({"action": "shell_action", "command": "start https://quickcaps.com"}))
                .unwrap(),
            Action::Shell { command: "start https://quickcaps.com".into() }
        );
        assert_eq!(Action::parse(&json!("noop")).unwrap(), Action::Noop);
        assert_eq!(
            Action::parse(&json!("ctrl-left")).unwrap(),
            Action::SendInput { keys: "ctrl-left".into() }
        );
        // 2.x 遗留 send_key → 降级为 SendInput（等价于 KeyAction）
        assert_eq!(
            Action::parse(&json!({"action": "send_key", "KeySet": "ctrl-a"})).unwrap(),
            Action::SendInput { keys: "ctrl-a".into() }
        );
        assert!(Action::is_action_id("send_key"));
    }

    #[test]
    fn legacy_ids_still_work() {
        assert_eq!(Action::parse(&json!("move_left")).unwrap(), Action::MoveLeft { n: 1 });
        assert_eq!(Action::parse(&json!("delete_line")).unwrap(), Action::DeleteLine);
    }
}
