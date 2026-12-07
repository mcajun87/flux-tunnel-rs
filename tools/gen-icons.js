// Generates FluxTunnel PNG/ICO icons without any external dependency.
// Run with: node tools/gen-icons.js
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

function crc32(buf) {
  let table = crc32.table;
  if (!table) {
    table = crc32.table = new Int32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c;
    }
  }
  let c = -1;
  for (let i = 0; i < buf.length; i++) c = table[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ -1) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([len, body, crc]);
}

function png(size, pixels) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    pixels.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

function blend(dst, i, r, g, b, a) {
  const alpha = a / 255;
  dst[i] = Math.round(r * alpha + dst[i] * (1 - alpha));
  dst[i + 1] = Math.round(g * alpha + dst[i + 1] * (1 - alpha));
  dst[i + 2] = Math.round(b * alpha + dst[i + 2] * (1 - alpha));
  dst[i + 3] = Math.max(dst[i + 3], a);
}

function insideRoundRect(x, y, left, top, right, bottom, radius) {
  if (x < left || x > right || y < top || y > bottom) return false;
  const cx = Math.min(Math.max(x, left + radius), right - radius);
  const cy = Math.min(Math.max(y, top + radius), bottom - radius);
  const dx = x - cx;
  const dy = y - cy;
  return dx * dx + dy * dy <= radius * radius;
}

function draw(size) {
  const SS = 4;
  const S = size * SS;
  const buf = Buffer.alloc(S * S * 4);
  const radius = S * 0.22;
  for (let y = 0; y < S; y++) {
    for (let x = 0; x < S; x++) {
      if (!insideRoundRect(x + 0.5, y + 0.5, 0, 0, S, S, radius)) continue;
      const t = (x / S) * 0.55 + (y / S) * 0.45;
      const r = Math.round(15 + t * 30);
      const g = Math.round(118 + t * 90);
      const b = Math.round(110 + t * 90);
      const i = (y * S + x) * 4;
      buf[i] = r;
      buf[i + 1] = g;
      buf[i + 2] = b;
      buf[i + 3] = 255;
    }
  }
  // Soft highlight in the top-left corner.
  for (let y = 0; y < S; y++) {
    for (let x = 0; x < S; x++) {
      if (!insideRoundRect(x + 0.5, y + 0.5, 0, 0, S, S, radius)) continue;
      const d = Math.hypot(x - S * 0.25, y - S * 0.18) / (S * 0.55);
      if (d < 1) {
        const i = (y * S + x) * 4;
        blend(buf, i, 220, 255, 250, Math.round((1 - d) * 34));
      }
    }
  }
  // White "F" wordmark with a speed bolt notch.
  const white = [246, 255, 253];
  const left = S * 0.29;
  const top = S * 0.24;
  const width = S * 0.14;
  const bottom = S * 0.76;
  const drawRect = (x0, y0, x1, y1) => {
    for (let y = Math.floor(y0); y < Math.ceil(y1); y++) {
      for (let x = Math.floor(x0); x < Math.ceil(x1); x++) {
        if (x < 0 || y < 0 || x >= S || y >= S) continue;
        const i = (y * S + x) * 4;
        blend(buf, i, white[0], white[1], white[2], 255);
      }
    }
  };
  drawRect(left, top, left + width, bottom);
  drawRect(left, top, S * 0.7, top + S * 0.115);
  drawRect(left, S * 0.445, S * 0.61, S * 0.56);
  // Accent dot
  for (let y = 0; y < S; y++) {
    for (let x = 0; x < S; x++) {
      const dx = x - S * 0.71;
      const dy = y - S * 0.63;
      if (dx * dx + dy * dy <= (S * 0.055) ** 2) {
        const i = (y * S + x) * 4;
        blend(buf, i, 190, 255, 238, 255);
      }
    }
  }
  // Downsample (box filter) preserving alpha.
  const out = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const i = ((y * SS + sy) * S + (x * SS + sx)) * 4;
          const alpha = buf[i + 3] / 255;
          r += buf[i] * alpha;
          g += buf[i + 1] * alpha;
          b += buf[i + 2] * alpha;
          a += buf[i + 3];
        }
      }
      const count = SS * SS;
      const o = (y * size + x) * 4;
      const alpha = a / count;
      if (alpha > 0) {
        out[o] = Math.round(r / (count * (alpha / 255)));
        out[o + 1] = Math.round(g / (count * (alpha / 255)));
        out[o + 2] = Math.round(b / (count * (alpha / 255)));
      }
      out[o + 3] = Math.round(alpha);
    }
  }
  return out;
}

const dir = path.join(__dirname, '..', 'crates', 'flux-app', 'icons');
fs.mkdirSync(dir, { recursive: true });
const sizes = { 32: '32x32.png', 128: '128x128.png', 256: '128x128@2x.png', 512: 'icon.png' };
for (const [size, name] of Object.entries(sizes)) {
  const data = png(Number(size), draw(Number(size)));
  fs.writeFileSync(path.join(dir, name), data);
}
const icoPng = png(256, draw(256));
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(1, 4);
const entry = Buffer.alloc(16);
entry[0] = 0;
entry[1] = 0;
entry[2] = 0;
entry[3] = 0;
entry.writeUInt16LE(1, 4);
entry.writeUInt16LE(32, 6);
entry.writeUInt32LE(icoPng.length, 8);
entry.writeUInt32LE(22, 12);
fs.writeFileSync(path.join(dir, 'icon.ico'), Buffer.concat([header, entry, icoPng]));
console.log('icons written to', dir);
