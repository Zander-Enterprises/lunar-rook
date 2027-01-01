// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { describe, expect, it, vi } from 'vitest';

import AdvancedPage from './AdvancedPage.svelte';
import type * as Unsaved from './unsaved';

const checks = vi.hoisted((): (() => boolean)[] => []);
vi.mock('./unsaved', async (original) => ({
	...(await original<typeof Unsaved>()),
	reportUnsaved: (check: () => boolean) => checks.push(check),
}));
vi.mock('../../coder.svelte', () => ({
	coder: {
		modelSettings: { providers: [], rotation: [], bill_to: '', active_provider: null, context_window_overrides: {} },
		identity: { username: 'sample', orgs: [] },
		providerModels: {},
		offeredModels: [],
	},
}));
vi.mock('../../state.svelte', () => ({ workspace: { workspaceName: null } }));
vi.mock('../../ipc', () => ({ ipc: {} }));

describe('Advanced page', () => {
	it('reports a typed, unadded fallback model as unsaved', async () => {
		const page = mount(AdvancedPage, { target: document.body, props: { save: () => Promise.resolve() } });
		flushSync();
		const field = document.querySelector<HTMLInputElement>('input[placeholder="owner/model"]')!;
		expect(checks.some((check) => check())).toBe(false);
		field.value = 'owner/model';
		field.dispatchEvent(new Event('input', { bubbles: true }));
		flushSync();
		expect(checks.some((check) => check())).toBe(true);
		await unmount(page);
	});
});
