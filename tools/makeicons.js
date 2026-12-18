// 生成 QuickCaps 的 PNG/ICO。图形与 assets/quickcaps.svg / quickcaps-tray.svg 保持一致。
// 零依赖：手写 PNG 编码 + 超采样抗锯齿。
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

const OUT = path.join(__dirname, '..', 'crates', 'ck-ui', 'icons');
fs.mkdirSync(OUT, { recursive: true });

function crc32(buf) {
  let c;
  const table = [];
  for (let n = 0; n < 256; n++) {
    c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  let crc = 0xffffffff;
  for (const b of buf) crc = table[(crc ^ b) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const t = Buffer.from(type, 'ascii');
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([t, data])));
  return Buffer.concat([len, t, data, crcBuf]);
}

function inRoundRect(x, y, size) {
  const pad = size * 0.055;
  const x0 = pad, y0 = pad, x1 = size - pad, y1 = size - pad;
  if (x < x0 || x > x1 || y < y0 || y > y1) return false;
  const corner = size * 0.22;
  const dx = Math.min(x - x0, x1 - x);
  const dy = Math.min(y - y0, y1 - y);
  if (dx >= corner || dy >= corner) return true;
  const ddx = corner - dx, ddy = corner - dy;
  return ddx * ddx + ddy * ddy <= corner * corner;
}

function pointInPoly(x, y, pts) {
  let inside = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [xi, yi] = pts[i];
    const [xj, yj] = pts[j];
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) {
      inside = !inside;
    }
  }
  return inside;
}

const bolt256 = [
  [142, 66], [106, 128], [132, 128], [120, 190],
  [160, 118], [134, 118], [152, 66],
];

function sample(x, y, size) {
  if (!inRoundRect(x, y, size)) return [0, 0, 0, 0];

  const t = (x / size) * 0.55 + (y / size) * 0.45;
  let r = Math.round(37 + (96 - 37) * t);
  let g = Math.round(99 + (165 - 99) * t);
  let b = Math.round(235 + (250 - 235) * t);

  const scale = size / 256;
  const cx = 128 * scale;
  const cy = 128 * scale;
  const ringR = 62 * scale;
  const stroke = 22 * scale;
  const dx = x - cx;
  const dy = y - cy;
  const dist = Math.hypot(dx, dy);
  const angle = Math.atan2(dy, dx) * 180 / Math.PI;
  const inC = Math.abs(dist - ringR) <= stroke / 2 && Math.abs(angle) > 42;
  const bolt = bolt256.map(([px, py]) => [px * scale, py * scale]);
  const inBolt = pointInPoly(x, y, bolt);

  if (inC || inBolt) {
    r = 255; g = 255; b = 255;
  }
  return [r, g, b, 255];
}

function png(size) {
  const raw = Buffer.alloc(size * (size * 4 + 1));
  const ss = 4;
  const inv = 1 / (ss * ss);
  for (let y = 0; y < size; y++) {
    const rowStart = y * (size * 4 + 1);
    raw[rowStart] = 0;
    for (let x = 0; x < size; x++) {
      let ar = 0, ag = 0, ab = 0, aa = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const c = sample(x + (sx + 0.5) / ss, y + (sy + 0.5) / ss, size);
          ar += c[0]; ag += c[1]; ab += c[2]; aa += c[3];
        }
      }
      const a = aa * inv;
      const i = rowStart + 1 + x * 4;
      if (a > 0) {
        raw[i] = Math.round((ar * inv * 255) / a);
        raw[i + 1] = Math.round((ag * inv * 255) / a);
        raw[i + 2] = Math.round((ab * inv * 255) / a);
      } else {
        raw[i] = 0; raw[i + 1] = 0; raw[i + 2] = 0;
      }
      raw[i + 3] = Math.round(a);
    }
  }

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', idat),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

function ico(images) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);

  const entries = [];
  let offset = 6 + 16 * images.length;
  for (const img of images) {
    const e = Buffer.alloc(16);
    e[0] = img.size >= 256 ? 0 : img.size;
    e[1] = img.size >= 256 ? 0 : img.size;
    e[2] = 0;
    e[3] = 0;
    e.writeUInt16LE(1, 4);
    e.writeUInt16LE(32, 6);
    e.writeUInt32LE(img.buf.length, 8);
    e.writeUInt32LE(offset, 12);
    offset += img.buf.length;
    entries.push(e);
  }
  return Buffer.concat([header, ...entries, ...images.map(i => i.buf)]);
}

const images = [
  { size: 32, buf: png(32) },
  { size: 128, buf: png(128) },
  { size: 256, buf: png(256) },
];
fs.writeFileSync(path.join(OUT, '32x32.png'), images[0].buf);
fs.writeFileSync(path.join(OUT, '128x128.png'), images[1].buf);
fs.writeFileSync(path.join(OUT, '128x128@2x.png'), images[2].buf);
fs.writeFileSync(path.join(OUT, 'icon.png'), images[2].buf);
fs.writeFileSync(path.join(OUT, 'icon.ico'), ico(images));
console.log('icons written to', OUT);
