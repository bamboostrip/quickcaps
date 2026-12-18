//! 多方案（key scheme）：对应设置项 `active_key_scheme_names` / `custom_key_schemes`
//!
//! 约定：
//! - `default` 方案 = `%APPDATA%\QuickCaps\keymap.jsonc`（就是偏好设置里编辑的那份）
//! - 其它方案 = `%APPDATA%\QuickCaps\schemes\<name>.jsonc`
//! - 生效列表存在 kv `active_key_schemes`，默认 `["default"]`
//! - 多个方案同时生效时按顺序**合并**：层按 id 覆盖/追加，custom_modifiers 与 vars 逐键合并
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ck_core::config::{ConfigError, KeymapConfig};
use ck_core::ipc::{routes, QxResponse};
use serde_json::{json, Value};

use crate::state::Ctx;

pub const KV_ACTIVE: &str = "active_key_schemes";
pub const DEFAULT_SCHEME: &str = "default";

pub fn scheme_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("schemes")
}

pub fn ensure_dirs_parts(data_dir: &Path) {
    let dir = scheme_dir(data_dir);
    let _ = std::fs::create_dir_all(&dir);
    let builtin = dir.join(format!("{DEFAULT_SCHEME}.jsonc"));
    if !builtin.exists() {
        let _ = std::fs::write(&builtin, ck_core::config::DEFAULT_KEYMAP_JSONC);
    }

    // 安装包会在程序目录带一份 schemes/，首次运行时把用户目录里还没有的方案复制过去
    if let Ok(exe) = std::env::current_exe() {
        if let Some(prog_dir) = exe.parent() {
            let bundled = prog_dir.join("schemes");
            if bundled.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&bundled) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.extension().map(|x| x.eq_ignore_ascii_case("jsonc")) != Some(true) {
                            continue;
                        }
                        if let Some(name) = p.file_name() {
                            let target = dir.join(name);
                            if !target.exists() && std::fs::copy(&p, &target).is_ok() {
                                log::info!("导入随包方案: {}", target.display());
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(dead_code)] // 启动时由 load_merged_parts 内部创建目录
pub fn ensure_dirs(ctx: &Ctx) {
    let dir = scheme_dir(&ctx.data_dir);
    let _ = std::fs::create_dir_all(&dir);
    // 首次运行：内置方案文件也落一份到 schemes/default.jsonc，方便用户复制改造
    let builtin = dir.join(format!("{DEFAULT_SCHEME}.jsonc"));
    if !builtin.exists() {
        let _ = std::fs::write(&builtin, ck_core::config::DEFAULT_KEYMAP_JSONC);
        log::info!("生成内置方案: {}", builtin.display());
    }
}

pub fn active_names(ctx: &Ctx) -> Vec<String> {
    ctx.store
        .lock()
        .get_kv(KV_ACTIVE)
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![DEFAULT_SCHEME.to_string()])
}

pub fn set_active_names(ctx: &Ctx, names: &[String]) {
    let cleaned: Vec<String> = names
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let cleaned = if cleaned.is_empty() {
        vec![DEFAULT_SCHEME.to_string()]
    } else {
        cleaned
    };
    if let Ok(raw) = serde_json::to_string(&cleaned) {
        ctx.store.lock().set_kv(KV_ACTIVE, &raw);
    }
}

/// 方案名 → 文件路径
pub fn resolve_path(ctx: &Ctx, name: &str) -> Option<PathBuf> {
    let name = name.trim().to_ascii_lowercase();
    if name == DEFAULT_SCHEME {
        return Some(ctx.config_path.clone());
    }
    let safe = sanitize(&name)?;
    let p = scheme_dir(&ctx.data_dir).join(format!("{safe}.jsonc"));
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

fn sanitize(name: &str) -> Option<String> {
    let n: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
        .collect();
    if n.is_empty() || n.starts_with('.') || n.contains("..") {
        None
    } else {
        Some(n)
    }
}

#[derive(Debug, Clone)]
pub struct SchemeInfo {
    pub name: String,
    pub path: PathBuf,
    pub builtin: bool,
    pub size: u64,
    pub layers: usize,
    pub bindings: usize,
    pub valid: bool,
    pub errors: usize,
}

pub fn list(ctx: &Ctx) -> Vec<SchemeInfo> {
    let mut out = Vec::new();
    // default
    let (cfg, errs) = ck_core::config::load_file(&ctx.config_path);
    out.push(SchemeInfo {
        name: DEFAULT_SCHEME.into(),
        path: ctx.config_path.clone(),
        builtin: true,
        size: std::fs::metadata(&ctx.config_path).map(|m| m.len()).unwrap_or(0),
        layers: cfg.layers.len(),
        bindings: cfg.layers.iter().map(|l| l.bindings.len()).sum(),
        valid: errs.is_empty(),
        errors: errs.len(),
    });

    let dir = scheme_dir(&ctx.data_dir);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut extra: Vec<SchemeInfo> = rd
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .map(|x| x.eq_ignore_ascii_case("jsonc"))
                    .unwrap_or(false)
            })
            .filter_map(|e| {
                let path = e.path();
                let name = path.file_stem()?.to_string_lossy().to_ascii_lowercase();
                if name == DEFAULT_SCHEME {
                    return None;
                }
                let (cfg, errs) = ck_core::config::load_file(&path);
                Some(SchemeInfo {
                    name,
                    size: e.metadata().map(|m| m.len()).unwrap_or(0),
                    layers: cfg.layers.len(),
                    bindings: cfg.layers.iter().map(|l| l.bindings.len()).sum(),
                    valid: errs.is_empty(),
                    errors: errs.len(),
                    builtin: false,
                    path,
                })
            })
            .collect();
        extra.sort_by(|a, b| a.name.cmp(&b.name));
        out.extend(extra);
    }
    out
}

