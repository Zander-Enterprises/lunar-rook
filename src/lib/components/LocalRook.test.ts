// @vitest-environment happy-dom
import { mount, tick, unmount } from 'svelte';
import { expect, test, vi } from 'vitest';
import LocalRook from './LocalRook.svelte';

const localRook = vi.hoisted(() => vi.fn());
vi.mock('../ipc', () => ({ ipc: { coder: { localRook } } }));
vi.mock('../state.svelte', () => ({ workspace: { activeFolderPath: '/demo', openFiles: [] } }));

test('repair shows the proposed diff and sends only its ticket on approval', async () => {
	const target = document.createElement('div');
	document.body.append(target);
	const app = mount(LocalRook, { target, props: { folder: '/demo' } });
	await tick();
	try {
		localRook.mockResolvedValueOnce({ text: 'Tests passed', diff: '+fixed', ticket: 'tested' });
		target.querySelector<HTMLButtonElement>('button.launcher')!.click();
		const button = (text: string) =>
			Array.from(target.querySelectorAll('button')).find((b) => b.textContent.trim() === text)!;
		button('Repair').click();
		await tick();
		const [task, tests] = target.querySelectorAll('textarea');
		if (!task || !tests) {
			throw new Error('Repair fields did not mount');
		}
		task.value = 'Fix the total';
		tests.value = 'test_total.py';
		for (const input of [task, tests]) {
			input.dispatchEvent(new Event('input', { bubbles: true }));
		}
		await tick();
		target.querySelector<HTMLButtonElement>('button[type=submit]')!.click();
		await vi.waitFor(() => expect(target.textContent).toContain('+fixed'));
		expect(localRook).toHaveBeenCalledExactlyOnceWith('/demo', {
			action: 'repair',
			query: 'Fix the total',
			tests: ['test_total.py'],
		});
		localRook.mockResolvedValueOnce({ text: 'Applied' });
		button('Apply tested patch').click();
		await vi.waitFor(() => expect(target.textContent).toContain('Applied'));
		expect(localRook).toHaveBeenLastCalledWith('/demo', { action: 'apply', ticket: 'tested' });
	} finally {
		await unmount(app);
		target.remove();
	}
});
