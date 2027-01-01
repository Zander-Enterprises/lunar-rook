// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';

import { NDER_SWATCHES } from './workspaceColors';
import {
	applyWorkspaceScheme,
	contrastRatio,
	DARK_SURFACE,
	LIGHT_SURFACE,
	parseHexColor,
	readableAccent,
} from './workspaceTheme';

describe('parseHexColor', () => {
	it('parses 6-digit hex with and without the leading #', () => {
		expect(parseHexColor('#7ea3ff')).toEqual({ r: 126, g: 163, b: 255 });
		expect(parseHexColor('7ea3ff')).toEqual({ r: 126, g: 163, b: 255 });
		expect(parseHexColor('#FF0000')).toEqual({ r: 255, g: 0, b: 0 });
	});

	it('expands 3-digit shorthand', () => {
		expect(parseHexColor('#f00')).toEqual({ r: 255, g: 0, b: 0 });
		expect(parseHexColor('0a8')).toEqual({ r: 0, g: 170, b: 136 });
	});

	it('rejects garbage that must fall back to the default', () => {
		expect(parseHexColor('')).toBeNull();
		expect(parseHexColor('#ffff')).toBeNull();
		expect(parseHexColor('#gggggg')).toBeNull();
		expect(parseHexColor('red')).toBeNull();
		expect(parseHexColor('#1234567')).toBeNull();
	});
});

describe('readableAccent', () => {
	const white = { r: 255, g: 255, b: 255 };
	const black = { r: 0, g: 0, b: 0 };
	const picks = [...NDER_SWATCHES.map((swatch) => swatch.value), '#000000', '#ffffff', '#ff0000', '#808080'];

	it.each(picks)('keeps %s readable in both themes', (pick) => {
		const rgb = parseHexColor(pick)!;
		expect(contrastRatio(readableAccent(rgb, DARK_SURFACE, white), DARK_SURFACE)).toBeGreaterThanOrEqual(4.5);
		expect(contrastRatio(readableAccent(rgb, LIGHT_SURFACE, black), LIGHT_SURFACE)).toBeGreaterThanOrEqual(4.5);
	});

	it('leaves an already readable pick exactly as chosen', () => {
		const lavender = parseHexColor('#c1b3ff')!;
		expect(readableAccent(lavender, DARK_SURFACE, white)).toEqual(lavender);
	});

	it('keeps a grey grey', () => {
		const { r, g, b } = readableAccent(parseHexColor('#333333')!, DARK_SURFACE, white);
		expect(r).toBe(g);
		expect(g).toBe(b);
	});
});

/** The generated scheme lives in an owned `<style>` rule, not
 * inline custom properties, so the `.light` cascade remap can
 * beat it. Read the rule text back for assertions. */
function schemeCss(): string {
	return document.getElementById('moon-workspace-scheme')?.textContent ?? '';
}

describe('applyWorkspaceScheme', () => {
	it('writes the picked colour into both palettes', () => {
		applyWorkspaceScheme('dummy', '#9eeab7');
		const css = schemeCss();
		expect(css).toContain('--m-accent: rgb(158 234 183)');
		expect(css).toContain('--m-current: rgb(158 234 183)');
		expect(css).toMatch(/--m-accent-light: rgb\(/);
		expect(css).toMatch(/--m-current-light: rgb\(/);
	});

	it('never tints surfaces, text, focus or status colours', () => {
		applyWorkspaceScheme('dummy', '#ff0000');
		expect(schemeCss()).not.toMatch(/--m-(bg|border|fg|focus|success|warning|danger|git|syntax)/);
	});

	it.each([null, 'not-a-color'])('uses the defaults for %s, clearing an earlier accent', (color) => {
		applyWorkspaceScheme('dummy', '#ffd700');
		applyWorkspaceScheme('dummy', color);
		expect(schemeCss()).toBe('');
	});

	it('is a no-op in preboot mode (no workspace bound)', () => {
		document.getElementById('moon-workspace-scheme')?.remove();
		applyWorkspaceScheme(null, '#ffd700');
		expect(document.getElementById('moon-workspace-scheme')).toBeNull();
	});

	// Regression test for the stuck-dark bug: the scheme must NOT
	// be written as inline custom properties on :root, because an
	// inline value beats the `:root.light` stylesheet remap in the
	// cascade and leaves the dark accent on a theme flip. Assert the
	// dark values live in a cascade-participating `<style>` rule
	// while :root itself carries no inline `--m-accent`.
	it('does not inline the scheme on :root (theme flip must win the cascade)', () => {
		document.documentElement.style.removeProperty('--m-accent');
		applyWorkspaceScheme('dummy', '#c1b3ff');
		expect(document.documentElement.style.getPropertyValue('--m-accent')).toBe('');
		expect(schemeCss()).toContain('--m-accent: rgb(193 179 255)');
	});
});
