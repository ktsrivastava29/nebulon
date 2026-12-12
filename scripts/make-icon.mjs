// Generates icons/source.png (1024x1024): a nebula orb with an orbit ring.
// Run `npm run icons` to regenerate every platform icon from it.
import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";

const N = 1024;
const px = Buffer.alloc(N * N * 4);
const crcTable = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const mix = (a, b, t) => a + (b - a) * t;
const clamp = (v) => Math.max(0, Math.min(1, v));

for (let y = 0; y < N; y++) {
  for (let x = 0; x < N; x++) {
    const u = (x - N / 2) / (N / 2), v = (y - N / 2) / (N / 2);
    const i = (y * N + x) * 4;
    // rounded-square background
    const k = 0.22, ax = Math.max(Math.abs(u) - (1 - k) + 0.04, 0), ay = Math.max(Math.abs(v) - (1 - k) + 0.04, 0);
    const outside = Math.hypot(ax, ay) > k;
    if (outside) { px[i + 3] = 0; continue; }
    let r = mix(13, 30, (v + 1) / 2), g = mix(11, 16, (v + 1) / 2), b = mix(24, 52, (v + 1) / 2);
    // glowing orb
    const d = Math.hypot(u + 0.05, v + 0.05);
    const orb = clamp(1 - d / 0.46);
    const glow = Math.exp(-d * d * 6) * 0.9;
    r = mix(r, 170, glow * 0.6); g = mix(g, 110, glow * 0.6); b = mix(b, 255, glow * 0.6);
    if (orb > 0) {
      const t = clamp((u + v + 0.9) / 1.6);
      r = mix(r, mix(255, 120, t), clamp(orb * 3));
      g = mix(g, mix(160, 80, t), clamp(orb * 3));
      b = mix(b, mix(255, 240, t), clamp(orb * 3));
    }
    // tilted orbit ring
    const ca = Math.cos(-0.45), sa = Math.sin(-0.45);
    const ru = u * ca - v * sa, rv = u * sa + v * ca;
    const e = Math.abs(Math.hypot(ru / 0.78, rv / 0.27) - 1);
    const front = rv > 0 || d > 0.46;
    if (e < 0.05 && front) {
      const t = 1 - e / 0.05;
      r = mix(r, 120, t); g = mix(g, 230, t); b = mix(b, 255, t);
    }
    px[i] = r; px[i + 1] = g; px[i + 2] = b; px[i + 3] = 255;
  }
}
const raw = Buffer.alloc(N * (N * 4 + 1));
for (let y = 0; y < N; y++) px.copy(raw, y * (N * 4 + 1) + 1, y * N * 4, (y + 1) * N * 4);
const chunk = (type, data) => {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const c = Buffer.alloc(4); c.writeUInt32BE(crc(td));
  return Buffer.concat([len, td, c]);
};
const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(N, 0); ihdr.writeUInt32BE(N, 4); ihdr[8] = 8; ihdr[9] = 6;
mkdirSync("src-tauri/icons", { recursive: true });
writeFileSync("src-tauri/icons/source.png", Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0)),
]));
console.log("wrote src-tauri/icons/source.png");
