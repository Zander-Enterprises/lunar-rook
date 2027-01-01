// The workspace's own accent (ADR 0190). Surfaces, text, focus, status
// and syntax colours never follow it. A workspace with no colour keeps
// the stylesheet's defaults.
//
// Both palettes are written at once and `.light` swaps between them, so
// a theme flip stays a pure CSS change.

export type Rgb = { r: number; g: number; b: number };

/** Parse `#rgb` / `#rrggbb` (case-insensitive). Returns `null` on
 * anything else — a corrupted catalog entry must never produce an
 * invisible tint, so callers fall back to the default accent. */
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

/** The lightest dark surface and the darkest light one that an accent
 * sits on. Clearing 4.5:1 against these clears it everywhere. */
export const DARK_SURFACE: Rgb = { r: 0x23, g: 0x25, b: 0x2a };
export const LIGHT_SURFACE: Rgb = { r: 0xe8, g: 0xe8, b: 0xe8 };
const WHITE: Rgb = { r: 255, g: 255, b: 255 };
const BLACK: Rgb = { r: 0, g: 0, b: 0 };
const TEXT_CONTRAST = 4.5;

function luminance({ r, g, b }: Rgb): number {
	const linear = (channel: number) => {
		const c = channel / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	};
	return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

export function contrastRatio(one: Rgb, other: Rgb): number {
	const first = luminance(one) + 0.05;
	const second = luminance(other) + 0.05;
	return Math.max(first, second) / Math.min(first, second);
}

function mix(from: Rgb, to: Rgb, amount: number): Rgb {
	const channel = (x: number, y: number) => Math.round(x + (y - x) * amount);
	return { r: channel(from.r, to.r), g: channel(from.g, to.g), b: channel(from.b, to.b) };
}

/** The picked colour, moved toward `toward` only as far as it takes to
 * be readable on `surface`. Greys stay grey. */
export function readableAccent(picked: Rgb, surface: Rgb, toward: Rgb): Rgb {
	for (let step = 0; step < 20; step++) {
		const candidate = mix(picked, toward, step / 20);
		if (contrastRatio(candidate, surface) >= TEXT_CONTRAST) {
			return candidate;
		}
	}
	return toward;
}

function css({ r, g, b }: Rgb, alpha?: number): string {
	return alpha === undefined ? `rgb(${r} ${g} ${b})` : `rgb(${r} ${g} ${b} / ${alpha})`;
}

/** The accent tokens for one palette. Keys are `--m-*` custom
 * property names so `applyWorkspaceScheme` can write them verbatim. */
export type WorkspaceScheme = Record<string, string>;

function buildScheme(picked: Rgb, surface: Rgb, toward: Rgb, softAlpha: number): WorkspaceScheme {
	const accent = readableAccent(picked, surface, toward);
	return {
		'--m-accent': css(accent),
		'--m-accent-strong': css(mix(accent, toward, 0.2)),
		'--m-current': css(accent),
		'--m-ws-accent-soft': css(accent, softAlpha),
	};
}

/** ID of the owned `<style>` element that carries the generated
 * scheme. We write a stylesheet, not inline custom properties,
 * because an inline `:root` value beats the `:root.light` remap in
 * the cascade — which is exactly the bug that left surfaces stuck
 * dark on a theme flip. */
const SCHEME_STYLE_ID = 'moon-workspace-scheme';

function renderScheme(picked: Rgb): string {
	const dark = Object.entries(buildScheme(picked, DARK_SURFACE, WHITE, 0.22))
		.map(([name, value]) => `${name}: ${value};`)
		.join(' ');
	const light = Object.entries(buildScheme(picked, LIGHT_SURFACE, BLACK, 0.16))
		.map(([name, value]) => `${name}-light: ${value};`)
		.join(' ');
	return `:root { ${dark} ${light} }`;
}

/** Paint the workspace's accent. A missing or unparseable colour
 * removes the rule, which leaves the stylesheet's defaults. */
export function applyWorkspaceScheme(workspaceId: string | null, color: string | null): void {
	if (workspaceId === null) {
		return;
	}
	let el = document.querySelector<HTMLStyleElement>(`style#${SCHEME_STYLE_ID}`);
	const picked = color === null ? null : parseHexColor(color);
	if (picked === null) {
		el?.remove();
		return;
	}
	if (el === null) {
		el = document.createElement('style');
		el.id = SCHEME_STYLE_ID;
		document.head.appendChild(el);
	}
	el.textContent = renderScheme(picked);
}
