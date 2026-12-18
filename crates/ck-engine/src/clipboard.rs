//! 剪贴板采集、多格式快照与系统剪贴板事务。
//!
//! 核心约束：
//! 1. 任何“内部槽位/历史”动作都先保存系统剪贴板的完整内存格式快照；
//! 2. 整个动作持有 `clipboard_op`，采集线程在锁外等待，结束后按序列号丢弃自己的回声；
//! 3. 无论动作成功、失败还是 panic，离开事务前都尝试还原原系统剪贴板。
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ck_core::ipc::routes;
use serde_json::json;

use crate::state::Ctx;
use crate::store::ClipEntry;
use crate::sysclip::{self, ClipboardFormatBytes, ClipboardSnapshot};
use crate::win;

const COPY_WAIT_TIMEOUT: Duration = Duration::from_millis(1500);
const PASTE_SETTLE: Duration = Duration::from_millis(220);
/// 大图片历史仍用 PNG 文件，粘贴时按 kind/content 重建 DIB，避免 SQLite 被原始位图撑大；
/// 文本历史不受此上限影响，HTML/RTF 等富格式必须完整保留。
const MAX_HISTORY_SNAPSHOT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ClipboardOpError {
    pub message: String,
    /// true：剪贴板已被第三方合法改写，事务应放弃还原并保留当前内容（不能回滚别人的复制）。
    pub keep_current: bool,
}

impl ClipboardOpError {
    fn restore(message: impl Into<String>) -> Self {
        Self { message: message.into(), keep_current: false }
    }

    pub(crate) fn keep_current(message: impl Into<String>) -> Self {
        Self { message: message.into(), keep_current: true }
    }
}

impl From<String> for ClipboardOpError {
    fn from(message: String) -> Self {
        Self::restore(message)
    }
}

impl From<&str> for ClipboardOpError {
    fn from(message: &str) -> Self {
        Self::restore(message.to_string())
    }
}

pub fn img_dir(ctx: &Ctx) -> PathBuf {
    let dir = ctx.data_dir.join("clipboard").join("img");
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// 清掉数据库里已不存在的图片文件。
pub fn gc_images(data_dir: &std::path::Path, store: &crate::store::Store) {
    let dir = data_dir.join("clipboard").join("img");
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut keep = std::collections::HashSet::new();
    for e in store.clipboard_list(10_000) {
        if let Some(name) = std::path::Path::new(&e.content).file_name() {
            keep.insert(name.to_string_lossy().to_string());
        }
        if let Some(t) = &e.thumb {
            if let Some(name) = std::path::Path::new(t).file_name() {
                keep.insert(name.to_string_lossy().to_string());
            }
        }
    }
    let mut removed = 0usize;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !keep.contains(&name) && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        log::info!("清理剪贴板孤儿图片 {removed} 个");
    }
}

/// 采集线程：剪贴板监听不能在 shell 线程上做。
/// `GetClipboardData` 可能向延迟渲染的所有者发消息并阻塞，所以这里独立线程串行采集。
static CAPTURE_TX: parking_lot::Mutex<Option<std::sync::mpsc::SyncSender<()>>> =
    parking_lot::Mutex::new(None);

pub fn spawn_worker(ctx: Arc<Ctx>) {
    let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
    *CAPTURE_TX.lock() = Some(tx);
    std::thread::spawn(move || {
        log::debug!("剪贴板采集线程已就绪");
        while rx.recv().is_ok() {
            if ctx.exit.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let t0 = Instant::now();
            capture(&ctx);
            let ms = t0.elapsed().as_millis();
            if ms > 1500 {
                log::warn!("剪贴板采集耗时 {ms}ms（可能被其它程序的延迟渲染阻塞）");
            }
        }
        log::debug!("剪贴板采集线程退出");
    });
}

/// WM_CLIPBOARDUPDATE 里调用：只投递，不做任何剪贴板 API。
/// 通道容量为 1；满了说明已经有一个待处理通知，合并即可，不能像以前那样直接丢事件。
pub fn request_capture() {
    if let Some(tx) = CAPTURE_TX.lock().as_ref() {
        let _ = tx.try_send(());
    }
}

pub fn clipboard_sequence() -> u32 {
    unsafe { win::GetClipboardSequenceNumber() }
}

