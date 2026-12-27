// Development-only exporter. Requires Node.js and sharp; no runtime/build dependency.
// SVG is the editable source of truth. Run this after changing either hand.
const fs = require('node:fs');
const path = require('node:path');
const sharp = require('sharp');
const sizes = [32, 48, 64, 96, 128, 256];

async function encode(name) {
  const frames = [];
  for (const size of sizes) {
    // Rasterize each size directly from vectors: never enlarge a small bitmap.
    const pixels = await sharp(path.join(__dirname, `${name}.svg`), { density: 72 * size / 32 })
      .ensureAlpha().raw().toBuffer({ resolveWithObject: true });
    if (pixels.info.width !== size || pixels.info.height !== size || pixels.info.channels !== 4)
      throw new Error(`Unexpected raster dimensions for ${name} at ${size}`);
    const stride = Math.ceil(size / 32) * 4;
    const dib = Buffer.alloc(40 + size * size * 4 + stride * size);
    dib.writeUInt32LE(40, 0);
    dib.writeInt32LE(size, 4);
    dib.writeInt32LE(size * 2, 8); // XOR color bitmap followed by the AND mask.
    dib.writeUInt16LE(1, 12);
    dib.writeUInt16LE(32, 14);
    dib.writeUInt32LE(dib.length - 40, 20);
    for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
      const input = (y * size + x) * 4;
      const output = 40 + ((size - y - 1) * size + x) * 4;
      dib[output] = pixels.data[input + 2];
      dib[output + 1] = pixels.data[input + 1];
      dib[output + 2] = pixels.data[input];
      dib[output + 3] = pixels.data[input + 3];
      if (pixels.data[input + 3] === 0)
        dib[40 + size * size * 4 + (size - y - 1) * stride + (x >> 3)] |= 0x80 >> (x & 7);
    }
    frames.push({ size, dib });
  }
  const directory = Buffer.alloc(6 + frames.length * 16);
  directory.writeUInt16LE(2, 2); // CUR file, not ICO.
  directory.writeUInt16LE(frames.length, 4);
  let offset = directory.length;
  frames.forEach(({ size, dib }, i) => {
    const entry = 6 + i * 16;
    directory[entry] = directory[entry + 1] = size % 256;
    directory.writeUInt16LE(size / 2, entry + 4);
    directory.writeUInt16LE(Math.round(19 * size / 32), entry + 6);
    directory.writeUInt32LE(dib.length, entry + 8);
    directory.writeUInt32LE(offset, entry + 12);
    offset += dib.length;
  });
  fs.writeFileSync(path.join(__dirname, `${name}.cur`), Buffer.concat([directory, ...frames.map(f => f.dib)]));
}
Promise.all(['grab', 'grabbing'].map(encode)).catch(error => { console.error(error); process.exitCode = 1; });
