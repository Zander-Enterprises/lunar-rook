import { readFile, writeFile } from 'node:fs/promises';

const path = 'graphify-out/graph.html';
const html = await readFile(path, 'utf8');
if (html.includes('graphify-theme-init') && !html.includes('rook-graph-theme')) {
	const css = await readFile('crates/moon-core/src/host/graph.css', 'utf8');
	const themed = html
		.replace('</head>', `<style id="rook-graph-theme">${css}</style></head>`)
		.replaceAll("bg: '#0f0f1a'", "bg: '#000000'");
	await writeFile(path, themed);
}