/// 读一份“序列号前后一致”的系统剪贴板快照，避免快照跨过一次外部改写。
fn snapshot_with_seq() -> Result<(u32, ClipboardSnapshot), String> {
    let mut last_err = String::new();
    for _ in 0..3 {
        let seq = clipboard_sequence();
        match sysclip::clipboard_snapshot() {
            Ok(snap) => {
                if clipboard_sequence() == seq {
                    return Ok((seq, snap));
                }
                last_err = "读取期间剪贴板持续变化".into();
            }
            Err(e) => last_err = e,
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    Err(last_err)
}

fn mark_handled(ctx: &Ctx, seq: u32) {
    *ctx.clipboard_handled_seq.lock() = Some(seq);
}

fn is_handled(ctx: &Ctx, seq: u32) -> bool {
    *ctx.clipboard_handled_seq.lock() == Some(seq)
}

fn prepare_history_entry(ctx: &Ctx, snapshot: &ClipboardSnapshot) -> Option<(String, String, Option<String>, Option<String>)> {
    let max = ctx.settings.read().clipboard.max_history_size;
    if max == 0 {
        return None;
    }
    let (thumb_w, thumb_h) = {
        let s = ctx.settings.read();
        (s.clipboard.thumbnail_width.max(32), s.clipboard.thumbnail_height.max(32))
    };

    // 1) Unicode 文本作为列表显示类型（快照里的其它格式仍完整保存在 formats BLOB）。
    if let Some(text) = snapshot.unicode_text() {
        let text = text.trim_end_matches('\0').to_string();
        if !text.trim().is_empty() && text.len() <= 200_000 {
            return Some(("text".into(), text, None, None));
        }
    }

    // 2) DIB / DIBV5 → PNG + 缩略图。
    if let Some(bmp) = snapshot.dib_bmp() {
        match image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp) {
            Ok(img) => {
                let (w, h) = (img.width(), img.height());
                let stamp = crate::store::Store::now();
                let dir = img_dir(ctx);
                let png_path = dir.join(format!("{stamp}.png"));
                let thumb_path = dir.join(format!("{stamp}_thumb.png"));
                if img.save(&png_path).is_err() {
                    log::warn!("图片写盘失败");
                    return None;
                }
                let thumb = img.thumbnail(thumb_w.clamp(48, 512), thumb_h.clamp(48, 384));
                let _ = thumb.save(&thumb_path);
                return Some((
                    "image".into(),
                    png_path.to_string_lossy().into_owned(),
                    Some(thumb_path.to_string_lossy().into_owned()),
                    Some(format!("{w}×{h}")),
                ));
            }
            Err(e) => log::debug!("DIB 解码失败: {e}"),
        }
    }

    // 3) 文件列表。
    let files = snapshot.files();
    if !files.is_empty() {
        return Some((
            "files".into(),
            files.join("\n"),
            None,
            Some(format!("{} 个文件", files.len())),
        ));
    }
    None
}

/// 把一份已经取得的剪贴板快照写入历史（调用方持有 clipboard_op 或采集锁）。
pub fn push_history_snapshot(ctx: &Ctx, snapshot: &ClipboardSnapshot, emit: bool) -> Option<i64> {
    let max = ctx.settings.read().clipboard.max_history_size;
    let (kind, content, thumb, meta) = prepare_history_entry(ctx, snapshot)?;
    let raw_bytes: usize = snapshot.formats.iter().map(|f| f.bytes.len()).sum();
    let formats = if raw_bytes <= MAX_HISTORY_SNAPSHOT_BYTES || kind != "image" {
        Some(snapshot.encode())
    } else {
        log::debug!("图片历史快照 {raw_bytes} 字节超过 BLOB 上限，粘贴时按 PNG 重建 DIB");
        None
    };
    let (id, count) = {
        let store = ctx.store.lock();
        (
            store.clipboard_push(
                &kind,
                &content,
                thumb.as_deref(),
                meta.as_deref(),
                formats.as_deref(),
                max,
            ),
            store.clipboard_count(),
        )
    };
    if id.is_some() && emit {
        let mut payload = json!({ "count": count, "kind": kind });
        if let Some(m) = meta {
            if kind == "image" {
                payload["size"] = json!(m);
            }
        }
        ctx.emit(routes::EVT_CLIPBOARD_UPDATED, payload);
    }
    id
}

/// 记录本次系统剪贴板状态；若序列号与上次已经处理的一致则不重复入历史。
fn ingest_locked(ctx: &Ctx, seq: u32, snapshot: &ClipboardSnapshot, emit: bool) {
    if is_handled(ctx, seq) {
        return;
    }
    mark_handled(ctx, seq);
    if snapshot.is_empty() {
        log::debug!("剪贴板为空，跳过历史采集");
        return;
    }
    if push_history_snapshot(ctx, snapshot, emit).is_none() {
        log::debug!("剪贴板快照没有可展示的文本/图片/文件类型");
    }
}

/// 采集线程入口：与动作事务共用同一把锁，事务结束后的通知按最终序列号直接丢弃。
pub fn capture(ctx: &Ctx) {
    let _gate = ctx.clipboard_op.lock();
    let (seq, snapshot) = match snapshot_with_seq() {
        Ok(v) => v,
        Err(e) => {
            log::warn!("剪贴板采集失败: {e}");
            return;
        }
    };
    ingest_locked(ctx, seq, &snapshot, true);
}

/// 用原系统剪贴板快照恢复，并做有限重试。返回是否最终成功。
fn restore_with_retry(original: &ClipboardSnapshot) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..3 {
        match sysclip::clipboard_write_snapshot(original) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = e;
                log::warn!("还原系统剪贴板第 {} 次失败: {last}", attempt + 1);
                std::thread::sleep(Duration::from_millis(15 * (attempt + 1) as u64));
            }
        }
    }
    Err(last)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestoreStatus {
    Stable,
    /// 复核期间剪贴板被其他程序换成了无关的新内容，必须保留对方内容而不是继续重写。
    Superseded,
}

