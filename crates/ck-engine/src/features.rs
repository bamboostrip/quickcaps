//! 应用规则编辑器：读写 keymap.jsonc 的 when.apps / activation.auto_app。
use std::sync::Arc;

use ck_core::ipc::QxResponse;
use serde_json::{json, Value};

use crate::state::Ctx;
fn load_root(ctx: &Ctx) -> Result<Value, QxResponse> {
    let text = std::fs::read_to_string(&ctx.config_path).unwrap_or_default();
    ck_core::config::jsonc_parse(&text)
        .map_err(|e| {
            let detail = e.to_string();
            QxResponse::err(0, ctx.tr_format("配置解析失败: {}", &[detail.as_str()]))
        })
}

fn save_root(ctx: &Ctx, root: &Value) -> Result<(), QxResponse> {
    let pretty = serde_json::to_string_pretty(root).map_err(|e| QxResponse::err(0, e.to_string()))?;
    crate::state::atomic_write_config(&ctx.config_path, &pretty)
        .map_err(|e| {
            let detail = e.to_string();
            QxResponse::err(0, ctx.tr_format("写入失败: {}", &[detail.as_str()]))
        })?;
    ctx.reload_config();
    Ok(())
}

fn find_layer_mut<'a>(root: &'a mut Value, layer: &str) -> Option<&'a mut Value> {
    root.get_mut("layers")?
        .as_array_mut()?
        .iter_mut()
        .find(|l| {
            l.get("name").and_then(|v| v.as_str()) == Some(layer)
                || l.get("id").and_then(|v| v.as_str()) == Some(layer)
        })
}

/// mode = "layer"：把整层改成按应用自动激活
/// mode = "binding"：给某个键位加 when.apps（应用专属覆盖）
pub fn app_rules_add(ctx: &Arc<Ctx>, id: u64, data: &Value) -> QxResponse {
    let mode = data.get("mode").and_then(|v| v.as_str()).unwrap_or("layer");
    let layer = data.get("layer").and_then(|v| v.as_str()).unwrap_or("");
    let apps: Vec<String> = data
        .get("apps")
        .map(|v| {
            v.as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.to_ascii_lowercase()).collect())
                .unwrap_or_else(|| {
                    v.as_str()
                        .map(|s| {
                            s.split([',', ' ', ';'])
                                .map(|x| x.trim().to_ascii_lowercase())
                                .filter(|x| !x.is_empty())
                                .collect()
                        })
                        .unwrap_or_default()
                })
        })
        .unwrap_or_default();
    if layer.is_empty() || apps.is_empty() {
        return QxResponse::err(id, ctx.tr("layer 和 apps 不能为空"));
    }

    let mut root = match load_root(ctx) {
        Ok(v) => v,
        Err(e) => return QxResponse { id, ..e },
    };

    if mode == "layer" {
        let Some(l) = find_layer_mut(&mut root, layer) else {
            return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer]));
        };
        if let Some(obj) = l.as_object_mut() {
            obj.insert("activation".into(), json!({ "type": "auto_app", "apps": apps }));
        }
    } else {
        let keys = data.get("keys").and_then(|v| v.as_str()).unwrap_or("");
        if keys.is_empty() {
            return QxResponse::err(id, ctx.tr("binding 模式需要 keys"));
        }
        let action = data.get("action").cloned().unwrap_or(Value::Null);
        let Some(l) = find_layer_mut(&mut root, layer) else {
            return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer]));
        };
        let Some(bindings) = l
            .as_object_mut()
            .map(|o| o.entry("bindings").or_insert(json!({})))
            .and_then(|b| b.as_object_mut())
        else {
            return QxResponse::err(id, ctx.tr("layer.bindings 结构不支持"));
        };
        let entry = bindings.get(keys).cloned().unwrap_or_else(|| json!("noop"));
        // 已有条目里取动作；没有就用传入的
        let inner = if let Some(t) = entry.get("action").cloned() {
            t
        } else if action.is_null() {
            entry.clone()
        } else {
            action
        };
        // 组装新条目：裸键序列要展开成 send_keys，动作对象直接透传
        let new_entry = match &inner {
            Value::String(s) if !ck_core::action::Action::is_action_id(s) => json!({
                "action": "send_keys",
                "keys": s,
                "when": { "apps": apps }
            }),
            Value::String(s) => json!({ "action": s, "when": { "apps": apps } }),
            other => {
                let mut obj = other.as_object().cloned().unwrap_or_default();
                obj.insert("when".into(), json!({ "apps": apps }));
                Value::Object(obj)
            }
        };
        bindings.insert(keys.to_string(), new_entry);
    }

    if let Err(e) = save_root(ctx, &root) {
        return QxResponse { id, ..e };
    }
    QxResponse::ok(id, json!({ "ok": true }))
}

pub fn app_rules_remove(ctx: &Arc<Ctx>, id: u64, data: &Value) -> QxResponse {
    let mode = data.get("mode").and_then(|v| v.as_str()).unwrap_or("layer");
    let layer = data.get("layer").and_then(|v| v.as_str()).unwrap_or("");
    let mut root = match load_root(ctx) {
        Ok(v) => v,
        Err(e) => return QxResponse { id, ..e },
    };
    let Some(l) = find_layer_mut(&mut root, layer) else {
        return QxResponse::err(id, ctx.tr_format("找不到层 {}", &[layer]));
    };
    if mode == "layer" {
        if let Some(obj) = l.as_object_mut() {
            obj.insert("activation".into(), json!({ "type": "manual" }));
        }
    } else {
        let keys = data.get("keys").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(bindings) = l.get_mut("bindings").and_then(|b| b.as_object_mut()) {
            if let Some(entry) = bindings.get_mut(keys) {
                if let Some(obj) = entry.as_object_mut() {
                    if obj.remove("when").is_some() && obj.len() == 1 {
                        let action = obj.get("action").cloned().unwrap_or(json!("noop"));
                        *entry = action;
                    }
                }
            }
        }
    }
    if let Err(e) = save_root(ctx, &root) {
        return QxResponse { id, ..e };
    }
    QxResponse::ok(id, json!({ "ok": true }))
}

/* ───────────── 请求日志 ───────────── */
