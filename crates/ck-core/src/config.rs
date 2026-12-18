//! `keymap.jsonc` 模型 —— 字段名与默认模板、schema 保持一致：
//!
//! ```jsonc
//! {
//!   "$schema": "...", "version": "1.0",
//!   "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
//!   "vars": { "apps_terminal": ["windowsterminal.exe"] },
//!   "layers": [{
//!     "id": "quickcaps_1_0_win", "name": "QuickCaps 1.0 (Windows)",
//!     "activation": { "type": "base" }, "on_miss": "pass_to_os", "enabled": true,
//!     "bindings": { "cx-h": "shift-ctrl-left", "cx-m>": { "j": "..." } }
//!   }]
//! }
//! ```
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::action::Action;
use crate::binding::{Binding, Directive};
use crate::keys::{parse_key_name, parse_keyset_ctx, Chord};

/// keymap schema 版本（默认模板 `"version": "1.0"`）。
pub const KEYMAP_VERSION_MAJOR: u32 = 1;
pub const KEYMAP_VERSION_MINOR: u32 = 0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerActivationType {
    /// 基础层（始终可用）
    Base,
    /// 只有 layer_push 才生效
    #[default]
    Manual,
    /// 前台进程匹配时自动生效
    AutoApp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LayerActivation {
    #[serde(rename = "type")]
    pub kind: LayerActivationType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bundle_ids: Vec<String>,
}

/// `on_miss` 三种取值：`continue` / `block` / `pass_to_os`
pub type OnMiss = Directive;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomModifier {
    /// keyset 里使用的前缀别名，例如 `cx`
    pub alias: String,
    /// 绑定的物理键名；缺省时用 custom_modifiers 的 map key（如 `caps`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_key: Option<String>,
    /// 轻按该键时执行的动作
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tap: Option<Action>,
}

impl CustomModifier {
    pub fn physical_vk(&self) -> Option<u16> {
        self.physical_key
            .as_deref()
            .and_then(parse_key_name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WhenClause {
    pub apps: Vec<String>,
    pub action: Option<Action>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BindingEntry {
    /// 原始写法（保留给 UI / 菜单显示）
    pub keys: String,
    pub chords: Vec<Chord>,
    pub binding: Binding,
    pub label: Option<String>,
    pub when: Option<WhenClause>,
}

impl BindingEntry {
    pub fn is_prefix_of(&self, other: &BindingEntry) -> bool {
        self.chords.len() < other.chords.len() && other.chords[..self.chords.len()] == self.chords[..]
    }
    pub fn label(&self) -> String {
        self.label.clone().unwrap_or_else(|| self.binding.label())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub activation: LayerActivation,
    pub on_miss: OnMiss,
    pub enabled: bool,
    pub bindings: Vec<BindingEntry>,
}

impl Layer {
    pub fn find(&self, keys: &str) -> Option<&BindingEntry> {
        self.bindings.iter().find(|b| b.keys.eq_ignore_ascii_case(keys))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeneralConfig {
    pub key_sequence_timeout_ms: u32,
    pub experimental_actions: bool,
    /// 别名修饰键的 tap 判定阈值
    pub tap_timeout_ms: u32,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            key_sequence_timeout_ms: 1200,
            experimental_actions: false,
            tap_timeout_ms: 250,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeymapConfig {
    pub schema: Option<String>,
    pub version: String,
    pub general: GeneralConfig,
    /// 顶层 items（3.x 主要作为兼容/展示字段）
    pub items: Vec<Value>,
    /// 上次可用配置，坏配置时回滚
    pub last_good_user_keymap: Option<Value>,
    pub custom_modifiers: BTreeMap<String, CustomModifier>,
    pub vars: BTreeMap<String, Value>,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigError {
    pub message: String,
    pub location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// i18n `config.key_suggestion.*`（共 15 项）：
    /// 错误附带的修复建议文案，例如把 `cmd` 建议成 `win` / `super`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

impl ConfigError {
    pub fn new(message: String, location: String, code: Option<String>) -> Self {
        Self { message, location, code, suggestion: None }
    }
    pub fn with_suggestion(mut self, s: impl Into<String>) -> Self {
        self.suggestion = Some(s.into());
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParseOutcome {
    pub config: Option<KeymapConfig>,
    pub errors: Vec<ConfigError>,
}

impl KeymapConfig {
    /// 按物理 VK 找别名修饰键；`custom_modifiers` 可以配置不止一个。
    pub fn alias_for_vk(&self, vk: u16) -> Option<CustomModifier> {
        self.custom_modifiers
            .values()
            .find(|m| m.physical_vk() == Some(vk))
            .cloned()
    }

    pub fn aliases(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .custom_modifiers
            .values()
            .map(|m| m.alias.to_ascii_lowercase())
            .filter(|a| !a.is_empty())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// 解析 jsonc（允许注释与尾逗号）
    pub fn parse(text: &str) -> ParseOutcome {
        let mut out = ParseOutcome::default();
        let root: Value = match jsonc_parse(text) {
            Ok(v) => v,
            Err(e) => {
                out.errors.push(ConfigError {
                    message: format!("JSON 解析失败: {e}"),
                    location: "keymap.jsonc".into(),
                    code: Some("json".into()),
                suggestion: None, });
                return out;
            }
        };
        if !root.is_object() {
            out.errors.push(ConfigError {
                message: "Config must be an object".into(),
                location: "keymap.jsonc".into(),
                code: Some("config_object".into()),
            suggestion: None, });
            return out;
        }

        // i18n `config.duplicate_key`：
        // serde_json 会静默覆盖重复键，因此在原始文本层扫描并报 warning。
        for (path, key, line) in detect_duplicate_keys(text) {
            out.errors.push(ConfigError {
                message: format!(
                    "Duplicate key `{key}` at {path}:{line}; later value overrides earlier one."
                ),
                location: format!("{path}.{key}"),
                code: Some("duplicate_key".into()),
            suggestion: None, });
        }

        let version = root
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0")
            .to_string();
        // 版本校验：
        // major 不匹配 = 不支持（硬错误），minor 不匹配 = 警告。
        let parse_ver = |s: &str| -> Option<(u32, u32)> {
            let mut it = s.split('.');
            let major = it.next()?.parse().ok()?;
            let minor = it.next().unwrap_or("0").parse().ok()?;
            Some((major, minor))
        };
        if let Some((got_major, got_minor)) = parse_ver(&version) {
            if got_major != KEYMAP_VERSION_MAJOR {
                out.errors.push(ConfigError {
                    message: format!(
                        "Unsupported config version `{version}`. Expected major version `{KEYMAP_VERSION_MAJOR}`."
                    ),
                    location: "version".into(),
                    code: Some("version_major_mismatch".into()),
                suggestion: None, });
            } else if got_minor != KEYMAP_VERSION_MINOR {
                out.errors.push(ConfigError {
                    message: format!(
                        "Config version `{version}` minor differs from `{KEYMAP_VERSION_MAJOR}.{KEYMAP_VERSION_MINOR}`."
                    ),
                    location: "version".into(),
                    code: Some("version_minor_mismatch".into()),
                suggestion: None, });
            }
        }

        let mut cfg = KeymapConfig {
            schema: root.get("$schema").and_then(|v| v.as_str()).map(|s| s.to_string()),
            version,
            general: GeneralConfig::default(),
            items: root.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default(),
            last_good_user_keymap: root.get("last_good_user_keymap").cloned(),
            custom_modifiers: BTreeMap::new(),
            vars: BTreeMap::new(),
            layers: Vec::new(),
        };

        if let Some(g) = root.get("general") {
            if let Some(n) = g.get("key_sequence_timeout_ms").and_then(|x| x.as_u64()) {
                cfg.general.key_sequence_timeout_ms = (n as u32).max(100);
            }
            if let Some(b) = g.get("experimental_actions").and_then(|x| x.as_bool()) {
                cfg.general.experimental_actions = b;
            }
            if let Some(n) = g.get("tap_timeout_ms").and_then(|x| x.as_u64()) {
                cfg.general.tap_timeout_ms = (n as u32).max(50);
            }
        }

        // vars（用于 when.apps 的 $ref）
        if let Some(vars) = root.get("vars").and_then(|v| v.as_object()) {
            for (k, v) in vars {
                cfg.vars.insert(k.clone(), v.clone());
            }
        }

        // custom_modifiers
        if let Some(cm) = root.get("custom_modifiers").and_then(|v| v.as_object()) {
            for (key, spec) in cm {
                let alias = spec
                    .get("alias")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_else(|| key.to_ascii_lowercase());
                let tap = match spec.get("tap") {
                    Some(v) => match Action::parse(v) {
                        Ok(a) => Some(gate_action(
                            a,
                            cfg.general.experimental_actions,
                            &format!("custom_modifiers.{key}.tap"),
                            &mut out.errors,
                        )),
                        Err(e) => {
                            out.errors.push(ConfigError {
                                message: e,
                                location: format!("custom_modifiers.{key}.tap"),
                                code: Some("action".into()),
                            suggestion: None, });
                            None
                        }
                    },
                    None => None,
                };
                let physical_key = spec
                    .get("physical_key")
                    .or_else(|| spec.get("key"))
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_else(|| key.to_ascii_lowercase());
                cfg.custom_modifiers.insert(
                    key.clone(),
                    CustomModifier { alias, physical_key: Some(physical_key), tap },
                );
            }
        }

        let aliases = cfg.aliases();

        // layers
        let Some(layers) = root.get("layers").and_then(|v| v.as_array()) else {
            out.errors.push(ConfigError {
                message: "layers must be an array".into(),
                location: "layers".into(),
                code: Some("layers_array".into()),
            suggestion: None, });
            out.config = Some(KeymapConfig {
                layers: Vec::new(),
                ..cfg
            });
            return out;
        };

        for (li, raw) in layers.iter().enumerate() {
            let id = raw
                .get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("layer{li}"));
            let name = raw
                .get("name")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| id.clone());
            let enabled = raw.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true);

            let activation = match raw.get("activation") {
                Some(a) => {
                    let kind = match a.get("type").and_then(|x| x.as_str()) {
                        Some("base") => LayerActivationType::Base,
                        Some("auto_app") => LayerActivationType::AutoApp,
                        Some("manual") | None => LayerActivationType::Manual,
                        Some(other) => {
                            out.errors.push(ConfigError {
                                message: format!("未知的 activation 类型 `{other}`，按 manual 处理"),
                                location: format!("layers[{li}].activation"),
                                code: Some("activation".into()),
                            suggestion: None, });
                            LayerActivationType::Manual
                        }
                    };
                    let apps = resolve_string_list(&cfg.vars, a.get("apps"));
                    let bundle_ids = resolve_string_list(&cfg.vars, a.get("bundle_ids"));
                    LayerActivation { kind, apps, bundle_ids }
                }
                None => LayerActivation::default(),
            };

            let on_miss = match raw.get("on_miss").and_then(|x| x.as_str()) {
                Some(s) => Directive::parse(s).unwrap_or_else(|| {
                    out.errors.push(ConfigError {
                        message: format!("未知的 on_miss `{s}`，按 pass_to_os 处理"),
                        location: format!("layers[{li}].on_miss"),
                        code: Some("on_miss".into()),
                    suggestion: None, });
                    Directive::PassToOs
                }),
                None => Directive::PassToOs,
            };

            let mut bindings = Vec::new();
            match raw.get("bindings") {
                Some(Value::Object(map)) => {
                    walk_bindings(
                        "",
                        map,
                        &mut bindings,
                        &aliases,
                        cfg.general.tap_timeout_ms,
                        &cfg.vars,
                        cfg.general.experimental_actions,
                        &mut out.errors,
                        &format!("layers[{li}].bindings"),
                    );
                }
                None => {}
                Some(_) => out.errors.push(ConfigError {
                    message: "`bindings` 必须是对象".into(),
                    location: format!("layers[{li}].bindings"),
                    code: Some("bindings_object".into()),
                suggestion: None, }),
            }

            cfg.layers.push(Layer {
                id,
                name,
                activation,
                on_miss,
                enabled,
                bindings,
            });
        }

        // 校验：叶子 vs 前缀冲突
        for (li, layer) in cfg.layers.iter().enumerate() {
            for (i, a) in layer.bindings.iter().enumerate() {
                for (j, b) in layer.bindings.iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    if a.is_prefix_of(b) {
                        out.errors.push(ConfigError {
                            message: format!(
                                "`{}` is both a binding and a prefix of sequence `{}` \
                                 (a key may be a leaf OR a sequence prefix, not both)",
                                a.keys, b.keys
                            ),
                            location: format!("layers[{li}].bindings.{}", a.keys),
                            code: Some("sequence_prefix_conflict".into()),
                        suggestion: None, });
                    }
                }
                // 指令不能作为多键序列的终点
                if a.chords.len() > 1 {
                    if let Binding::Directive { directive } = &a.binding {
                        out.errors.push(ConfigError {
                            message: format!(
                                "a directive ({}) cannot terminate a multi-key sequence",
                                directive.id()
                            ),
                            location: format!("layers[{li}].bindings.{}", a.keys),
                            code: Some("directive_sequence_leaf".into()),
                        suggestion: None, });
                    }
                }
            }
        }

        // `config.*` 警告文案：
        // custom_modifier_shadows_os / custom_modifier_no_temporal / base_layer_block
        let os_modifiers = ["caps", "shift", "ctrl", "control", "alt", "opt", "option", "win", "super", "cmd", "meta"];
        for key in cfg.custom_modifiers.keys() {
            // 只看显式写的 physical_key/key（默认模板的 map key 本身就是 caps，不算遮蔽）
            let raw_spec = root.get("custom_modifiers").and_then(|v| v.get(key));
            let explicit_physical = raw_spec
                .and_then(|v| v.get("physical_key").or_else(|| v.get("key")))
                .and_then(|v| v.as_str());
            let physical = explicit_physical
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            if os_modifiers.contains(&physical.as_str()) {
                out.errors.push(ConfigError {
                    message: format!(
                        "custom_modifiers key `{physical}` shadows a built-in OS modifier; \
                         OS modifiers are handled by hardware flags, so this declaration will have no effect."
                    ),
                    location: format!("custom_modifiers.{key}"),
                    code: Some("custom_modifier_shadows_os".into()),
                suggestion: None, });
            }
            // `custom_modifier_no_temporal` / `custom_modifier_key_only` 警告：
            // tap 不支持时序绑定；对象型用 no_temporal，纯 key-only 字符串形式用 _key_only。
            if let Some(tap_val) = root
                .get("custom_modifiers")
                .and_then(|v| v.get(key))
                .and_then(|v| v.get("tap"))
            {
                let (code, matched) = match tap_val {
                    Value::Object(tap_obj) => {
                        let ty = tap_obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        (Some("custom_modifier_no_temporal"), matches!(ty, "tap_hold" | "mod_tap" | "long_press" | "complex"))
                    }
                    Value::String(s) => {
                        // key-only 形式：tap 值本身看起来是时序绑定名
                        let low = s.to_ascii_lowercase();
                        (Some("custom_modifier_no_temporal_key_only"),
                         matches!(low.as_str(), "tap_hold" | "mod_tap" | "long_press" | "complex"))
                    }
                    _ => (None, false),
                };
                if matched {
                    out.errors.push(ConfigError {
                        message: format!(
                            "custom_modifier `{key}` tap cannot use temporal bindings \
                             (mod_tap / tap_hold / long_press); only single actions are allowed."
                        ),
                        location: format!("custom_modifiers.{key}.tap"),
                        code: Some(code.unwrap().into()),
                        suggestion: None,
                    });
                }
            }
        }
        for (li, layer) in cfg.layers.iter().enumerate() {
            if layer.activation.kind == LayerActivationType::Base
                && layer.on_miss == Directive::Block
            {
                out.errors.push(ConfigError {
                    message: "base layer cannot use `block` as on_miss; it would swallow all keys".into(),
                    location: format!("layers[{li}].on_miss"),
                    code: Some("base_layer_block".into()),
                suggestion: None, });
            }
        }

        if cfg.layers.is_empty() {
            out.errors.push(ConfigError {
                message: "没有可用的层，已载入内置默认方案".into(),
                location: "layers".into(),
                code: Some("no_layers".into()),
            suggestion: None, });
            let fallback = KeymapConfig::parse(DEFAULT_KEYMAP_JSONC);
            if let Some(f) = fallback.config {
                return ParseOutcome {
                    config: Some(KeymapConfig {
                        general: cfg.general.clone(),
                        ..f
                    }),
                    errors: out.errors,
                };
            }
        }

        out.config = Some(cfg);
        out
    }

    pub fn base_layer(&self) -> Option<&Layer> {
        self.layers
            .iter()
            .find(|l| l.activation.kind == LayerActivationType::Base)
            .or_else(|| self.layers.first())
    }

    pub fn layer(&self, name_or_id: &str) -> Option<&Layer> {
        self.layers
            .iter()
            .find(|l| l.name == name_or_id || l.id == name_or_id)
    }

    pub fn find_binding(&self, layer: &str, keys: &str) -> Option<&BindingEntry> {
        self.layer(layer).and_then(|l| l.find(keys))
    }

    pub fn to_json(&self) -> Value {
        let mut layers = Vec::new();
        for l in &self.layers {
            let mut map = serde_json::Map::new();
            map.insert("id".into(), Value::String(l.id.clone()));
            map.insert("name".into(), Value::String(l.name.clone()));
            map.insert("type".into(), Value::String(
                match l.activation.kind {
                    LayerActivationType::Base => "base",
                    LayerActivationType::Manual => "manual",
                    LayerActivationType::AutoApp => "auto_app",
                }
                .into(),
            ));
            map.insert("apps".into(), serde_json::json!(l.activation.apps));
            map.insert("on_miss".into(), Value::String(l.on_miss.id().into()));
            map.insert("enabled".into(), Value::Bool(l.enabled));
            let items: Vec<Value> = l
                .bindings
                .iter()
                .map(|b| {
                    serde_json::json!({
                        "keys": b.keys,
                        "action": b.binding.to_short(),
                        "label": b.label,
                        "is_sequence": b.chords.len() > 1,
                    })
                })
                .collect();
            map.insert("items".into(), Value::Array(items));
            layers.push(Value::Object(map));
        }
        serde_json::json!({
            "version": self.version,
            // 写出的键名就是 `$schema`（默认模板首行）
            "$schema": self.schema,
            "general": {
                "key_sequence_timeout_ms": self.general.key_sequence_timeout_ms,
                "experimental_actions": self.general.experimental_actions,
                "tap_timeout_ms": self.general.tap_timeout_ms,
            },
            "custom_modifiers": self.custom_modifiers,
            "items": self.items,
            "last_good_user_keymap": self.last_good_user_keymap,
            "layers": layers,
        })
    }

    pub fn to_jsonc(&self) -> String {
        serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| "{}".into())
    }
}

/// 在原始 jsonc 文本层检测 bindings 对象内的重复键（serde_json 会静默覆盖）。
/// 用花括号栈标记"当前是否位于某个 bindings 对象的直接子层"，只在该层记录 key，
/// 嵌套对象（如 {"j": {"action":...}}）内部的 key 不算重复。
/// 返回 (location path, key, line)。
fn detect_duplicate_keys(text: &str) -> Vec<(String, String, usize)> {
    let stripped = strip_jsonc(text);
    let chars: Vec<char> = stripped.chars().collect();
    let mut out = Vec::new();
    // 栈元素：该层是否是 bindings 对象；对应已见过的 key
    let mut stack: Vec<(bool, std::collections::HashSet<String>)> = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut expect_bindings = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' { line += 1; i += 1; continue; }
        match c {
            '{' => {
                let is_bindings = expect_bindings;
                expect_bindings = false;
                stack.push((is_bindings, std::collections::HashSet::new()));
                i += 1;
            }
            '}' => { stack.pop(); i += 1; }
            '"' => {
                let start = i + 1;
                let mut j = start;
                let mut escaped = false;
                while j < chars.len() {
                    if escaped { escaped = false; j += 1; continue; }
                    if chars[j] == '\\' { escaped = true; j += 1; continue; }
                    if chars[j] == '"' { break; }
                    j += 1;
                }
                let key: String = chars[start..j.min(chars.len())].iter().collect();
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_whitespace() && chars[k] != '\n' { k += 1; }
                let is_key = k < chars.len() && chars[k] == ':';
                if is_key && key == "bindings" {
                    expect_bindings = true;
                } else if is_key {
                    // 只在 bindings 对象的直接子层（栈顶是 bindings）记录
                    if let Some((true, seen)) = stack.last_mut() {
                        if !seen.insert(key.clone()) {
                            out.push(("bindings".into(), key, line));
                        }
                    }
                }
                i = j.saturating_add(1);
            }
            _ => i += 1,
        }
    }
    out
}

/// 把键位 DSL 错误文案映射到 `config.key_error.*` 错误码：trailing_hyphen /
/// empty_combo / invalid_modifier / duplicate_modifier / empty。
fn key_error_code(msg: &str) -> &'static str {
    if msg.contains("trailing hyphen") || msg.contains("结尾") {
        "trailing_hyphen"
    } else if msg.contains("空键序列") {
        // config.key_error.empty
        "empty"
    } else if msg.contains("键名为空") || msg.contains("empty") {
        "empty_combo"
    } else if msg.contains("未知键名") || msg.contains("invalid key") {
        "invalid_key"
    } else if msg.contains("修饰") || msg.contains("modifier") {
        "invalid_modifier"
    } else if msg.contains("只能有一个主键") || msg.contains("duplicate") {
        "duplicate_modifier"
    } else if msg.contains("括号") || msg.contains("parenthes") {
        "empty_combo"
    } else {
        "key_validation"
    }
}

/// i18n `config.key_suggestion.*` 修复建议（共 15 项）。
/// 根据错误文案与输入键位生成一条建议，纯提示、不影响解析结果。
fn key_suggestion(msg: &str, keys: &str) -> Option<String> {
    let lower = keys.to_ascii_lowercase();
    if msg.contains("未知键名") || msg.contains("invalid key") {
        // 常见 macOS/别名写法 → Windows 对应
        if lower.contains("cmd") || lower.contains("super") || lower.contains("meta") {
            return Some("use_super_or_cmd / use_super_or_win: Windows 用 `win`，macOS 用 `cmd`/`super`".into());
        }
        if lower.contains("shift") && lower.contains('-') {
            return Some("use_shift_combo: 组合键用 `shift-<key>` 写法".into());
        }
        if lower.contains("ctrl") || lower.contains("control") {
            return Some("use_ctrl: 用 `ctrl` 表示 Control".into());
        }
        if lower.contains("opt") || lower.contains("option") {
            return Some("use_alt_or_opt: 用 `alt` 或 `opt`".into());
        }
        if lower.contains("delete") {
            return Some("use_delete_or_backspace: 检查 `delete` / `backspace` 拼写".into());
        }
        if lower.contains("`") {
            return Some("use_backtick_literal: 用 `grave` 或 `backtick` 表示反引号".into());
        }
        if lower.contains("\\") {
            return Some("use_backslash: 用 `backslash` 表示反斜杠".into());
        }
        if keys.chars().any(|c| c.is_ascii_uppercase()) {
            return Some("use_lowercase: 键名必须小写".into());
        }
        // 单个字母/数字被当作修饰词用时提示
        if lower.len() == 1 && lower.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false) {
            return Some("key_not_modifier: 这是普通键，不能当修饰键；先到 custom_modifiers 定义".into());
        }
        if msg.contains("suggestion") || msg.contains("改为") {
            return Some("use_instead: 用建议的写法代替当前键名".into());
        }
        return Some("unknown_key / define_custom_modifier: 检查拼写，或在 custom_modifiers 定义新键".into());
    }
    if msg.contains("修饰") || msg.contains("modifier") {
        return Some("unknown_modifier / define_custom_modifier: 用 ctrl/shift/alt/win，或自定义修饰键".into());
    }
    if msg.contains("trailing hyphen") || msg.contains("结尾") {
        return Some("use_literal: 组合末尾缺少键名；字面 `-` 请写 `minus`".into());
    }
    if msg.contains("空键序列") || msg.contains("键名为空") {
        return Some("empty_combo: 键位不能为空".into());
    }
    None
}

fn resolve_string_list(vars: &BTreeMap<String, Value>, v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.to_ascii_lowercase()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.to_ascii_lowercase())
            .collect(),
        Some(Value::Object(o)) => {
            if let Some(r) = o.get("$ref").and_then(|x| x.as_str()) {
                let name = r.trim_start_matches("/vars/");
                if let Some(target) = vars.get(name) {
                    return resolve_string_list(vars, Some(target));
                }
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

/// `config.action_gated_by_stability`：未开启 `experimental_actions` 时，
/// 把实验性动作降级为 `noop` 并报错。
fn gate_action(action: Action, enabled: bool, location: &str, errors: &mut Vec<ConfigError>) -> Action {
    if enabled || !action.is_experimental() {
        return action;
    }
    errors.push(ConfigError {
        message: format!(
            "Action `{}` at `{}` has been replaced with `noop`. \
             To opt into experimental actions, set `\"experimental_actions\": true` at the top of your config.",
            action.id(),
            location,
        ),
        location: location.to_string(),
        code: Some("action_gated_by_stability".into()),
    suggestion: None, });
    Action::Noop
}

/// 对 Binding 内嵌的每个 Action 应用 stability gate。
fn gate_binding(
    binding: Binding,
    enabled: bool,
    location: &str,
    errors: &mut Vec<ConfigError>,
) -> Binding {
    if enabled {
        return binding;
    }
    match binding {
        Binding::Action { action } => Binding::Action {
            action: gate_action(action, enabled, location, errors),
        },
        Binding::TapHold { tap, hold, threshold_ms } => Binding::TapHold {
            tap: gate_action(tap, enabled, location, errors),
            hold: gate_action(hold, enabled, location, errors),
            threshold_ms,
        },
        Binding::LongPress { short, long, threshold_ms } => Binding::LongPress {
            short: gate_action(short, enabled, location, errors),
            long: gate_action(long, enabled, location, errors),
            threshold_ms,
        },
        Binding::ModTap { tap, threshold_ms } => Binding::ModTap {
            tap: gate_action(tap, enabled, location, errors),
            threshold_ms,
        },
        Binding::Complex { tap, hold, double_tap, threshold_ms } => Binding::Complex {
            tap: gate_action(tap, enabled, location, errors),
            hold: gate_action(hold, enabled, location, errors),
            double_tap: gate_action(double_tap, enabled, location, errors),
            threshold_ms,
        },
        other => other,
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_bindings(
    prefix: &str,
    map: &serde_json::Map<String, Value>,
    out: &mut Vec<BindingEntry>,
    aliases: &[String],
    tap_ms: u32,
    vars: &BTreeMap<String, Value>,
    experimental: bool,
    errors: &mut Vec<ConfigError>,
    location: &str,
) {
    for (key, value) in map {
        // 嵌套前缀：结尾的 `>` 表示这是一段前缀，块里是续接键
        if let Some(sub) = key.strip_suffix('>') {
            let combined = if prefix.is_empty() {
                sub.trim().to_string()
            } else {
                format!("{prefix} {}", sub.trim())
            };
            match value {
                Value::Object(inner) => {
                    walk_bindings(
                        &combined,
                        inner,
                        out,
                        aliases,
                        tap_ms,
                        vars,
                        experimental,
                        errors,
                        &format!("{location}.\"{key}\""),
                    );
                }
                _ => errors.push(ConfigError {
                    message: "`>` 前缀块必须是对象".into(),
                    location: format!("{location}.\"{key}\""),
                    code: Some("nested_sugar".into()),
                suggestion: None, }),
            }
            continue;
        }

        let keys = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix} {}", key)
        };

        let chords = match parse_keyset_ctx(&keys, aliases) {
            Ok(c) => c,
            Err(e) => {
                let code = key_error_code(&e);
                let suggestion = key_suggestion(&e, &keys);
                errors.push(ConfigError {
                    message: format!("invalid key sequence in `{keys}`: {e}"),
                    location: format!("{location}.\"{key}\""),
                    code: Some(code.to_string()),
                    suggestion,
                });
                continue;
            }
        };

        // when 子句：{ app/apps: [...], action: <覆盖动作> }
        let when = match value.get("when") {
            Some(w) => {
                let apps = resolve_string_list(
                    vars,
                    w.get("apps").or_else(|| w.get("app")),
                );
                let action = match w.get("action") {
                    Some(a) => match Action::parse(a) {
                        Ok(a) => Some(gate_action(
                            a,
                            experimental,
                            &format!("{location}.\"{key}\".when.action"),
                            errors,
                        )),
                        Err(e) => {
                            errors.push(ConfigError {
                                message: e,
                                location: format!("{location}.\"{key}\".when.action"),
                                code: Some("action".into()),
                            suggestion: None, });
                            None
                        }
                    },
                    None => None,
                };
                Some(WhenClause { apps, action })
            }
            None => None,
        };

        // 顶层 action 是默认动作，when.action 只是按 app 命中的覆盖；
        // 必须照常解析顶层值，不能因为有 when.action 就把绑定换成 noop。
        let binding_value = value.clone();

        let binding = if binding_value.is_null() {
            Binding::Action {
                action: Action::Noop,
            }
        } else {
            match Binding::parse(&binding_value, tap_ms, 500) {
                Ok(b) => gate_binding(
                    b,
                    experimental,
                    &format!("{location}.\"{key}\""),
                    errors,
                ),
                Err(_e) => {
                    // config.unknown_action_noop：
                    // 未知动作降级为 noop 并报 warning，而不是删除绑定。
                    let loc = format!("{location}.\"{key}\"");
                    errors.push(ConfigError {
                        message: format!(
                            "Action `{key}` at `{loc}` has been replaced with `noop`."
                        ),
                        location: loc,
                        code: Some("unknown_action_noop".into()),
                        suggestion: None,
                    });
                    Binding::Action { action: Action::Noop }
                }
            }
        };

        let label = value.get("label").and_then(|x| x.as_str()).map(|s| s.to_string());

        out.push(BindingEntry {
            keys,
            chords,
            binding,
            label,
            when,
        });
    }
}

/// 极简 jsonc：去注释 + 去尾逗号
pub fn jsonc_parse(text: &str) -> Result<Value, String> {
    let stripped = strip_jsonc(text);
    serde_json::from_str(&stripped).map_err(|e| e.to_string())
}

pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
                i += 1;
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
            }
            ',' => {
                let mut j = i + 1;
                let drop;
                loop {
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    if j + 1 < chars.len() && chars[j] == '/' && chars[j + 1] == '/' {
                        while j < chars.len() && chars[j] != '\n' {
                            j += 1;
                        }
                        continue;
                    }
                    if j + 1 < chars.len() && chars[j] == '/' && chars[j + 1] == '*' {
                        j += 2;
                        while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                            j += 1;
                        }
                        j = (j + 2).min(chars.len());
                        continue;
                    }
                    drop = j < chars.len() && (chars[j] == '}' || chars[j] == ']');
                    break;
                }
                if !drop {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// 首次运行写入的默认配置（`quickcaps_1.0.windows.jsonc`）：无 general /
/// vars / enabled，无 f1 绑定，对象型绑定展开为多行。保持字面量原样，勿加字段或注释。
pub const DEFAULT_KEYMAP_JSONC: &str = r#"{
  "$schema": "https://cdn.jsdelivr.net/gh/quickcaps/community@main/schemas/keymap.schema.json",
  "version": "1.0",
  "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
  "layers": [
    {
      "id": "quickcaps_1_0_win",
      "name": "QuickCaps 1.0 (Windows)",
      "activation": { "type": "base" },
      "on_miss": "pass_to_os",
      "bindings": {
        "cx-space": "enter",
        "cx-enter": "end enter",
        "cx-shift-,": {
          "action": "show_preferences"
        },
        "cx-shift-/": {
          "action": "edit_keymap"
        },
        "cx-e": "up",
        "cx-d": "down",
        "cx-alt-e": "up*5",
        "cx-alt-d": "down*5",
        "cx-s": "left",
        "cx-f": "right",
        "cx-alt-s": "left*5",
        "cx-alt-f": "right*5",
        "cx-a": "ctrl-left",
        "cx-g": "ctrl-right",
        "cx-alt-a": "ctrl-left*5",
        "cx-alt-g": "ctrl-right*5",
        "cx-p": "home",
        "cx-;": "end",
        "cx-alt-p": "ctrl-home",
        "cx-alt-;": "ctrl-end",
        "cx-i": "shift-up",
        "cx-k": "shift-down",
        "cx-alt-i": "shift-up*5",
        "cx-alt-k": "shift-down*5",
        "cx-j": "shift-left",
        "cx-l": "shift-right",
        "cx-alt-j": "shift-left*5",
        "cx-alt-l": "shift-right*5",
        "cx-h": "shift-ctrl-left",
        "cx-.": "shift-ctrl-right",
        "cx-alt-h": "shift-ctrl-left*5",
        "cx-alt-.": "shift-ctrl-right*5",
        "cx-n": "ctrl-left shift-ctrl-right",
        "cx-alt-n": "home shift-end",
        "cx-u": "shift-home",
        "cx-o": "shift-end",
        "cx-alt-u": "shift-ctrl-home",
        "cx-alt-o": "shift-ctrl-end",
        "cx-w": "backspace",
        "cx-r": "delete",
        "cx-alt-w": "ctrl-backspace",
        "cx-alt-r": "ctrl-delete",
        "cx-[": "shift-home backspace",
        "cx-/": "shift-end delete",
        "cx-alt-[": "shift-ctrl-home backspace",
        "cx-alt-/": "shift-ctrl-end delete",
        "cx-backspace": "end shift-home backspace",
        "cx-alt-backspace": "ctrl-a backspace",
        "cx-x": {
          "action": "clipboard_cut",
          "slot": "1"
        },
        "cx-c": {
          "action": "clipboard_copy",
          "slot": "1"
        },
        "cx-v": {
          "action": "clipboard_paste",
          "slot": "1"
        },
        "cx-shift-v": {
          "action": "clipboard_paste_plain",
          "slot": "1"
        },
        "cx-alt-x": {
          "action": "clipboard_cut",
          "slot": "2"
        },
        "cx-alt-c": {
          "action": "clipboard_copy",
          "slot": "2"
        },
        "cx-alt-v": {
          "action": "clipboard_paste",
          "slot": "2"
        },
        "cx-alt-shift-v": {
          "action": "clipboard_paste_plain",
          "slot": "2"
        },
        "cx-1": {
          "action": "activate_window",
          "slot": "1"
        },
        "cx-alt-1": {
          "action": "bind_window",
          "slot": "1"
        },
        "cx-2": {
          "action": "activate_window",
          "slot": "2"
        },
        "cx-alt-2": {
          "action": "bind_window",
          "slot": "2"
        },
        "cx-3": {
          "action": "activate_window",
          "slot": "3"
        },
        "cx-alt-3": {
          "action": "bind_window",
          "slot": "3"
        },
        "cx-4": {
          "action": "activate_window",
          "slot": "4"
        },
        "cx-alt-4": {
          "action": "bind_window",
          "slot": "4"
        },
        "cx-5": {
          "action": "activate_window",
          "slot": "5"
        },
        "cx-alt-5": {
          "action": "bind_window",
          "slot": "5"
        },
        "cx-6": {
          "action": "activate_window",
          "slot": "6"
        },
        "cx-alt-6": {
          "action": "bind_window",
          "slot": "6"
        },
        "cx-7": {
          "action": "activate_window",
          "slot": "7"
        },
        "cx-alt-7": {
          "action": "bind_window",
          "slot": "7"
        },
        "cx-8": {
          "action": "activate_window",
          "slot": "8"
        },
        "cx-alt-8": {
          "action": "bind_window",
          "slot": "8"
        },
        "cx-9": {
          "action": "activate_window",
          "slot": "9"
        },
        "cx-alt-9": {
          "action": "bind_window",
          "slot": "9"
        },
        "cx-0": {
          "action": "activate_window",
          "slot": "10"
        },
        "cx-alt-0": {
          "action": "bind_window",
          "slot": "10"
        }
      }
    }
  ]
}
"#;

/// 从磁盘读一份方案文件（空文件回落到内置默认方案）
pub fn load_file(path: &std::path::Path) -> (KeymapConfig, Vec<ConfigError>) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if text.trim().is_empty() {
        let outcome = KeymapConfig::parse(DEFAULT_KEYMAP_JSONC);
        return (
            outcome.config.unwrap_or_else(empty_config),
            vec![ConfigError {
                message: "文件为空，使用内置方案".into(),
                location: path.display().to_string(),
                code: Some("empty".into()),
            suggestion: None, }],
        );
    }
    let outcome = KeymapConfig::parse(&text);
    (outcome.config.unwrap_or_else(empty_config), outcome.errors)
}

fn empty_config() -> KeymapConfig {
    KeymapConfig {
        schema: None,
        version: "1.0".into(),
        general: Default::default(),
        items: Vec::new(),
        last_good_user_keymap: None,
        custom_modifiers: Default::default(),
        vars: Default::default(),
        layers: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_template() {
        let out = KeymapConfig::parse(DEFAULT_KEYMAP_JSONC);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        assert_eq!(cfg.layers.len(), 1);
        let l = &cfg.layers[0];
        assert_eq!(l.activation.kind, LayerActivationType::Base);
        assert!(l.bindings.len() > 40);
        assert!(l.find("cx-h").is_some());
        assert_eq!(cfg.aliases(), vec!["cx".to_string()]);
        // 默认模板不应触发任何 warning（含 custom_modifier_shadows_os）
        assert!(out.errors.is_empty(), "{:?}", out.errors);
    }

    #[test]
    fn when_action_keeps_default_binding() {
        // showcase 模板：顶层 action 是默认动作，when.action 只是 app 命中时的覆盖。
        let src = r#"{
          "version": "1.0",
          "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
          "layers": [{
            "id": "l", "name": "l", "activation": { "type": "base" }, "on_miss": "pass_to_os",
            "bindings": {
              "cx-a": {
                "action": "send_keys", "keys": "ctrl-left",
                "when": { "apps": ["wt.exe"], "action": "ctrl-[ b" }
              }
            }
          }]
        }"#;
        let out = KeymapConfig::parse(src);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        let b = cfg.layers[0].find("cx-a").unwrap().binding.clone();
        match b.action().unwrap() {
            Action::SendInput { keys } => assert_eq!(keys, "ctrl-left"),
            other => panic!("unexpected default binding: {other:?}"),
        }
    }

    #[test]
    fn manual_layer_may_block_unmapped_keys() {
        let src = r#"{
          "version": "1.0",
          "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
          "layers": [
            { "id": "base", "name": "base", "activation": { "type": "base" }, "on_miss": "pass_to_os", "bindings": {} },
            { "id": "nav", "name": "nav", "activation": { "type": "manual" }, "on_miss": "block", "bindings": {} }
          ]
        }"#;
        let out = KeymapConfig::parse(src);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        assert_eq!(cfg.layers[1].on_miss, Directive::Block);
    }

    #[test]
    fn default_template_is_verbatim_win() {
        // 内置 quickcaps_1.0.windows.jsonc 没有 general/vars/enabled/f1
        assert!(!DEFAULT_KEYMAP_JSONC.contains("general"));
        assert!(!DEFAULT_KEYMAP_JSONC.contains("vars"));
        assert!(!DEFAULT_KEYMAP_JSONC.contains("enabled"));
        assert!(!DEFAULT_KEYMAP_JSONC.contains("f1"));
        // 对象型绑定展开为多行
        assert!(DEFAULT_KEYMAP_JSONC.contains("\"cx-space\": \"enter\""));
        assert!(DEFAULT_KEYMAP_JSONC.contains("\"cx-alt-0\": {\n          \"action\": \"bind_window\",\n          \"slot\": \"10\"\n        }"));
    }

    #[test]
    fn unknown_action_degrades_to_noop() {
        // config.unknown_action_noop：未知动作降级 noop 并保留绑定（不删除）
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-z": { "action": "totally_unknown_action" }
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("unknown_action_noop")));
        let cfg = out.config.unwrap();
        let b = cfg.layers[0].find("cx-z");
        assert!(b.is_some(), "未知动作不应删除绑定");
        assert_eq!(b.unwrap().binding.action().unwrap(), &Action::Noop);
    }

    #[test]
    fn temporal_and_empty_codes() {
        // custom_modifier_no_temporal（对象型）
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx", "tap": {"type":"tap_hold","hold":"x"} } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {} }]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("custom_modifier_no_temporal")));
        // custom_modifier_no_temporal_key_only（字符串型）
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx", "tap": "tap_hold" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {} }]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("custom_modifier_no_temporal_key_only")));
    }

    #[test]
    fn key_error_suggestion() {
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-cmd-notakey": "up"
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        let err = out.errors.iter().find(|e| e.suggestion.is_some());
        assert!(err.is_some(), "{:?}", out.errors);
        assert!(err.unwrap().suggestion.as_ref().unwrap().contains("super"));
    }

    #[test]
    fn duplicate_key_detected() {
        // 默认模板无重复键
        assert!(detect_duplicate_keys(DEFAULT_KEYMAP_JSONC).is_empty());
        let text = r#"{
            "layers": [{ "id": "l", "bindings": {
                "a": "up",
                "b": "down",
                "a": "left"
            }}]
        }"#;
        let dups = detect_duplicate_keys(text);
        assert_eq!(dups.len(), 1, "{dups:?}");
        assert_eq!(dups[0].1, "a");
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("duplicate_key")));
    }

    #[test]
    fn version_mismatch_codes() {
        let text = r#"{
            "version": "2.0",
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": { "a": "up" } }]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("version_major_mismatch")));
        let text = r#"{
            "version": "1.9",
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": { "a": "up" } }]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("version_minor_mismatch")));
    }

    #[test]
    fn jis_keys_and_mod_aliases() {
        for k in ["jis_underscore", "jis_kp_comma", "jis_eisu", "jis_kana"] {
            assert!(crate::keys::parse_key_name(k).is_some(), "{k} missing");
        }
        assert_eq!(crate::keys::parse_key_name("f21"), None);
        let c = crate::keys::parse_keyset("ctrl_left-shift_right-a").unwrap();
        assert_eq!(c[0].mods, crate::keys::MOD_CTRL | crate::keys::MOD_SHIFT);
    }

    #[test]
    fn nested_parens_rejected() {
        assert!(crate::keys::parse_keyset("((left)*2)*3").is_err());
        assert!(crate::keys::parse_keyset("(left)*2").is_ok());
    }

    #[test]
    fn stability_gate_default_off() {
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-z": { "action": "shell", "command": "notepad" },
                "cx-x": "up"
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.iter().any(|e| e.code.as_deref() == Some("action_gated_by_stability")));
        let cfg = out.config.unwrap();
        assert_eq!(cfg.layers[0].find("cx-z").unwrap().binding.action().unwrap(), &Action::Noop);
        assert_ne!(cfg.layers[0].find("cx-x").unwrap().binding.action().unwrap(), &Action::Noop);
    }

    #[test]
    fn stability_gate_opt_in() {
        let text = r#"{
            "general": { "experimental_actions": true },
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-z": { "action": "shell", "command": "notepad" }
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(!out.errors.iter().any(|e| e.code.as_deref() == Some("action_gated_by_stability")));
        let cfg = out.config.unwrap();
        assert!(matches!(cfg.layers[0].find("cx-z").unwrap().binding.action().unwrap(), Action::Shell { .. }));
    }

    #[test]
    fn custom_modifier_physical_key() {
        let text = r#"{
            "version": "1.0",
            "custom_modifiers": {
                "caps": { "alias": "cx", "tap": "esc" },
                "tab": { "alias": "tx", "physical_key": "tab", "tap": "tab" }
            },
            "layers": [{ "id": "l", "name": "L", "activation": {"type":"base"}, "bindings": { "tx-h": "left" } }]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        assert_eq!(cfg.alias_for_vk(0x14).unwrap().alias, "cx");
        assert_eq!(cfg.alias_for_vk(0x09).unwrap().alias, "tx");
        assert!(cfg.layers[0].find("tx-h").is_some());
    }

    #[test]
    fn nested_prefix_sugar() {
        let text = r#"{
            "version": "1.0",
            "custom_modifiers": { "caps": { "alias": "cx", "tap": "esc" } },
            "layers": [{ "id": "l", "name": "L", "activation": {"type":"base"},
              "bindings": {
                "cx-m>": { "j": { "action": "show_preferences", "label": "Jump" }, "c>": { "1": "ctrl-a" } },
                "cx-y p": { "action": "show_preferences" }
              }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        let keys: Vec<&str> = cfg.layers[0].bindings.iter().map(|b| b.keys.as_str()).collect();
        assert!(keys.contains(&"cx-m j"), "{keys:?}");
        assert!(keys.contains(&"cx-m c 1"), "{keys:?}");
        assert!(keys.contains(&"cx-y p"), "{keys:?}");
    }

    #[test]
    fn prefix_conflict_detected() {
        let text = r#"{
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-m": "esc",
                "cx-m j": "down"
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out
            .errors
            .iter()
            .any(|e| e.code.as_deref() == Some("sequence_prefix_conflict")));
    }

    #[test]
    fn when_ref_and_override() {
        let text = r#"{
            "vars": { "apps_terminal": ["windowsterminal.exe"] },
            "custom_modifiers": { "caps": { "alias": "cx" } },
            "layers": [{ "id": "l", "activation": {"type":"base"}, "bindings": {
                "cx-a": { "action": "send_keys", "keys": "opt-left",
                          "when": { "apps": { "$ref": "/vars/apps_terminal" }, "action": "ctrl-left" } }
            }}]
        }"#;
        let out = KeymapConfig::parse(text);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let cfg = out.config.unwrap();
        let b = &cfg.layers[0].bindings[0];
        let w = b.when.as_ref().unwrap();
        assert_eq!(w.apps, vec!["windowsterminal.exe".to_string()]);
        assert!(w.action.is_some());
    }
}