/// 合并所有生效方案（构造 Ctx 之前也能用）
pub fn load_merged_parts(
    data_dir: &Path,
    config_path: &Path,
    store: &crate::store::Store,
) -> (KeymapConfig, Vec<ConfigError>) {
    let names = active_names_from(store);
    let mut merged: Option<KeymapConfig> = None;
    let mut errors: Vec<ConfigError> = Vec::new();

    for name in &names {
        let path = match resolve_path_parts(data_dir, config_path, name) {
            Some(p) => p,
            None => {
                errors.push(ConfigError {
                    message: format!("方案 `{name}` 不存在，已跳过"),
                    location: "active_key_schemes".into(),
                    code: Some("scheme_missing".into()),
                    suggestion: None,
                });
                continue;
            }
        };
        let (cfg, mut errs) = ck_core::config::load_file(&path);
        for e in errs.iter_mut() {
            e.location = format!("[{name}] {}", e.location);
        }
        errors.append(&mut errs);

        match merged.as_mut() {
            None => merged = Some(cfg),
            Some(base) => {
                for (k, v) in cfg.custom_modifiers {
                    base.custom_modifiers.insert(k, v);
                }
                for (k, v) in cfg.vars {
                    base.vars.insert(k, v);
                }
                for layer in cfg.layers {
                    if let Some(pos) = base.layers.iter().position(|l| l.id == layer.id) {
                        base.layers[pos] = layer;
                    } else {
                        base.layers.push(layer);
                    }
                }
                if base.schema.is_none() {
                    base.schema = cfg.schema;
                }
            }
        }
    }

    let cfg = merged.unwrap_or_else(|| ck_core::config::load_file(config_path).0);
    if names.len() > 1 {
        log::info!("已合并 {} 个方案: {:?}", names.len(), names);
    }
    (cfg, errors)
}

pub fn load_merged(ctx: &Ctx) -> (KeymapConfig, Vec<ConfigError>) {
    let store = ctx.store.lock();
    load_merged_parts(&ctx.data_dir, &ctx.config_path, &store)
}

fn active_names_from(store: &crate::store::Store) -> Vec<String> {
    store
        .get_kv(KV_ACTIVE)
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![DEFAULT_SCHEME.to_string()])
}