fn same_format_identity(a: &ClipboardFormatBytes, b: &ClipboardFormatBytes) -> bool {
    if a.name.is_some() || b.name.is_some() {
        a.name == b.name
    } else {
        a.format == b.format
    }
}

/// 用来判断一份新快照是不是“本次操作内容被目标程序裁剪/降级”的产物，
/// 而不是用户或其它程序新复制的内容。CF_LOCALE 这类每个进程都可能相同的元数据不算。
fn is_related_snapshot(expected: &ClipboardSnapshot, now: &ClipboardSnapshot) -> bool {
    fn is_primary_format(f: &ClipboardFormatBytes) -> bool {
        // CF_TIFF / CF_OEMTEXT / CF_DIB / CF_RIFF / CF_WAVE / CF_UNICODETEXT / CF_HDROP / CF_DIBV5
        if matches!(f.format, 6 | 7 | 8 | 11 | 12 | 13 | 15 | 17) {
            return true;
        }
        let Some(name) = f.name.as_deref() else { return false; };
        // 这些 OLE/资源管理器元数据在不同次复制之间常完全相同，不能拿来证明“是本次内容”。
        ![
            "Preferred DropEffect",
            "Ole Private Data",
            "Object Descriptor",
            "Link Source",
            "Link Source Descriptor",
            "Embed Source",
            "Embedded Object",
        ]
        .iter()
        .any(|meta| name.eq_ignore_ascii_case(meta))
    }
    expected
        .formats
        .iter()
        .filter(|f| is_primary_format(f))
        .any(|want| {
            now.formats
                .iter()
                .any(|got| same_format_identity(want, got) && want.bytes == got.bytes)
        })
}

