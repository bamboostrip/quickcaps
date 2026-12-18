//! CF_DIB / CF_DIBV5 → BMP 文件字节。
//!
//! 剪贴板里的图片不是 BMP 文件，而是「DIB」：没有 14 字节的 BITMAPFILEHEADER，
//! 像素起点 = 头长度 + 调色板/掩码。以前只按 `14 + biSize` 算起点、并且只接受
//! 24/32 位无压缩，于是 8 位带调色板的 DIB、BI_BITFIELDS 的 DIB 全被丢掉。
//! 这里把换算抽成纯函数，方便单测（cargo test 里有 8/24/32/V5/坏头 的用例）。

pub const BI_RGB: u32 = 0;
pub const BI_BITFIELDS: u32 = 3;

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// DIB 里像素数据相对 DIB 起始位置的偏移（调色板 / BI_BITFIELDS 掩码都要算进去）
fn pixel_offset(dib: &[u8], bi_size: usize, bit_count: u16, compression: u32) -> usize {
    let mut off = bi_size;
    let palette_entries = match bit_count {
        1 => 2,
        4 => 16,
        8 => 256,
        _ => 0,
    };
    if palette_entries > 0 {
        let clr_used = rd_u32(dib, 32).unwrap_or(0) as usize;
        let n = if clr_used > 0 && clr_used <= palette_entries { clr_used } else { palette_entries };
        off += n * 4;
    }
    if compression == BI_BITFIELDS && bi_size == 40 {
        // 40 字节头的 BI_BITFIELDS 把三个掩码紧跟在头后面
        off += 12;
    }
    off
}

/// 把 DIB 包成 BMP 文件字节；头不合法时返回 None
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let bi_size = rd_u32(dib, 0)? as usize;
    if !matches!(bi_size, 40 | 52 | 56 | 108 | 124) {
        return None;
    }
    if dib.len() < bi_size {
        return None;
    }
    let bit_count = rd_u16(dib, 14)?;
    if !matches!(bit_count, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    let compression = rd_u32(dib, 16)?;
    // 只支持无压缩 / BI_BITFIELDS；BI_JPEG(4)/BI_PNG(5) 这类交给别的路径
    if compression != BI_RGB && compression != BI_BITFIELDS {
        return None;
    }
    let px = pixel_offset(dib, bi_size, bit_count, compression);
    if px > dib.len() {
        return None;
    }
    let file_header_len = 14usize;
    let off_bits = file_header_len + px;
    let file_size = file_header_len + dib.len();
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(off_bits as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(bi_size: u32, width: i32, height: i32, bit_count: u16, compression: u32) -> Vec<u8> {
        let mut h = vec![0u8; bi_size as usize];
        h[0..4].copy_from_slice(&bi_size.to_le_bytes());
        h[4..8].copy_from_slice(&width.to_le_bytes());
        h[8..12].copy_from_slice(&height.to_le_bytes());
        h[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
        h[14..16].copy_from_slice(&bit_count.to_le_bytes());
        h[16..20].copy_from_slice(&compression.to_le_bytes());
        h
    }

    #[test]
    fn rgb24_offset_is_header_only() {
        let mut dib = header(40, 2, 2, 24, BI_RGB);
        dib.extend_from_slice(&[0u8; 16]); // 2x2 24bpp 行对齐后 8 字节/行
        let bmp = dib_to_bmp(&dib).expect("24bpp 应能转换");
        assert_eq!(&bmp[0..2], b"BM");
        let off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]);
        assert_eq!(off as usize, 14 + 40);
    }

    #[test]
    fn rgb32_offset_is_header_only() {
        let mut dib = header(40, 1, 1, 32, BI_RGB);
        dib.extend_from_slice(&[1, 2, 3, 4]);
        let bmp = dib_to_bmp(&dib).expect("32bpp 应能转换");
        let off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]);
        assert_eq!(off as usize, 14 + 40);
    }

    #[test]
    fn palette8_offset_includes_palette() {
        let mut dib = header(40, 1, 1, 8, BI_RGB);
        dib.extend_from_slice(&vec![0u8; 256 * 4]); // 调色板
        dib.extend_from_slice(&[0u8; 4]); // 1 像素（行对齐到 4 字节）
        let bmp = dib_to_bmp(&dib).expect("8bpp 带调色板应能转换");
        let off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]);
        assert_eq!(off as usize, 14 + 40 + 256 * 4);
    }

    #[test]
    fn bitfields40_offset_includes_masks() {
        let mut dib = header(40, 1, 1, 32, BI_BITFIELDS);
        dib.extend_from_slice(&[0u8; 12]); // 三个掩码
        dib.extend_from_slice(&[0u8; 4]);
        let bmp = dib_to_bmp(&dib).expect("BI_BITFIELDS 应能转换");
        let off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]);
        assert_eq!(off as usize, 14 + 40 + 12);
    }

    #[test]
    fn dibv5_header124() {
        let mut dib = header(124, 1, 1, 32, BI_BITFIELDS);
        dib.extend_from_slice(&[0u8; 4]);
        let bmp = dib_to_bmp(&dib).expect("BITMAPV5HEADER 应能转换");
        let off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]);
        assert_eq!(off as usize, 14 + 124);
    }

    #[test]
    fn rejects_garbage_header() {
        // 以前会把这种内存当成 DIB 直接切片，panic 或产出坏图
        let junk = vec![0x96u8, 0xa7, 0x9e, 0xfd, 0x13, 0x3b, 0x70, 0x43, 0, 0, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(dib_to_bmp(&junk).is_none());
    }

    #[test]
    fn rejects_compressed_jpeg_dib() {
        let mut dib = header(40, 1, 1, 24, 4 /* BI_JPEG */);
        dib.extend_from_slice(&[0u8; 8]);
        assert!(dib_to_bmp(&dib).is_none());
    }
}
