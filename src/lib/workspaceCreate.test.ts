import { beforeEach, describe, expect, it, vi } from 'vitest';

import { workspaceCreate } from './workspaceCreate.svelte';

const calls = vi.hoisted(() => ({ create: vi.fn(), open: vi.fn(), close: vi.fn() }));
vi.mock('./ipc', () => ({
	ipc: { workspaces: { create: calls.create }, window: { open: calls.open, close: calls.close } },
}));
vi.mock('./workspace-id', () => ({ currentAppInfo: () => ({ mode: 'workspace' }) }));

beforeEach(() => {
	vi.resetAllMocks();
	calls.create.mockResolvedValue({ id: 'atlas', name: 'Atlas' });
	workspaceCreate.open();
	workspaceCreate.name = ' Atlas ';
});

describe('workspaceCreate', () => {
	it('saves the picked colour in the same call that creates', async () => {
		workspaceCreate.color = '#9eeab7';
		await expect(workspaceCreate.submit()).resolves.toBe(true);
		expect(calls.create).toHaveBeenCalledWith('', 'Atlas', '#9eeab7');
		expect(calls.open).toHaveBeenCalledWith('atlas');
	});

	it('is not reset by opening it again while it creates', async () => {
		let saved = (_meta: { id: string; name: string }) => {};
		calls.create.mockReturnValue(new Promise((resolve) => (saved = resolve)));
		const creating = workspaceCreate.submit();
		workspaceCreate.open();
		expect([workspaceCreate.busy, workspaceCreate.name]).toEqual([true, ' Atlas ']);
		saved({ id: 'atlas', name: 'Atlas' });
		await creating;
	});

	it('forgets the colour when reopened', () => {
		workspaceCreate.color = '#9eeab7';
		workspaceCreate.open();
		expect(workspaceCreate.color).toBeNull();
	});

	it('opens no window when saving fails, and keeps the input', async () => {
		calls.create.mockRejectedValue(new Error('disk full'));
		workspaceCreate.color = '#c1b3ff';
		await expect(workspaceCreate.submit()).resolves.toBe(false);
		expect(calls.open).not.toHaveBeenCalled();
		expect(workspaceCreate.visible).toBe(true);
		expect(workspaceCreate.color).toBe('#c1b3ff');
		expect(workspaceCreate.busy).toBe(false);
	});

	it('says the workspace was saved when only its window fails', async () => {
		calls.open.mockRejectedValue(new Error('spawn failed'));
		await expect(workspaceCreate.submit()).resolves.toBe(false);
		expect(workspaceCreate.error).toContain('was saved');
		expect(workspaceCreate.visible).toBe(true);
	});

	it('asks for a name before doing anything', async () => {
		workspaceCreate.name = '  ';
		await expect(workspaceCreate.submit()).resolves.toBe(false);
		expect(calls.create).not.toHaveBeenCalled();
	});
});