/// 还原后短时间复核：有的目标程序（OLE/RichEdit 等）在粘贴收尾时会再次声明剪贴板，
/// 把刚还原好的多格式数据裁成纯文本。只有新快照仍与本事务内容相关时才重新写回；
/// 若已被无关的新复制整体替换，则保留新内容并返回 Superseded。
/// 连续三个采样点序列号不再变化才认为稳定。
fn verify_restore_stable(
    original: &ClipboardSnapshot,
    mut seq: u32,
) -> (Result<RestoreStatus, String>, u32) {
    let preserves = |now: &ClipboardSnapshot| {
        if original.formats.is_empty() {
            now.is_empty()
        } else {
            original.preserves_all_from(now)
        }
    };
    let mut quiet = 0usize;
    let mut repairs = 0usize;
    while quiet < 3 {
        std::thread::sleep(Duration::from_millis(40));
        let now_seq = clipboard_sequence();
        if now_seq == seq {
            quiet += 1;
            continue;
        }
        let now = match sysclip::clipboard_snapshot() {
            Ok(s) => Some(s),
            Err(e) => {
                log::warn!("还原后复核剪贴板失败，准备重写: {e}");
                None
            }
        };
        if let Some(now) = now.as_ref() {
            if preserves(now) {
                seq = now_seq;
                quiet = 0;
                continue;
            }
            if !is_related_snapshot(original, now) {
                log::warn!(
                    "还原后剪贴板被其他程序整体替换（{} 种格式），保留新内容不再重写",
                    now.formats.len()
                );
                return (Ok(RestoreStatus::Superseded), now_seq);
            }
        }
        let now_len = now.as_ref().map(|s| s.formats.len()).unwrap_or(0);
        if repairs >= 4 {
            return (
                Err(format!(
                    "系统剪贴板连续 {} 次在还原后被改写（当前 {} 种格式，期望 {} 种）",
                    repairs + 1,
                    now_len,
                    original.formats.len()
                )),
                now_seq,
            );
        }
        repairs += 1;
        log::warn!(
            "还原后系统剪贴板又被改写（{} 种格式，目标 {} 种），第 {repairs} 次重新还原",
            now_len,
            original.formats.len()
        );
        if let Err(e) = restore_with_retry(original) {
            return (Err(e), clipboard_sequence());
        }
        seq = clipboard_sequence();
        quiet = 0;
    }
    match sysclip::clipboard_snapshot() {
        Ok(now) if preserves(&now) => (Ok(RestoreStatus::Stable), seq),
        Ok(now) if !is_related_snapshot(original, &now) => {
            log::warn!(
                "还原后剪贴板被其他程序整体替换（{} 种格式），保留新内容",
                now.formats.len()
            );
            (Ok(RestoreStatus::Superseded), clipboard_sequence())
        }
        Ok(now) => (
            Err(format!(
                "系统剪贴板被其他程序持续改写，重写 {} 次后仍与操作前不一致（当前 {} 种格式，期望 {} 种）",
                repairs,
                now.formats.len(),
                original.formats.len()
            )),
            clipboard_sequence(),
        ),
        Err(e) => (Err(format!("还原后无法复核系统剪贴板：{e}")), clipboard_sequence()),
    }
}

/// 事务闭包可写的状态：记录本事务最后写入/观察到的剪贴板序列号与内容。
/// 结束前若序列号又变了，用它区分“目标程序对本次内容的收尾改写”和“无关第三方新复制”。
#[derive(Default)]
pub(crate) struct TransactionState {
    last_seq: Option<u32>,
    last_snapshot: Option<ClipboardSnapshot>,
}

impl TransactionState {
    pub(crate) fn note_sequence(&mut self, seq: u32, snapshot: &ClipboardSnapshot) {
        self.last_seq = Some(seq);
        self.last_snapshot = Some(snapshot.clone());
    }

    fn write_snapshot(&mut self, snapshot: &ClipboardSnapshot) -> Result<(), String> {
        let result = sysclip::clipboard_write_snapshot(snapshot);
        // 即使中途失败，EmptyClipboard / 部分 SetClipboardData 也可能已经改了序列号；
        // 记下当前状态，结束时才能还原这份半成品（或识别期间第三方的新写入）。
        self.last_seq = Some(clipboard_sequence());
        self.last_snapshot = Some(snapshot.clone());
        result
    }

    fn is_superseded(&self, start_seq: u32, current_seq: u32) -> bool {
        if current_seq == start_seq || self.last_seq == Some(current_seq) {
            return false;
        }
        let Some(expected) = self.last_snapshot.as_ref() else {
            // 闭包还没来得及写自己的内容，序列号就变了：是第三方写入。
            return true;
        };
        match sysclip::clipboard_snapshot() {
            Ok(now) => !is_related_snapshot(expected, &now),
            Err(e) => {
                log::warn!("事务结束时无法读取剪贴板，按第三方改写处理: {e}");
                true
            }
        }
    }
}

