// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';

import { applyWorkspaceScheme, parseHexColor, rgbToHsl } from './workspaceTheme';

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

	it('rejects garbage that must fall back to the hash hue', () => {
		expect(parseHexColor('')).toBeNull();
		expect(parseHexColor('#ffff')).toBeNull();
		expect(parseHexColor('#gggggg')).toBeNull();
		expect(parseHexColor('red')).toBeNull();
		expect(parseHexColor('#1234567')).toBeNull();
	});
});

describe('rgbToHsl', () => {
	it('round-trips the primaries', () => {
		expect(rgbToHsl({ r: 255, g: 0, b: 0 })).toEqual({ h: 0, s: 1, l: 0.5 });
		const green = rgbToHsl({ r: 0, g: 255, b: 0 });
		expect(green.h).toBe(120);
		const blue = rgbToHsl({ r: 0, g: 0, b: 255 });
		expect(blue.h).toBe(240);
	});

	it('reports zero hue and saturation for achromatic greys', () => {
		expect(rgbToHsl({ r: 128, g: 128, b: 128 })).toEqual({ h: 0, s: 0, l: 128 / 255 });
		expect(rgbToHsl({ r: 0, g: 0, b: 0 }).s).toBe(0);
		expect(rgbToHsl({ r: 255, g: 255, b: 255 }).s).toBe(0);
	});
});

/** The generated scheme lives in an owned `<style>` rule, not
 * inline custom properties, so the `.light` cascade remap can
 * beat it. Read the rule text back for assertions. */
function schemeCss(): string {
	return document.getElementById('moon-workspace-scheme')?.textContent ?? '';
}

describe('applyWorkspaceScheme', () => {
	it('writes the picked hue into both palettes', () => {
		applyWorkspaceScheme('dummy', '#ffd700');
		const css = schemeCss();
		expect(css).toContain('--m-accent: hsl(51 65% 72%)');
		expect(css).toContain('--m-accent-light: hsl(51 60% 38%)');
	});

	it('never tints surfaces, borders or text', () => {
		applyWorkspaceScheme('dummy', '#ffd700');
		expect(schemeCss()).not.toMatch(/--m-(bg|border|fg)/);
	});

	it.each([null, 'not-a-color', '#333333'])('stays neutral for %s, clearing an earlier accent', (color) => {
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
		applyWorkspaceScheme('dummy', '#7ea3ff');
		expect(document.documentElement.style.getPropertyValue('--m-accent')).toBe('');
		expect(schemeCss()).toContain('--m-accent: hsl(223 65% 72%)');
	});
});