fn resolve_path_parts(data_dir: &Path, config_path: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim().to_ascii_lowercase();
    if name == DEFAULT_SCHEME {
        return Some(config_path.to_path_buf());
    }
    let safe = sanitize(&name)?;
    let p = scheme_dir(data_dir).join(format!("{safe}.jsonc"));
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

/* ───────────── 路由处理 ───────────── */

pub fn handle_list(ctx: &Arc<Ctx>, id: u64) -> QxResponse {
    let items = list(ctx);
    QxResponse::ok(
        id,
        json!({
            "dir": scheme_dir(&ctx.data_dir),
            "active": active_names(ctx),
            "schemes": items.iter().map(|s| json!({
                "name": s.name,
                "path": s.path,
                "builtin": s.builtin,
                "size": s.size,
                "layers": s.layers,
                "bindings": s.bindings,
                "valid": s.valid,
                "errors": s.errors,
            })).collect::<Vec<_>>(),
        }),
    )
}

pub fn handle_set_active(ctx: &Arc<Ctx>, id: u64, data: &Value) -> QxResponse {
    let Some(arr) = data.get("names").and_then(|v| v.as_array()) else {
        return QxResponse::err(id, ctx.tr("需要 names 数组"));
    };
    let names: Vec<String> = arr
        .iter()
        .filter_map(|v| v.as_str())
        .map(|s| s.to_string())
        .collect();
    // 校验都真实存在
    let known: Vec<String> = list(ctx).into_iter().map(|s| s.name).collect();
    for n in &names {
        if !known.contains(&n.to_ascii_lowercase()) {
            return QxResponse::err(id, ctx.tr_format("方案 `{}` 不存在", &[n.as_str()]));
        }
    }
    set_active_names(ctx, &names);
    let ok = ctx.reload_config();
    QxResponse::ok(
        id,
        json!({ "ok": true, "active": active_names(ctx), "effect": if ok { "applied" } else { "has_errors" } }),
    )
}

pub fn handle_create(ctx: &Arc<Ctx>, id: u64, data: &Value) -> QxResponse {
    let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    let Some(safe) = sanitize(&name.to_ascii_lowercase()) else {
        return QxResponse::err(id, ctx.tr("方案名只能用字母/数字/-/_/."));
    };
    if safe == DEFAULT_SCHEME {
        return QxResponse::err(id, ctx.tr("`default` 是内置方案，换一个名字"));
    }
    let from = data.get("from").and_then(|v| v.as_str()).unwrap_or("default");
    let dir = scheme_dir(&ctx.data_dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{safe}.jsonc"));
    if path.exists() {
        return QxResponse::err(id, ctx.tr_format("方案 `{}` 已存在", &[safe.as_str()]));
    }
    let content = if from == "blank" {
        ctx.tr(r#"{
  "$schema": "https://cdn.jsdelivr.net/gh/quickcaps/community@main/schemas/keymap.schema.json",
  "version": "1.0",
  "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
  "layers": [
    { "id": "my_layer", "name": "我的层", "activation": { "type": "manual" },
      "on_miss": "pass_to_os", "enabled": true,
      "bindings": { "cx-j": "down" } }
  ]
}
"#)
        .to_string()
    } else {
        std::fs::read_to_string(&ctx.config_path)
            .unwrap_or_else(|_| ck_core::config::DEFAULT_KEYMAP_JSONC.to_string())
    };
    if let Err(e) = crate::state::atomic_write_config(&path, &content) {
        let detail = e.to_string();
        return QxResponse::err(
            id,
            ctx.tr_format("写入失败: {}", &[detail.as_str()]),
        );
    }
    log::info!("新建方案: {}", path.display());
    QxResponse::ok(id, json!({ "ok": true, "name": safe, "path": path }))
}

pub fn handle_delete(ctx: &Arc<Ctx>, id: u64, data: &Value) -> QxResponse {
    let name = data
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == DEFAULT_SCHEME {
        return QxResponse::err(id, ctx.tr("内置方案不能删除"));
    }
    let Some(path) = resolve_path(ctx, &name) else {
        return QxResponse::err(id, ctx.tr_format("方案 `{}` 不存在", &[name.as_str()]));
    };
    if let Err(e) = std::fs::remove_file(&path) {
        let detail = e.to_string();
        return QxResponse::err(
            id,
            ctx.tr_format("删除失败: {}", &[detail.as_str()]),
        );
    }
    // 从生效列表里摘掉
    let mut act = active_names(ctx);
    act.retain(|n| n != &name);
    set_active_names(ctx, &act);
    ctx.reload_config();
    QxResponse::ok(id, json!({ "ok": true, "active": active_names(ctx) }))
}

pub fn handle_open_dir(ctx: &Arc<Ctx>, id: u64) -> QxResponse {
    let dir = scheme_dir(&ctx.data_dir);
    let _ = std::fs::create_dir_all(&dir);
    crate::win::open_path(&dir.to_string_lossy());
    QxResponse::ok(id, json!({ "ok": true, "dir": dir }))
}

/// 路由常量集中在这里，方便 server.rs 引用
#[allow(dead_code)]
pub const ROUTE_LIST: &str = routes::SCHEMES;
#[allow(dead_code)]
pub const ROUTE_ACTIVE: &str = routes::SCHEMES_ACTIVE;
#[allow(dead_code)]
pub const ROUTE_CREATE: &str = routes::SCHEMES_CREATE;
#[allow(dead_code)]
pub const ROUTE_DELETE: &str = routes::SCHEMES_DELETE;
#[allow(dead_code)]
pub const ROUTE_OPEN_DIR: &str = routes::SCHEMES_OPEN_DIR;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_accepts_the_documented_scheme_name_characters() {
        assert_eq!(sanitize("my.scheme-1_v2"), Some("my.scheme-1_v2".into()));
        assert_eq!(sanitize(".hidden"), None);
        assert_eq!(sanitize("a..b"), None);
    }
}
