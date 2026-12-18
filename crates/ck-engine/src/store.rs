//! SQLite 持久化：kv_storage（设置 / 窗口绑定）+ 剪贴板历史（文本 / 图片 / 文件）
use std::path::Path;

use anyhow::Result;
use rusqlite::{params, Connection};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClipEntry {
    pub id: i64,
    /// text | image | files
    pub kind: String,
    /// 文本内容 / 图片文件路径 / 换行分隔的文件路径
    pub content: String,
    /// 图片缩略图路径
    pub thumb: Option<String>,
    /// 附加信息（图片尺寸、文件个数）
    pub meta: Option<String>,
    pub created_at: i64,
    /// 外部剪贴板完整格式快照的二进制编码；旧记录或列表查询为 None，按 kind/content 还原。
    pub formats: Option<Vec<u8>>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS kv_storage (
                k TEXT PRIMARY KEY NOT NULL,
                v TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS clipboard (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_created ON clipboard(created_at DESC);
            "#,
        )?;
        // 兼容旧库：补列
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(clipboard)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .flatten()
            .collect();
        if !cols.iter().any(|c| c == "thumb") {
            let _ = conn.execute("ALTER TABLE clipboard ADD COLUMN thumb TEXT", []);
        }
        if !cols.iter().any(|c| c == "meta") {
            let _ = conn.execute("ALTER TABLE clipboard ADD COLUMN meta TEXT", []);
        }
        if !cols.iter().any(|c| c == "formats") {
            let _ = conn.execute("ALTER TABLE clipboard ADD COLUMN formats BLOB", []);
        }
        Ok(Self { conn })
    }

    pub fn get_kv(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT v FROM kv_storage WHERE k = ?1", params![key], |r| {
                r.get::<_, String>(0)
            })
            .ok()
    }

    pub fn set_kv(&self, key: &str, value: &str) {
        let _ = self.conn.execute(
            "INSERT INTO kv_storage (k, v) VALUES (?1, ?2)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![key, value],
        );
    }
    /// 列出全部键值（调试页用）
    #[allow(dead_code)]
    pub fn list_kv(&self) -> Vec<(String, String)> {
        let conn = &self.conn;
        let mut out = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT k, v FROM kv_storage ORDER BY k") {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for r in rows.flatten() {
                    out.push(r);
                }
            }
        }
        out
    }


    pub fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    /// 写入一条记录并裁剪到上限；文本重复则跳过
    pub fn clipboard_push(
        &self,
        kind: &str,
        content: &str,
        thumb: Option<&str>,
        meta: Option<&str>,
        formats: Option<&[u8]>,
        max: u32,
    ) -> Option<i64> {
        if content.is_empty() {
            return None;
        }
        if kind == "text" {
            if let Ok((last_content, last_formats)) = self.conn.query_row(
                "SELECT content, formats FROM clipboard WHERE kind='text' ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?)),
            ) {
                // 正文相同但多格式快照变了（如第二次复制同一段文字同时带 HTML/RTF）
                // 不能吞掉：否则历史点击仍会粘贴第一次的旧格式。
                if last_content == content && last_formats.as_deref() == formats {
                    return None;
                }
            }
        }
        let _ = self.conn.execute(
            "INSERT INTO clipboard (kind, content, thumb, meta, created_at, formats) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![kind, content, thumb, meta, Self::now(), formats],
        );
        let id = self.conn.last_insert_rowid();
        let max = max.max(1) as i64;
        // 先删被裁掉行的图片文件，再删行（否则图片永远留在磁盘上）
        {
            let picked: Vec<(String, String, Option<String>)> = {
                let sql = "SELECT kind, content, thumb FROM clipboard WHERE id NOT IN
                           (SELECT id FROM clipboard ORDER BY id DESC LIMIT ?1)";
                match self.conn.prepare(sql) {
                    Ok(mut stmt) => stmt
                        .query_map(params![max], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, Option<String>>(2)?,
                            ))
                        })
                        .map(|rows| rows.flatten().collect())
                        .unwrap_or_default(),
                    Err(_) => Vec::new(),
                }
            };
            for (k, content, thumb_path) in picked {
                if k == "image" {
                    let _ = std::fs::remove_file(&content);
                    if let Some(t) = thumb_path {
                        let _ = std::fs::remove_file(t);
                    }
                }
            }
        }
        let _ = self.conn.execute(
            "DELETE FROM clipboard WHERE id NOT IN
             (SELECT id FROM clipboard ORDER BY id DESC LIMIT ?1)",
            params![max],
        );
        Some(id)
    }

    pub fn clipboard_list(&self, limit: u32) -> Vec<ClipEntry> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, kind, content, thumb, meta, created_at FROM clipboard ORDER BY id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(ClipEntry {
                id: r.get(0)?,
                kind: r.get(1)?,
                content: r.get(2)?,
                thumb: r.get(3)?,
                meta: r.get(4)?,
                created_at: r.get(5)?,
                formats: None,
            })
        });
        match rows {
            Ok(it) => it.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clipboard_get(&self, id: i64) -> Option<ClipEntry> {
        self.conn
            .query_row(
                "SELECT id, kind, content, thumb, meta, created_at, formats FROM clipboard WHERE id = ?1",
                params![id],
                |r| {
                    Ok(ClipEntry {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        content: r.get(2)?,
                        thumb: r.get(3)?,
                        meta: r.get(4)?,
                        created_at: r.get(5)?,
                        formats: r.get(6)?,
                    })
                },
            )
            .ok()
    }

    pub fn clipboard_delete(&self, id: i64) {
        if let Some(e) = self.clipboard_get(id) {
            if e.kind == "image" {
                let _ = std::fs::remove_file(&e.content);
                if let Some(t) = e.thumb {
                    let _ = std::fs::remove_file(t);
                }
            }
        }
        let _ = self
            .conn
            .execute("DELETE FROM clipboard WHERE id = ?1", params![id]);
    }

    pub fn clipboard_clear(&self) {
        for e in self.clipboard_list(10_000) {
            if e.kind == "image" {
                let _ = std::fs::remove_file(&e.content);
                if let Some(t) = e.thumb {
                    let _ = std::fs::remove_file(t);
                }
            }
        }
        let _ = self.conn.execute("DELETE FROM clipboard", []);
    }

    pub fn clipboard_count(&self) -> i64 {
        self.conn
            .query_row("SELECT count(*) FROM clipboard", [], |r| r.get(0))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_dedupe_also_compares_full_snapshot() {
        let db = std::env::temp_dir().join(format!("quickcaps-store-test-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let store = Store::open(&db).unwrap();
        let plain = crate::sysclip::ClipboardSnapshot::from_text("same text").encode();
        let mut rich = crate::sysclip::ClipboardSnapshot::from_text("same text");
        rich.formats.push(crate::sysclip::ClipboardFormatBytes {
            format: 0xC002,
            name: Some("HTML Format".into()),
            bytes: b"<b>same text</b>".to_vec(),
        });
        let rich = rich.encode();

        assert!(store.clipboard_push("text", "same text", None, None, None, 10).is_some());
        assert!(store.clipboard_push("text", "same text", None, None, None, 10).is_none());
        assert!(store.clipboard_push("text", "same text", None, None, Some(&rich), 10).is_some());
        assert!(store.clipboard_push("text", "same text", None, None, Some(&rich), 10).is_none());
        assert!(store.clipboard_push("text", "same text", None, None, Some(&plain), 10).is_some());
        assert_eq!(store.clipboard_count(), 3);

        drop(store);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
        }
    }
}
