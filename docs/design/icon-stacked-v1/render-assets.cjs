// Original vector artwork, rendered locally; no network calls or application changes.
// Run with Node.js and the sharp package available (also works with NODE_PATH).
const fs = require('node:fs');
const path = require('node:path');
const sharp = require('sharp');

const folder = __dirname;
const pngSizes = [16, 20, 24, 32, 40, 48, 64, 128, 256, 512, 1024];
const icoSizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
const traySizes = [16, 20, 24, 32, 40, 48, 64];

// PNG-compressed, 32-bit ARGB ICO frames are supported by modern Windows.
// Store every independently rendered frame instead of letting an ICO writer
// scale one large frame down to all the smaller sizes.
function writeIco(file, frames) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(frames.length, 4);
  const directory = Buffer.alloc(16 * frames.length);
  let offset = header.length + directory.length;
  frames.forEach(({ size, png }, i) => {
    const p = i * 16;
    directory[p] = directory[p + 1] = size === 256 ? 0 : size;
    directory.writeUInt16LE(1, p + 4);
    directory.writeUInt16LE(32, p + 6);
    directory.writeUInt32LE(png.length, p + 8);
    directory.writeUInt32LE(offset, p + 12);
    offset += png.length;
  });
  fs.writeFileSync(file, Buffer.concat([header, directory, ...frames.map(f => f.png)]));
}

async function raster(svg, size) {
  // Supersampling preserves the translucent contours without jagged edges.
  const scale = size <= 64 ? 4 : 2;
  const expanded = await sharp(svg)
    .resize(size * scale, size * scale)
    .png()
    .toBuffer();
  return sharp(expanded)
    .resize(size, size, { kernel: 'lanczos3' })
    .png()
    .toBuffer();
}

(async () => {
  const icon = fs.readFileSync(path.join(folder, 'glint.svg'));
  const smallIcon = fs.readFileSync(path.join(folder, 'glint-small.svg'));
  const frames = [];
  for (const size of pngSizes) {
    const png = await raster(size <= 32 ? smallIcon : icon, size);
    fs.writeFileSync(path.join(folder, `glint-${size}.png`), png);
    if (icoSizes.includes(size)) frames.push({ size, png });
  }
  writeIco(path.join(folder, 'glint.ico'), frames);

  const tray = fs.readFileSync(path.join(folder, 'glint-tray.svg'), 'utf8');
  for (const [name, color] of [['light', '#f4f8ff'], ['dark', '#14202e']]) {
    const colored = tray.replaceAll('currentColor', color);
    fs.writeFileSync(path.join(folder, `glint-tray-${name}.svg`), colored);
    const trayFrames = [];
    for (const size of traySizes) {
      const png = await raster(Buffer.from(colored), size);
      fs.writeFileSync(path.join(folder, `glint-tray-${name}-${size}.png`), png);
      trayFrames.push({ size, png });
    }
    writeIco(path.join(folder, `glint-tray-${name}.ico`), trayFrames);
  }
  console.log(`Exported ${pngSizes.length} app PNGs, 3 ICOs, and light/dark tray assets.`);
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
