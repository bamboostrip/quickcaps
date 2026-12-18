//! 系统剪贴板的完整内存快照。
//!
//! 业务层（槽位、历史记录、兼容动作）不应只保存/还原 `CF_UNICODETEXT`：
//! Excel、浏览器、截图工具和资源管理器经常同时在系统剪贴板里放多种格式。
//! 本模块把可内存化的格式各自复制为独立字节，并能在稍后重新写回系统剪贴板。

#![allow(clippy::chunks_exact_to_as_chunks)] // 与仓库其余代码一致，保留较低 Rust MSRV。
#![allow(clippy::upper_case_acronyms)] // Win32 结构名保持与头文件一致。

use crate::win;
use std::ffi::c_void;

/// 一个剪贴板格式的独立内存副本。`name` 用于 >= 0xC000 的注册格式：
/// Windows 不保证两次打开剪贴板之间注册格式 ID 保持不变，写回时按名字重新解析。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFormatBytes {
    pub format: u32,
    pub name: Option<String>,
    pub bytes: Vec<u8>,
}

/// 系统剪贴板的完整内存快照。它不是系统剪贴板句柄的集合；
/// 后续可以在系统剪贴板被清空、占用或改写后，把这组字节重新写回。
#[derive(Clone, Debug, Default)]
pub struct ClipboardSnapshot {
    pub formats: Vec<ClipboardFormatBytes>,
    /// 本轮系统剪贴板里无法完整内存化的格式：未转换的 GDI/owner-display 句柄，
    /// 或读取失败、锁定失败、大小超限的格式。只用于判断能否安全事务，
    /// 不作为历史格式持久化，也不参与还原后的等价比较。
    pub skipped_handles: Vec<u32>,
}

impl PartialEq for ClipboardSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.formats == other.formats
    }
}

impl Eq for ClipboardSnapshot {}

const MAX_CLIPBOARD_FORMAT_BYTES: usize = 50 * 1024 * 1024;
const CLIPBOARD_SNAPSHOT_MAGIC: &[u8; 8] = b"CKCLIP01";

/// 纯 GDI 句柄格式不能跨进程/跨次 OpenClipboard 保存原始字节后原样放回。
/// 这与原版保存队列里的跳过清单一致；真正可恢复的图片通常同时有 CF_DIB / CF_DIBV5。
pub(crate) fn is_gdi_handle_clipboard_format(fmt: u32) -> bool {
    matches!(fmt, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E)
        || (0x0300..=0x03FF).contains(&fmt)
}

impl ClipboardSnapshot {
    pub fn is_empty(&self) -> bool {
        self.formats.is_empty()
    }

    /// 是否存在无法转换的 GDI 句柄格式。即使同时还带有文本/DIB，继续事务也会永久丢掉这些格式；
    /// 因此只要有残留句柄就取消操作，不能静默降级。
    pub fn has_unrestorable_handles(&self) -> bool {
        !self.skipped_handles.is_empty()
    }

    /// 还原后的系统剪贴板可以自动合成额外的只读格式，但操作前快照里的每个格式都必须逐字节还在。
    pub fn preserves_all_from(&self, restored: &Self) -> bool {
        self.formats.iter().all(|want| {
            restored.formats.iter().any(|got| {
                let same_id = if want.name.is_some() { want.name == got.name } else { want.format == got.format };
                same_id && want.bytes == got.bytes
            })
        })
    }

    #[allow(dead_code)]
    pub fn has_format(&self, fmt: u32) -> bool {
        self.formats.iter().any(|f| f.format == fmt)
    }

