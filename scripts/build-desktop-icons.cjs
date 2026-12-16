// Optional asset regeneration only. Requires @resvg/resvg-js 2.6.2 on NODE_PATH.
// The Windows build embeds the checked-in ICOs and does not need Node.
const { Resvg } = require('@resvg/resvg-js');
const { readFileSync, writeFileSync } = require('node:fs');
const { join } = require('node:path');
const root = join(__dirname, '..', 'assets', 'logo');

function icon(source, filename, sizes) {
  const svg = readFileSync(join(root, source));
  const header = Buffer.alloc(6 + sizes.length * 16);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(sizes.length, 4);
  let offset = header.length;
  const frames = sizes.map((size, i) => {
    const png = new Resvg(svg, { font: { loadSystemFonts: false }, fitTo: { mode: 'width', value: size } }).render().asPng();
    const entry = 6 + i * 16;
    header[entry] = header[entry + 1] = size % 256;
    header.writeUInt16LE(1, entry + 4);
    header.writeUInt16LE(32, entry + 6);
    header.writeUInt32LE(png.length, entry + 8);
    header.writeUInt32LE(offset, entry + 12);
    offset += png.length;
    return png;
  });
  writeFileSync(join(root, 'dist', 'desktop', filename), Buffer.concat([header, ...frames]));
}

icon('boltdl-windows.svg', 'boltdl.ico', [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256]);
icon('boltdl-windows-tray.svg', 'boltdl-tray.ico', [16, 20, 24, 28, 32, 40, 48, 64]);

if (process.platform === 'darwin') {
  const { mkdtempSync, mkdirSync, rmSync } = require('node:fs');
  const { tmpdir } = require('node:os');
  const { execFileSync } = require('node:child_process');
  const temp = mkdtempSync(join(tmpdir(), 'boltdl-icons-'));
  try {
    const set = join(temp, 'BoltDL.iconset');
    mkdirSync(set);
    const svg = readFileSync(join(root, 'boltdl-app-icon.svg'));
    for (const size of [16, 32, 128, 256, 512]) {
      for (const scale of [1, 2]) {
        const filename = `icon_${size}x${size}${scale === 2 ? '@2x' : ''}.png`;
        const png = new Resvg(svg, {
          font: { loadSystemFonts: false }, fitTo: { mode: 'width', value: size * scale },
        }).render().asPng();
        writeFileSync(join(set, filename), png);
      }
    }
    execFileSync('iconutil', ['-c', 'icns', set, '-o', join(root, 'dist', 'desktop', 'BoltDL.icns')]);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}
