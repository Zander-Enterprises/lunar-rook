// Generate every app icon from companion/artwork/icon.svg, so the
// desktop app and the companion cannot drift apart. Needs
// `rsvg-convert` (librsvg) on PATH. Re-run after changing the artwork:
//
//     node scripts/gen-companion-icons.mjs

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

const square = readFileSync(join(ROOT, 'companion', 'artwork', 'icon.svg'), 'utf8');
// Launcher icons bake their corners in; maskable and apple-touch stay square.
const rounded = square.replace('rx="0"', 'rx="112"');
// Android may crop a maskable icon to a circle: artwork at 80 %.
const maskable = square.replace('scale(1)', 'scale(.8)');

// The in-app screens show the mark without its tile. The crescent gets the
// bird's dark edge, so both still read on the light theme's white page.
const bare = square
	.replace(/\t<rect [^>]*\/>\n/, '')
	.replace('fill="url(#lit)"', 'fill="url(#lit)" stroke="#101114" stroke-width="22" paint-order="stroke"');

function render(svg, size) {
	const args = ['-w', String(size), '-h', String(size)];
	return execFileSync('rsvg-convert', args, { input: svg, maxBuffer: 16 * 1024 * 1024 });
}

/** Pack square PNGs into a .ico (PNG entries, smallest first). */
function ico(sizes) {
	const images = sizes.map((size) => ({ size, png: render(rounded, size) }));
	const header = Buffer.alloc(6 + 16 * images.length);
	header.writeUInt16LE(1, 2);
	header.writeUInt16LE(images.length, 4);
	let offset = header.length;
	for (const [index, { size, png }] of images.entries()) {
		const entry = 6 + 16 * index;
		// A width or height byte of 0 means 256.
		header.writeUInt8(size % 256, entry);
		header.writeUInt8(size % 256, entry + 1);
		header.writeUInt16LE(1, entry + 4);
		header.writeUInt16LE(32, entry + 6);
		header.writeUInt32LE(png.length, entry + 8);
		header.writeUInt32LE(offset, entry + 12);
		offset += png.length;
	}
	return Buffer.concat([header, ...images.map((image) => image.png)]);
}

const outputs = {
	'companion/public/icon-192.png': render(rounded, 192),
	'companion/public/icon-512.png': render(rounded, 512),
	'companion/public/icon-maskable-512.png': render(maskable, 512),
	'companion/public/apple-touch-icon.png': render(square, 180),
	'src-tauri/icons/32x32.png': render(rounded, 32),
	'src-tauri/icons/128x128.png': render(rounded, 128),
	'src-tauri/icons/128x128@2x.png': render(rounded, 256),
	'src-tauri/icons/icon.png': render(rounded, 512),
	'src-tauri/icons/icon.ico': ico([16, 32, 48, 64, 128, 256]),
	// The splash, first-start and welcome screens load this one.
	'public/lunar-rook.svg': bare,
};
for (const [path, data] of Object.entries(outputs)) {
	mkdirSync(dirname(join(ROOT, path)), { recursive: true });
	writeFileSync(join(ROOT, path), data);
	console.log(`${path}  ${data.length} bytes`);
}
