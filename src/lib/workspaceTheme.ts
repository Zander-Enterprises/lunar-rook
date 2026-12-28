// Per-workspace color scheme (ADR 0134). Surfaces and text are always
// neutral: true black in the dark palette, white in the light one. A
// workspace with no colour of its own keeps the stylesheet's neutral
// accent; one whose colour the user picked shows that hue in its
// accents only, so several open windows can still be told apart.
//
// Both palettes are written at once and `.light` swaps between them, so
// a theme flip stays a pure CSS change.

export type Rgb = { r: number; g: number; b: number };
export type Hsl = { h: number; s: number; l: number };

/** Parse `#rgb` / `#rrggbb` (case-insensitive). Returns `null` on
 * anything else — a corrupted catalog entry must never produce an
 * invisible tint, so callers fall back to the hash hue. */
export function parseHexColor(input: string): Rgb | null {
	const m = /^#?([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.exec(input.trim());
	const capture = m?.[1];
	if (capture === undefined) {
		return null;
	}
	const hex =
		capture.length === 3
			? capture
					.split('')
					.map((c) => c + c)
					.join('')
			: capture;
	const n = parseInt(hex, 16);
	return { r: (n >> 16) & 0xff, g: (n >> 8) & 0xff, b: n & 0xff };
}

export function rgbToHsl({ r, g, b }: Rgb): Hsl {
	const rn = r / 255;
	const gn = g / 255;
	const bn = b / 255;
	const max = Math.max(rn, gn, bn);
	const min = Math.min(rn, gn, bn);
	const l = (max + min) / 2;
	if (max === min) {
		return { h: 0, s: 0, l };
	}
	const d = max - min;
	const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
	let h: number;
	if (max === rn) {
		h = ((gn - bn) / d + (gn < bn ? 6 : 0)) * 60;
	} else if (max === gn) {
		h = ((bn - rn) / d + 2) * 60;
	} else {
		h = ((rn - gn) / d + 4) * 60;
	}
	return { h, s, l };
}

function hslCss(h: number, s: number, l: number, alpha?: number): string {
	const base = `hsl(${Math.round(h)} ${Math.round(s)}% ${Math.round(l)}%`;
	return alpha === undefined ? `${base})` : `${base} / ${alpha})`;
}

/** The accent tokens for one palette. Keys are `--m-*` custom
 * property names so `applyWorkspaceScheme` can write them verbatim. */
export type WorkspaceScheme = Record<string, string>;

function buildDark(h: number): WorkspaceScheme {
	return {
		'--m-accent': hslCss(h, 65, 72),
		'--m-accent-strong': hslCss(h, 65, 80),
		'--m-ws-accent-soft': hslCss(h, 65, 72, 0.22),
	};
}

function buildLight(h: number): WorkspaceScheme {
	return {
		'--m-accent': hslCss(h, 60, 38),
		'--m-accent-strong': hslCss(h, 60, 30),
		'--m-ws-accent-soft': hslCss(h, 60, 38, 0.16),
	};
}

/** ID of the owned `<style>` element that carries the generated
 * scheme. We write a stylesheet, not inline custom properties,
 * because an inline `:root` value beats the `:root.light` remap in
 * the cascade — which is exactly the bug that left surfaces stuck
 * dark on a theme flip. */
const SCHEME_STYLE_ID = 'moon-workspace-scheme';

function renderScheme(h: number): string {
	const dark = Object.entries(buildDark(h))
		.map(([name, value]) => `${name}: ${value};`)
		.join(' ');
	const light = Object.entries(buildLight(h))
		.map(([name, value]) => `${name}-light: ${value};`)
		.join(' ');
	return `:root { ${dark} ${light} }`;
}

/** Paint the workspace's accent. A missing, unparseable or grey colour
 * removes the rule, which leaves the stylesheet's neutral accent. */
export function applyWorkspaceScheme(workspaceId: string | null, color: string | null): void {
	if (workspaceId === null) {
		return;
	}
	let el = document.querySelector<HTMLStyleElement>(`style#${SCHEME_STYLE_ID}`);
	const rgb = color === null ? null : parseHexColor(color);
	const hsl = rgb === null ? null : rgbToHsl(rgb);
	if (hsl === null || hsl.s === 0) {
		el?.remove();
		return;
	}
	if (el === null) {
		el = document.createElement('style');
		el.id = SCHEME_STYLE_ID;
		document.head.appendChild(el);
	}
	el.textContent = renderScheme(Math.round(hsl.h));
}
