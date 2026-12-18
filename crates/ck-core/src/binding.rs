//! 绑定模型 —— `BindingTagged` tagged enum，字段形状：
//! `Action / TapHold / ModTap / LongPress / Complex`，外加 `continue|block|pass_to_os` 指令。
use serde::ser::{Serialize, Serializer};
use serde_json::{json, Value};

use crate::action::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directive {
    /// 未命中时继续找下一层 / 继续等下一段
    Continue,
    /// 吞掉按键
    Block,
    /// 透传给系统
    PassToOs,
}

impl Directive {
    pub fn id(&self) -> &'static str {
        match self {
            Directive::Continue => "continue",
            Directive::Block => "block",
            Directive::PassToOs => "pass_to_os",
        }
    }
    pub fn parse(s: &str) -> Option<Directive> {
        match s {
            "continue" => Some(Directive::Continue),
            "block" => Some(Directive::Block),
            "pass_to_os" | "pass" => Some(Directive::PassToOs),
            _ => None,
        }
    }
}

pub const DEFAULT_TAP_MS: u32 = 200;
pub const DEFAULT_LONG_MS: u32 = 500;

#[derive(Debug, Clone, PartialEq)]
pub enum Binding {
    Action { action: Action },
    Directive { directive: Directive },
    /// 轻按 / 按住
    TapHold { tap: Action, hold: Action, threshold_ms: u32 },
    /// 短按 / 长按（长按在按住到阈值时触发）
    LongPress { short: Action, long: Action, threshold_ms: u32 },
    /// 轻按是动作，按住等于该键本身（`{"type":"mod_tap","tap":"tab"}`）
    ModTap { tap: Action, threshold_ms: u32 },
    /// 轻按 / 长按 / 双击三分支；`tap` 是没有命中长按/双击时的单次轻按分支
    Complex { tap: Action, hold: Action, double_tap: Action, threshold_ms: u32 },
}

impl Binding {
    pub fn parse(v: &Value, tap_ms: u32, long_ms: u32) -> Result<Binding, String> {
        match v {
            Value::String(s) => {
                if let Some(d) = Directive::parse(s) {
                    return Ok(Binding::Directive { directive: d });
                }
                Ok(Binding::Action { action: Action::parse(v)? })
            }
            Value::Object(map) => {
                let ty = map.get("type").and_then(|x| x.as_str());
                let act = |k: &str| -> Result<Action, String> {
                    map.get(k)
                        .ok_or_else(|| format!("绑定缺少字段 `{k}`"))
                        .and_then(Action::parse)
                };
                let threshold = |k: &str, default: u32| -> u32 {
                    map.get(k)
                        .and_then(|x| x.as_u64())
                        .map(|x| x as u32)
                        .unwrap_or(default)
                };
                match ty {
                    Some("tap_hold") => {
                        let tap = map.get("tap").map(Action::parse).transpose()?.unwrap_or(Action::Noop);
                        let hold = act("hold")?;
                        Ok(Binding::TapHold {
                            tap,
                            hold,
                            threshold_ms: threshold("threshold_ms", tap_ms).max(30),
                        })
                    }
                    Some("long_press") => {
                        let short = map
                            .get("short")
                            .map(Action::parse)
                            .transpose()?
                            .unwrap_or(Action::Noop);
                        let long = act("long")?;
                        Ok(Binding::LongPress {
                            short,
                            long,
                            threshold_ms: threshold("threshold_ms", long_ms).max(50),
                        })
                    }
                    Some("mod_tap") => {
                        let tap = map.get("tap").map(Action::parse).transpose()?.unwrap_or(Action::Noop);
                        Ok(Binding::ModTap {
                            tap,
                            threshold_ms: threshold("threshold_ms", tap_ms).max(30),
                        })
                    }
                    Some("complex") => {
                        let tap = map
                            .get("tap")
                            .map(Action::parse)
                            .transpose()?
                            .unwrap_or(Action::Noop);
                        let hold = map
                            .get("hold")
                            .map(Action::parse)
                            .transpose()?
                            .unwrap_or(Action::Noop);
                        let double_tap = map
                            .get("double_tap")
                            .map(Action::parse)
                            .transpose()?
                            .unwrap_or(Action::Noop);
                        Ok(Binding::Complex {
                            tap,
                            hold,
                            double_tap,
                            threshold_ms: threshold("threshold_ms", long_ms).max(50),
                        })
                    }
                    Some("action") => Ok(Binding::Action { action: Action::parse(v)? }),
                    Some(other) => Err(format!("未知绑定类型 `{other}`")),
                    None => {
                        // 兼容老写法：{"tap": .., "hold": ..}
                        if map.contains_key("tap") || map.contains_key("hold") {
                            let tap = map.get("tap").map(Action::parse).transpose()?.unwrap_or(Action::Noop);
                            let hold = map.get("hold").map(Action::parse).transpose()?.unwrap_or(Action::Noop);
                            return Ok(Binding::TapHold { tap, hold, threshold_ms: tap_ms });
                        }
                        Ok(Binding::Action { action: Action::parse(v)? })
                    }
                }
            }
            _ => Err("绑定必须是字符串或对象".into()),
        }
    }