/// 在一个串行事务中借用系统剪贴板。闭包只能修改剪贴板、读拷贝结果；
/// 离开时无论闭包返回 Ok / Err 还是发生可展开的 panic，都还原进入前的完整多格式快照；
/// 只有剪贴板已被无关的第三方内容整体替换时才保留当前内容。
/// （release 配置为 panic=abort，进程直接被终止的情况无法由进程内代码兜底。）
pub(crate) fn transact<T, F>(ctx: &Ctx, f: F) -> Result<T, String>
where
    F: FnOnce(&mut TransactionState) -> Result<T, ClipboardOpError>,
{
    let _gate = ctx.clipboard_op.lock();
    let (start_seq, original) = snapshot_with_seq()?;
    log::debug!(
        "剪贴板事务开始 seq={start_seq} formats={:?}",
        original.formats.iter().map(|f| (f.format, f.name.as_deref(), f.bytes.len())).collect::<Vec<_>>()
    );
    // 如果系统剪贴板刚被别的程序改过、监听线程还没来得及采集，先补记一次。
    ingest_locked(ctx, start_seq, &original, true);
    if original.has_unrestorable_handles() {
        return Err(format!(
            "当前系统剪贴板含无法完整还原的格式（{}），为避免丢失原内容已取消本次操作",
            original
                .skipped_handles
                .iter()
                .map(|f| format!("0x{f:04x}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let mut tx = TransactionState::default();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut tx)));
    let current_seq = clipboard_sequence();
    if let Ok(Err(ref e)) = outcome {
        if e.keep_current {
            // 等待复制结果时发现是别的程序写了剪贴板：不回滚、不把外部内容记作槽位结果；
            // 保持 handled_seq 为事务前序列号，让采集线程稍后把第三方的这次复制正常记入历史。
            log::warn!("剪贴板事务放弃还原，保留第三方写入: {}", e.message);
            return Err(e.message.clone());
        }
    }
    let superseded_by_third_party = tx.is_superseded(start_seq, current_seq);
    if superseded_by_third_party {
        log::warn!(
            "剪贴板事务期间被其他程序改写（seq {start_seq} -> {current_seq}），保留当前内容不再还原"
        );
    }
    let (restore_result, final_seq): (Result<RestoreStatus, String>, u32) = if superseded_by_third_party {
        (Ok(RestoreStatus::Superseded), current_seq)
    } else if current_seq != start_seq {
        match restore_with_retry(&original) {
            Ok(()) => verify_restore_stable(&original, clipboard_sequence()),
            Err(e) => (Err(e), current_seq),
        }
    } else {
        (Ok(RestoreStatus::Stable), start_seq)
    };
    log::debug!(
        "剪贴板事务结束 seq={final_seq} restore={restore_result:?} formats={:?}",
        sysclip::clipboard_snapshot()
            .map(|s| s.formats.iter().map(|f| (f.format, f.name.clone(), f.bytes.len())).collect::<Vec<_>>())
            .unwrap_or_default()
    );
    // 自己产生的临时内容与还原事件记作已处理；Superseded（被第三方替换）时不能吞掉对方的新序列号。
    if !matches!(restore_result, Ok(RestoreStatus::Superseded)) {
        mark_handled(ctx, final_seq);
    }

    match outcome {
        Err(payload) => {
            if let Err(e) = restore_result {
                log::error!("动作 panic 后还原系统剪贴板失败: {e}");
            }
            std::panic::resume_unwind(payload);
        }
        Ok(Ok(value)) => match restore_result {
            Ok(_) => Ok(value),
            Err(e) => {
                log::error!("动作完成，但还原系统剪贴板失败: {e}");
                Err(format!("操作已完成，但还原系统剪贴板失败：{e}"))
            }
        },
        Ok(Err(op_err)) => match restore_result {
            Ok(_) => Err(op_err.message),
            Err(e) => Err(format!("{}；另外还原系统剪贴板失败：{e}", op_err.message)),
        },
    }
}

/// 等目标应用完成复制并产生新的稳定快照。调用方必须处于 transact 闭包内。
fn owner_is_foreign(owner_pid: u32, target_pid: u32) -> bool {
    owner_pid != 0
        && target_pid != 0
        && owner_pid != target_pid
        && owner_pid != std::process::id()
}

pub fn wait_for_copy_result(
    before_seq: u32,
    target_pid: u32,
    timeout: Duration,
) -> Result<(ClipboardSnapshot, u32), ClipboardOpError> {
    let deadline = Instant::now() + timeout;
    loop {
        let seq = clipboard_sequence();
        if seq != before_seq {
            match sysclip::clipboard_snapshot() {
                Ok(snapshot) if clipboard_sequence() == seq => {
                    // 目标应用正常回写时，剪贴板 owner 属于目标进程（少数程序用 NULL owner，兼容放行）。
                    // 若 owner 明确来自另一个进程，说明是剪贴板工具/其它应用插入，不能贪图这份内容。
                    let owner = unsafe { win::GetClipboardOwner() };
                    let owner_pid = if owner != 0 { win::window_pid(owner) } else { 0 };
                    if owner_is_foreign(owner_pid, target_pid) {
                        let msg = format!(
                            "复制取消：剪贴板被另一个程序（pid {owner_pid}）改写，已保留它的内容"
                        );
                        log::warn!("{msg}");
                        return Err(ClipboardOpError::keep_current(msg));
                    }
                    return Ok((snapshot, seq));
                }
                Ok(_) => {}
                Err(e) => log::debug!("读取复制结果失败，重试: {e}"),
            }
        }
        if Instant::now() >= deadline {
            return Err(format!("等待复制结果超时（{}ms）", timeout.as_millis()).into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn copy_timeout() -> Duration {
    COPY_WAIT_TIMEOUT
}

/// 把历史条目还原成可写入系统剪贴板的多格式快照。
/// 新记录直接使用采集时保存的完整快照；旧记录按 kind/content 生成等价的单格式快照。
pub fn snapshot_from_entry(entry: &ClipEntry) -> Result<ClipboardSnapshot, String> {
    if let Some(raw) = entry.formats.as_deref() {
        if let Some(snapshot) = ClipboardSnapshot::decode(raw) {
            return Ok(snapshot);
        }
        log::warn!("历史记录 #{} 的 formats 快照损坏，回退到 kind/content", entry.id);
    }
    match entry.kind.as_str() {
        "image" => {
            let img = image::open(&entry.content)
                .map_err(|e| format!("读取图片历史失败：{e}"))?;
            let rgba = img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            ClipboardSnapshot::from_rgba(w, h, rgba.as_raw())
                .ok_or_else(|| "图片历史转换为剪贴板 DIB 失败".into())
        }
        "files" => {
            let paths: Vec<String> = entry
                .content
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            ClipboardSnapshot::from_files(&paths)
                .ok_or_else(|| "文件历史里没有有效路径".into())
        }
        _ => {
            if entry.content.is_empty() {
                Err("历史文本为空".into())
            } else {
                Ok(ClipboardSnapshot::from_text(&entry.content))
            }
        }
    }
}

/// 临时写入一个内部快照，合成粘贴键，等待目标读取后由 transact 自动还原原系统剪贴板。
pub fn paste_snapshot(
    ctx: &Ctx,
    snapshot: &ClipboardSnapshot,
    plain: bool,
) -> Result<(), String> {
    let payload = if plain {
        snapshot.plain_text_only().ok_or_else(|| "这个槽位/历史不含可用的 Unicode 文本".to_string())?
    } else {
        snapshot.clone()
    };
    if payload.is_empty() {
        return Err("没有可粘贴的剪贴板内容".into());
    }
    transact(ctx, |tx| {
        tx.write_snapshot(&payload)
            .map_err(|e| format!("把槽位内容临时写入系统剪贴板失败：{e}"))?;
        // 与系统剪贴板数据就绪确认（SetClipboardData 成功后数据已可读），再合成按键。
        std::thread::sleep(Duration::from_millis(20));
        crate::dispatch::send_clipboard_paste_keys(plain);
        // 普通 Edit/Chromium/Office 会异步处理粘贴消息；给目标足够时间读取后再还原。
        std::thread::sleep(PASTE_SETTLE);
        Ok(())
    })
}

/// 历史窗口点击“粘贴”使用同一套事务，不再把历史内容永久留在系统剪贴板。
pub fn paste_history_entry(ctx: &Ctx, entry: &ClipEntry, plain: bool) -> Result<(), String> {
    let snapshot = snapshot_from_entry(entry)?;
    // 图片和文件列表都是完整快照语义：纯文本模式不能把 HDROP 降级成路径字符串。
    let effective_plain = plain && !matches!(entry.kind.as_str(), "image" | "files");
    paste_snapshot(ctx, &snapshot, effective_plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_entry_fallback_keeps_text() {
        let entry = ClipEntry {
            id: 1,
            kind: "text".into(),
            content: "hello".into(),
            thumb: None,
            meta: None,
            created_at: 0,
            formats: None,
        };
        let snap = snapshot_from_entry(&entry).unwrap();
        assert_eq!(snap.unicode_text().as_deref(), Some("hello"));
    }

    #[test]
    fn history_entry_prefers_stored_full_snapshot() {
        let mut snap = ClipboardSnapshot::from_text("hello");
        snap.formats.push(crate::sysclip::ClipboardFormatBytes {
            format: 0xC001,
            name: Some("HTML Format".into()),
            bytes: b"<b>hello</b>".to_vec(),
        });
        let entry = ClipEntry {
            id: 2,
            kind: "text".into(),
            content: "hello".into(),
            thumb: None,
            meta: None,
            created_at: 0,
            formats: Some(snap.encode()),
        };
        assert_eq!(snapshot_from_entry(&entry).unwrap(), snap);
    }

    #[test]
    fn copy_owner_check_distinguishes_target_and_foreign_writers() {
        let target = 4242;
        assert!(!owner_is_foreign(target, target));
        assert!(!owner_is_foreign(0, target)); // 部分旧程序以 NULL owner 写剪贴板，兼容
        assert!(!owner_is_foreign(std::process::id(), target));
        assert!(owner_is_foreign(9876, target));
        assert!(!owner_is_foreign(9876, 0));
    }

    #[test]
    fn every_gdi_or_display_handle_format_is_rejected_before_writing() {
        for fmt in [2u32, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E, 0x300, 0x3FF] {
            assert!(
                crate::sysclip::is_gdi_handle_clipboard_format(fmt),
                "格式 0x{fmt:04x} 必须被视为不可直接内存化"
            );
        }
        for fmt in [1u32, 8, 13, 15, 16, 17, 0xC000] {
            assert!(
                !crate::sysclip::is_gdi_handle_clipboard_format(fmt),
                "格式 0x{fmt:04x} 应按内存块处理"
            );
        }
    }

    #[test]
    fn derivative_rewrite_is_related_but_unrelated_copy_is_not() {
        let original = ClipboardSnapshot::from_text("original text");
        let mut rich = original.clone();
        rich.formats.push(ClipboardFormatBytes {
            format: 0xC001,
            name: Some("HTML Format".into()),
            bytes: b"<b>original text</b>".to_vec(),
        });
        // RichEdit 等把多格式还原裁剪回原文本：仍是本次内容的降级，应允许修复。
        assert!(is_related_snapshot(&rich, &original));

        // 用户/其它程序新复制了一段不同的文本；即使 CF_LOCALE 之类的元数据碰巧相同也不算相关。
        let mut unrelated = ClipboardSnapshot::from_text("another text");
        unrelated.formats.push(ClipboardFormatBytes {
            format: 0x0010,
            name: None,
            bytes: vec![0x09, 0x08, 0, 0],
        });
        rich.formats.push(ClipboardFormatBytes {
            format: 0x0010,
            name: None,
            bytes: vec![0x09, 0x08, 0, 0],
        });
        assert!(!is_related_snapshot(&rich, &unrelated));
        assert!(!is_related_snapshot(&ClipboardSnapshot::default(), &unrelated));

        // 两次复制不同文件时 "Preferred DropEffect" 往往一样，但 HDROP 不同，不能误判为相关。
        let mut files_a = ClipboardSnapshot::from_files(&["C:\\a.txt".into()]).unwrap();
        let mut files_b = ClipboardSnapshot::from_files(&["D:\\b.txt".into()]).unwrap();
        for snap in [&mut files_a, &mut files_b] {
            snap.formats.push(ClipboardFormatBytes {
                format: 0xC002,
                name: Some("Preferred DropEffect".into()),
                bytes: vec![1, 0, 0, 0],
            });
        }
        assert!(!is_related_snapshot(&files_a, &files_b));
    }

    #[test]
    fn transaction_state_recognizes_its_own_last_sequence() {
        let mut tx = TransactionState::default();
        assert!(!tx.is_superseded(10, 10));
        assert!(tx.is_superseded(10, 11)); // 自己尚未写过，序列号变化只能来自外部
        let snap = ClipboardSnapshot::from_text("slot content");
        tx.note_sequence(11, &snap);
        assert!(!tx.is_superseded(10, 11));
    }
}