    pub fn unicode_text(&self) -> Option<String> {
        let bytes = &self
            .formats
            .iter()
            .find(|f| f.format == win::CF_UNICODETEXT)?
            .bytes;
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// 只保留 Unicode 文本格式的纯文本快照。
    pub fn plain_text_only(&self) -> Option<Self> {
        let text = self.unicode_text()?;
        if text.is_empty() {
            return None;
        }
        Some(Self::from_text(&text))
    }

    #[allow(dead_code)]
    pub fn dib_bytes(&self) -> Option<&[u8]> {
        self.formats
            .iter()
            .find(|f| f.format == win::CF_DIB)
            .or_else(|| self.formats.iter().find(|f| f.format == win::CF_DIBV5))
            .map(|f| f.bytes.as_slice())
    }

    /// 把快照里的 CF_DIB / CF_DIBV5 包装成完整 BMP 文件字节，供 image 解码。
    pub fn dib_bmp(&self) -> Option<Vec<u8>> {
        for fmt in [win::CF_DIB, win::CF_DIBV5] {
            if let Some(dib) = self.formats.iter().find(|f| f.format == fmt).map(|f| &f.bytes) {
                match crate::dib::dib_to_bmp(dib) {
                    Some(bmp) => return Some(bmp),
                    None => log::debug!("DIB(fmt={fmt}) 头部不可识别，尝试下一种格式"),
                }
            }
        }
        None
    }

    pub fn files(&self) -> Vec<String> {
        let Some(f) = self.formats.iter().find(|f| f.format == win::CF_HDROP) else {
            return Vec::new();
        };
        parse_dropfiles(&f.bytes)
    }

    pub fn from_text(text: &str) -> Self {
        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let mut bytes = Vec::with_capacity(units.len() * 2);
        for unit in units {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        Self {
            formats: vec![ClipboardFormatBytes {
                format: win::CF_UNICODETEXT,
                name: None,
                bytes,
            }],
            skipped_handles: Vec::new(),
        }
    }

    pub fn from_files(paths: &[String]) -> Option<Self> {
        if paths.is_empty() {
            return None;
        }
        // DROPFILES(20 字节) + 双 null 结尾的 UTF-16 路径串
        let mut names: Vec<u16> = Vec::new();
        for p in paths {
            names.extend(p.encode_utf16());
            names.push(0);
        }
        names.push(0);
        let header = 20usize;
        let mut bytes = vec![0u8; header + names.len() * 2];
        bytes[0..4].copy_from_slice(&(header as u32).to_le_bytes()); // pFiles
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide = TRUE
        for (i, unit) in names.iter().enumerate() {
            let o = header + i * 2;
            bytes[o..o + 2].copy_from_slice(&unit.to_le_bytes());
        }
        Some(Self {
            formats: vec![ClipboardFormatBytes {
                format: win::CF_HDROP,
                name: None,
                bytes,
            }],
            skipped_handles: Vec::new(),
        })
    }

    /// 将 RGBA 图片做成 32 位、自下而上的 CF_DIB 快照。
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Self> {
        let pixels = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        if w == 0 || h == 0 || rgba.len() < pixels {
            return None;
        }
        let header = 40usize;
        let mut bytes = vec![0u8; header + pixels];
        bytes[0..4].copy_from_slice(&40u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&(w as i32).to_le_bytes());
        bytes[8..12].copy_from_slice(&(h as i32).to_le_bytes());
        bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&32u16.to_le_bytes());
        bytes[20..24].copy_from_slice(&(pixels as u32).to_le_bytes());
        // RGBA → BGRA，并按行倒序（DIB 是 bottom-up）
        for y in 0..h as usize {
            let src_row = &rgba[(h as usize - 1 - y) * w as usize * 4..];
            let o = header + y * w as usize * 4;
            for x in 0..w as usize {
                let s = &src_row[x * 4..x * 4 + 4];
                bytes[o + x * 4] = s[2];
                bytes[o + x * 4 + 1] = s[1];
                bytes[o + x * 4 + 2] = s[0];
                bytes[o + x * 4 + 3] = s[3];
            }
        }
        Some(Self {
            formats: vec![ClipboardFormatBytes { format: win::CF_DIB, name: None, bytes }],
            skipped_handles: Vec::new(),
        })
    }

    /// 紧凑二进制编码，供历史记录持久化；不把系统句柄或不稳定的地址写入数据库。
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(CLIPBOARD_SNAPSHOT_MAGIC);
        out.extend_from_slice(&(self.formats.len() as u32).to_le_bytes());
        for f in &self.formats {
            out.extend_from_slice(&f.format.to_le_bytes());
            match &f.name {
                Some(name) => {
                    let units: Vec<u16> = name.encode_utf16().collect();
                    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
                    for u in units {
                        out.extend_from_slice(&u.to_le_bytes());
                    }
                }
                None => out.extend_from_slice(&u32::MAX.to_le_bytes()),
            }
            out.extend_from_slice(&(f.bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(&f.bytes);
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Option<Self> {
        fn take<'a>(raw: &'a [u8], pos: &mut usize, n: usize) -> Option<&'a [u8]> {
            let end = pos.checked_add(n)?;
            let out = raw.get(*pos..end)?;
            *pos = end;
            Some(out)
        }
        fn take_u32(raw: &[u8], pos: &mut usize) -> Option<u32> {
            let b = take(raw, pos, 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        let mut pos = 0usize;
        if take(raw, &mut pos, 8)? != CLIPBOARD_SNAPSHOT_MAGIC {
            return None;
        }
        let count = take_u32(raw, &mut pos)? as usize;
        if count > 4096 {
            return None;
        }
        let mut formats = Vec::with_capacity(count);
        for _ in 0..count {
            let format = take_u32(raw, &mut pos)?;
            let name_len = take_u32(raw, &mut pos)?;
            let name = if name_len == u32::MAX {
                None
            } else {
                let n = name_len as usize;
                if n > 1024 {
                    return None;
                }
                let b = take(raw, &mut pos, n.checked_mul(2)?)?;
                let units: Vec<u16> = b
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                Some(String::from_utf16_lossy(&units))
            };
            let len_b = take(raw, &mut pos, 8)?;
            let len = u64::from_le_bytes(len_b.try_into().ok()?);
            let len = usize::try_from(len).ok()?;
            if len > MAX_CLIPBOARD_FORMAT_BYTES {
                return None;
            }
            let bytes = take(raw, &mut pos, len)?.to_vec();
            formats.push(ClipboardFormatBytes { format, name, bytes });
        }
        if pos != raw.len() {
            return None;
        }
        Some(Self { formats, skipped_handles: Vec::new() })
    }
}

fn parse_dropfiles(buf: &[u8]) -> Vec<String> {
    if buf.len() < 20 {
        return Vec::new();
    }
    let p_files = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let wide = i32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]) != 0;
    if wide {
        let mut off = p_files;
        let mut files = Vec::new();
        while off + 1 < buf.len() {
            let start = off;
            while off + 1 < buf.len() && !(buf[off] == 0 && buf[off + 1] == 0) {
                off += 2;
            }
            if off == start {
                break;
            }
            let units: Vec<u16> = buf[start..off]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            files.push(String::from_utf16_lossy(&units));
            off += 2;
            if files.len() > 4096 {
                break;
            }
        }
        return files;
    }
    // 旧式 ANSI DROPFILES：按单字节 NUL 分隔。
    let mut off = p_files;
    let mut files = Vec::new();
    while off < buf.len() {
        let start = off;
        while off < buf.len() && buf[off] != 0 {
            off += 1;
        }
        if off == start {
            break;
        }
        files.push(String::from_utf8_lossy(&buf[start..off]).into_owned());
        off += 1;
        if files.len() > 4096 {
            break;
        }
    }
    files
}

#[repr(C)]
struct BITMAP {
    bm_type: i32,
    bm_width: i32,
    bm_height: i32,
    bm_width_bytes: i32,
    bm_planes: u16,
    bm_bits_pixel: u16,
    bm_bits: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BITMAPINFOHEADER {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetObjectW(h: isize, c: i32, out: *mut c_void) -> i32;
    fn GetDIBits(
        hdc: isize,
        hbm: isize,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        bmi: *mut BITMAPINFOHEADER,
        usage: u32,
    ) -> i32;
}

/// 老程序有时只提供 CF_BITMAP 的 HBITMAP（没有 CF_DIB）。把像素转成标准的 32 位 CF_DIB，
/// 这样快照就不再为空；写回 CF_DIB 后 Windows 也能为只读旧格式的消费者合成位图。
unsafe fn bitmap_handle_to_dib(hbm: isize) -> Option<Vec<u8>> {
    if hbm == 0 {
        return None;
    }
    let mut bm: BITMAP = std::mem::zeroed();
    if GetObjectW(
        hbm,
        std::mem::size_of::<BITMAP>() as i32,
        &mut bm as *mut BITMAP as *mut c_void,
    ) == 0
        || bm.bm_width <= 0
        || bm.bm_height == 0
    {
        return None;
    }
    let hdc = GetDC(0);
    if hdc == 0 {
        return None;
    }
    let mut header = BITMAPINFOHEADER {
        bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        bi_width: bm.bm_width,
        bi_height: bm.bm_height,
        bi_planes: 1,
        bi_bit_count: 32,
        bi_compression: 0, // BI_RGB
        ..Default::default()
    };
    let lines = bm.bm_height.unsigned_abs();
    let ok = GetDIBits(hdc, hbm, 0, lines, std::ptr::null_mut(), &mut header, 0);
    let mut size = header.bi_size_image as usize;
    if size == 0 {
        size = (bm.bm_width as usize)
            .saturating_mul(lines as usize)
            .saturating_mul(4);
    }
    if ok == 0 || size == 0 {
        ReleaseDC(0, hdc);
        return None;
    }
    let mut pixels = vec![0u8; size];
    let mut header2 = BITMAPINFOHEADER {
        bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        bi_width: bm.bm_width,
        bi_height: bm.bm_height,
        bi_planes: 1,
        bi_bit_count: 32,
        bi_compression: 0,
        ..Default::default()
    };
    let ok = GetDIBits(
        hdc,
        hbm,
        0,
        lines,
        pixels.as_mut_ptr() as *mut c_void,
        &mut header2,
        0,
    );
    ReleaseDC(0, hdc);
    if ok == 0 {
        return None;
    }
    let mut bytes = vec![0u8; 40 + pixels.len()];
    bytes[0..4].copy_from_slice(&header2.bi_size.to_le_bytes());
    bytes[4..8].copy_from_slice(&header2.bi_width.to_le_bytes());
    bytes[8..12].copy_from_slice(&header2.bi_height.to_le_bytes());
    bytes[12..14].copy_from_slice(&header2.bi_planes.to_le_bytes());
    bytes[14..16].copy_from_slice(&header2.bi_bit_count.to_le_bytes());
    bytes[16..20].copy_from_slice(&header2.bi_compression.to_le_bytes());
    bytes[20..24].copy_from_slice(&header2.bi_size_image.to_le_bytes());
    bytes[40..].copy_from_slice(&pixels);
    Some(bytes)
}

/// 读取系统剪贴板的所有可内存化格式，返回彼此独立的字节副本。
/// 调用方应持有引擎的 clipboard_op 事务锁，避免自己的写入被当成外部内容。
pub fn clipboard_snapshot() -> Result<ClipboardSnapshot, String> {
    unsafe {
        if !win::open_clipboard_retry() {
            return Err(format!("OpenClipboard 失败（Win32 {}）", win::GetLastError()));
        }
        let mut formats = Vec::new();
        let mut skipped_handles = Vec::new();
        let mut converted_bitmap: Option<Vec<u8>> = None;
        let mut fmt = 0u32;
        loop {
            fmt = win::EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            if is_gdi_handle_clipboard_format(fmt) {
                if fmt == 2 || fmt == 0x82 {
                    // CF_BITMAP / CF_DSPBITMAP：把 HBITMAP 像素转成可持久化的 CF_DIB。
                    let h = win::GetClipboardData(fmt);
                    if let Some(dib) = bitmap_handle_to_dib(h) {
                        converted_bitmap.get_or_insert(dib);
                    } else {
                        skipped_handles.push(fmt);
                    }
                } else {
                    skipped_handles.push(fmt);
                }
                continue;
            }
            let h = win::GetClipboardData(fmt);
            if h == 0 {
                log::warn!(
                    "GetClipboardData 失败（格式 {fmt}，Win32 {}），标记为不可还原",
                    win::GetLastError()
                );
                skipped_handles.push(fmt);
                continue;
            }
            let size = win::GlobalSize(h);
            if size == 0 || size > MAX_CLIPBOARD_FORMAT_BYTES {
                log::warn!("剪贴板格式 {fmt} 大小 {size} 为 0 或超过快照上限，标记为不可还原");
                skipped_handles.push(fmt);
                continue;
            }
            let ptr = win::GlobalLock(h) as *const u8;
            if ptr.is_null() {
                log::warn!("GlobalLock 失败，标记剪贴板格式 {fmt} 为不可还原");
                skipped_handles.push(fmt);
                continue;
            }
            let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
            let _ = win::GlobalUnlock(h);
            let name = if fmt >= 0xC000 {
                let mut buf = [0u16; 256];
                let n = win::GetClipboardFormatNameW(fmt, buf.as_mut_ptr(), buf.len() as i32);
                if n > 0 {
                    Some(win::from_wide(&buf[..n as usize]))
                } else {
                    None
                }
            } else {
                None
            };
            formats.push(ClipboardFormatBytes { format: fmt, name, bytes });
        }
        let _ = win::CloseClipboard();
        if let Some(dib) = converted_bitmap {
            if !formats.iter().any(|f| f.format == win::CF_DIB) {
                formats.push(ClipboardFormatBytes { format: win::CF_DIB, name: None, bytes: dib });
            } else {
                // 原剪贴板本就有 CF_DIB，CF_BITMAP 只是冗余表示。
                skipped_handles.retain(|f| *f != 2 && *f != 0x82);
            }
        }
        Ok(ClipboardSnapshot { formats, skipped_handles })
    }
}

/// 用一组独立的字节副本替换系统剪贴板（先 Open + Empty，再逐格式写回）。
/// 任一格式失败都会返回 Err 并记录日志；调用方负责保存/恢复事务和重试。
pub fn clipboard_write_snapshot(snapshot: &ClipboardSnapshot) -> Result<(), String> {
    unsafe {
        if !win::open_clipboard_retry() {
            return Err(format!("OpenClipboard 失败（Win32 {}）", win::GetLastError()));
        }
        if win::EmptyClipboard() == 0 {
            let code = win::GetLastError();
            let _ = win::CloseClipboard();
            return Err(format!("EmptyClipboard 失败（Win32 {code}）"));
        }
        let mut written = Vec::<u32>::new();
        let mut failures = Vec::<String>::new();
        for f in &snapshot.formats {
            if f.bytes.is_empty() || f.bytes.len() > MAX_CLIPBOARD_FORMAT_BYTES {
                failures.push(format!("格式 {} 大小非法（{} 字节）", f.format, f.bytes.len()));
                continue;
            }
            let fmt = if let Some(name) = f.name.as_deref().filter(|s| !s.is_empty()) {
                let w = win::wide(name);
                let id = win::RegisterClipboardFormatW(w.as_ptr());
                if id == 0 {
                    // 前缀 + 动态名 + 通用失败后缀：英文表分别翻译，动态名保持原样。
                    failures.push(format!("注册剪贴板格式 {:?} 失败", name));
                    continue;
                }
                id
            } else {
                f.format
            };
            if fmt == 0 {
                failures.push(format!("格式 {} 解析后的 ID 为 0", f.format));
                continue;
            }
            if is_gdi_handle_clipboard_format(fmt) {
                failures.push(format!("格式 {fmt} 是句柄类型，不能直接写回"));
                continue;
            }
            if written.contains(&fmt) {
                continue;
            }
            let h = win::GlobalAlloc(win::GMEM_MOVEABLE | win::GMEM_ZEROINIT, f.bytes.len());
            if h == 0 {
                failures.push(format!("GlobalAlloc 失败（格式 {fmt}，{} 字节）", f.bytes.len()));
                continue;
            }
            let dst = win::GlobalLock(h) as *mut u8;
            if dst.is_null() {
                failures.push(format!("GlobalLock 失败（格式 {fmt}）"));
                let _ = win::GlobalFree(h);
                continue;
            }
            std::ptr::copy_nonoverlapping(f.bytes.as_ptr(), dst, f.bytes.len());
            let _ = win::GlobalUnlock(h);
            if win::SetClipboardData(fmt, h) == 0 {
                let code = win::GetLastError();
                failures.push(format!("SetClipboardData 失败（格式 {fmt}，Win32 {code}）"));
                let _ = win::GlobalFree(h);
                continue;
            }
            written.push(fmt);
        }
        let _ = win::CloseClipboard();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("；"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::{CF_UNICODETEXT, CF_DIB};

    #[test]
    fn snapshot_roundtrip_preserves_multiple_formats() {
        let html = ClipboardFormatBytes {
            format: 0xC001,
            name: Some("HTML Format".into()),
            bytes: b"Version:0.9\r\n<HTML>clip</HTML>".to_vec(),
        };
        let snap = ClipboardSnapshot {
            formats: vec![
                ClipboardSnapshot::from_text("你好 clipboard").formats[0].clone(),
                ClipboardFormatBytes { format: CF_DIB, name: None, bytes: vec![1, 2, 3, 4, 5] },
                html,
            ],
            skipped_handles: Vec::new(),
        };
        let raw = snap.encode();
        assert_eq!(ClipboardSnapshot::decode(&raw), Some(snap));
    }

    #[test]
    fn snapshot_decode_rejects_truncated_or_bad_magic() {
        let raw = ClipboardSnapshot::from_text("abc").encode();
        assert_eq!(ClipboardSnapshot::decode(&raw[..raw.len() - 1]), None);
        let mut bad = raw;
        bad[0] ^= 0xff;
        assert_eq!(ClipboardSnapshot::decode(&bad), None);
    }

    #[test]
    fn text_is_only_unicode_text_format() {
        let snap = ClipboardSnapshot::from_text("A\r\nB");
        assert_eq!(snap.unicode_text().as_deref(), Some("A\r\nB"));
        assert!(snap.has_format(CF_UNICODETEXT));
        assert_eq!(snap.formats.len(), 1);
        let plain = ClipboardSnapshot::plain_text_only(&snap).unwrap();
        assert_eq!(plain, snap);
    }

    #[test]
    fn files_roundtrip_preserve_unicode_paths() {
        let paths = vec![r"C:\测试\a.txt".to_string(), r"D:\b c.bin".to_string()];
        let snap = ClipboardSnapshot::from_files(&paths).unwrap();
        assert_eq!(snap.files(), paths);
        let decoded = ClipboardSnapshot::decode(&snap.encode()).unwrap();
        assert_eq!(decoded.files(), paths);
    }

    #[test]
    fn dib_builder_has_valid_bottom_up_pixels() {
        // 1x2 RGBA：上行红，下行蓝（RGBA 自顶向下）；DIB 应第一行蓝、第二行红，顺序 BGRA。
        let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
        let snap = ClipboardSnapshot::from_rgba(1, 2, &rgba).unwrap();
        let dib = snap.dib_bytes().unwrap();
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]); // 蓝
        assert_eq!(&dib[44..48], &[0, 0, 255, 255]); // 红
    }

    #[test]
    fn restore_equivalence_allows_auto_synthesized_extra_formats() {
        let original = ClipboardSnapshot::from_text("same");
        let mut restored = original.clone();
        restored.formats.push(ClipboardFormatBytes {
            format: win::CF_DIBV5,
            name: None,
            bytes: vec![9, 8, 7],
        });
        assert!(original.preserves_all_from(&restored));
        restored.formats[0].bytes.truncate(2);
        assert!(!original.preserves_all_from(&restored));
    }

    #[test]
    fn unsupported_handle_only_snapshot_is_marked_unsafe() {
        let snap = ClipboardSnapshot {
            formats: Vec::new(),
            skipped_handles: vec![14],
        };
        assert!(snap.has_unrestorable_handles());
        let mixed = ClipboardSnapshot {
            formats: ClipboardSnapshot::from_text("ok").formats,
            skipped_handles: vec![14],
        };
        assert!(mixed.has_unrestorable_handles(), "混合剪贴板残留 GDI 句柄也不能放行");
        let text = ClipboardSnapshot::from_text("ok");
        assert!(!text.has_unrestorable_handles());
    }

    #[test]
    fn legacy_hbitmap_is_converted_to_dib_bytes() {
        #[link(name = "gdi32")]
        extern "system" {
            fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const c_void) -> isize;
            fn DeleteObject(h: isize) -> i32;
        }
        let pixels = [0x7fu8; 2 * 2 * 4];
        let hbm = unsafe {
            CreateBitmap(2, 2, 1, 32, pixels.as_ptr() as *const c_void)
        };
        assert_ne!(hbm, 0, "CreateBitmap 失败");
        let dib = unsafe { bitmap_handle_to_dib(hbm) }.expect("HBITMAP 应能转为 DIB");
        unsafe { DeleteObject(hbm) };
        assert!(dib.len() >= 40 + 2 * 2 * 4);
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
    }
}