    pub fn action(&self) -> Option<&Action> {
        match self {
            Binding::Action { action } => Some(action),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Binding::Action { action } => action.label(),
            Binding::Directive { directive } => match directive {
                Directive::Continue => "继续".into(),
                Directive::Block => "吞掉按键".into(),
                Directive::PassToOs => "透传给系统".into(),
            },
            Binding::TapHold { tap, hold, .. } => {
                format!("轻按 {} / 按住 {}", tap.label(), hold.label())
            }
            Binding::LongPress { short, long, .. } => {
                format!("短按 {} / 长按 {}", short.label(), long.label())
            }
            Binding::ModTap { tap, .. } => format!("轻按 {} / 按住是原键", tap.label()),
            Binding::Complex { hold, double_tap, .. } => {
                format!("按住 {} / 双击 {}", hold.label(), double_tap.label())
            }
        }
    }

    pub fn to_short(&self) -> Value {
        match self {
            Binding::Action { action } => action.to_short(),
            Binding::Directive { directive } => Value::String(directive.id().to_string()),
            Binding::TapHold { tap, hold, threshold_ms } => json!({
                "type": "tap_hold", "tap": tap.to_short(), "hold": hold.to_short(), "threshold_ms": threshold_ms
            }),
            Binding::LongPress { short, long, threshold_ms } => json!({
                "type": "long_press", "short": short.to_short(), "long": long.to_short(), "threshold_ms": threshold_ms
            }),
            Binding::ModTap { tap, threshold_ms } => json!({
                "type": "mod_tap", "tap": tap.to_short(), "threshold_ms": threshold_ms
            }),
            Binding::Complex { tap, hold, double_tap, threshold_ms } => json!({
                "type": "complex", "tap": tap.to_short(), "hold": hold.to_short(), "double_tap": double_tap.to_short(), "threshold_ms": threshold_ms
            }),
        }
    }
}

impl Serialize for Binding {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_short().serialize(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_binding_has_tap_branch() {
        // Complex 的三分支：tap / hold / double_tap。
        let v = json!({
            "type": "complex",
            "tap": "backspace",
            "hold": "ctrl-backspace",
            "double_tap": "delete"
        });
        let b = Binding::parse(&v, 200, 500).unwrap();
        match &b {
            Binding::Complex { tap, hold, double_tap, .. } => {
                assert_eq!(tap.to_short(), json!("backspace"));
                assert_eq!(hold.to_short(), json!("ctrl-backspace"));
                assert_eq!(double_tap.to_short(), json!("delete"));
            }
            other => panic!("unexpected binding: {other:?}"),
        }
        // 序列化后必须保留 tap，否则 UI 保存再读会丢分支
        let round = b.to_short();
        assert_eq!(round["tap"], json!("backspace"));
    }

    #[test]
    fn directives_and_temporal_bindings_parse() {
        assert_eq!(Binding::parse(&json!("block"), 200, 500).unwrap(), Binding::Directive { directive: Directive::Block });
        assert_eq!(Binding::parse(&json!("pass_to_os"), 200, 500).unwrap(), Binding::Directive { directive: Directive::PassToOs });
        assert!(matches!(
            Binding::parse(&json!({"type": "mod_tap", "tap": "tab"}), 200, 500).unwrap(),
            Binding::ModTap { .. }
        ));
        assert!(matches!(
            Binding::parse(&json!({"type": "long_press", "short": "backspace", "long": "ctrl-backspace"}), 200, 500).unwrap(),
            Binding::LongPress { .. }
        ));
    }
}
