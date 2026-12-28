import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { PanelWidth } from './panelWidth.svelte';

describe('PanelWidth', () => {
	let stored: Map<string, string>;

	beforeEach(() => {
		stored = new Map();
		vi.stubGlobal('localStorage', {
			getItem: (key: string) => stored.get(key) ?? null,
			setItem: (key: string, value: string) => stored.set(key, value),
			removeItem: (key: string) => stored.delete(key),
		});
	});

	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it('keeps a chosen width for the next launch, and forgets it on reset', () => {
		new PanelWidth('w', 260).set(333);
		const next = new PanelWidth('w', 260);
		expect(next.px).toBe(333);
		next.reset();
		expect(next.px).toBe(260);
		expect(new PanelWidth('w', 260).px).toBe(260);
	});

	it.each(['', 'wide', '-5', '0'])('falls back to the default for a stored %j', (value) => {
		stored.set('w', value);
		expect(new PanelWidth('w', 260).px).toBe(260);
	});
});
