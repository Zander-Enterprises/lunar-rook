import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

describe('Screen', () => {
	let stored: Map<string, string>;

	beforeEach(() => {
		stored = new Map();
		vi.stubGlobal('localStorage', {
			getItem: (key: string) => stored.get(key) ?? null,
			setItem: (key: string, value: string) => stored.set(key, value),
		});
	});

	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it('opens on the editor, and on the last screen after that', async () => {
		const { Screen } = await import('./screen.svelte');
		const first = new Screen();
		expect(first.current).toBe('editor');
		first.show('chat');
		expect(new Screen().current).toBe('chat');
	});

	it('ignores a stored screen it does not know', async () => {
		stored.set('moon-screen', 'gone');
		const { Screen } = await import('./screen.svelte');
		expect(new Screen().current).toBe('editor');
	});
});
