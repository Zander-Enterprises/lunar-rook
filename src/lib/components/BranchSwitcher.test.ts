// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { RemovedBranch } from '../protocol';
import { workspace } from '../state.svelte';
import BranchSwitcher from './BranchSwitcher.svelte';

const { branchList, removedBranches, restoreBranch } = vi.hoisted(() => ({
	branchList: vi.fn(),
	removedBranches: vi.fn(),
	restoreBranch: vi.fn(),
}));
vi.mock('../ipc', () => ({ ipc: { fs: { branchList, removedBranches, restoreBranch } } }));

const removed = (name: string, daysLeft: number): RemovedBranch => ({
	reference: `refs/rook/removed/1700000000/${name}`,
	name,
	lastCommitSubject: `work on ${name}`,
	daysLeft,
});

let switcher: ReturnType<typeof mount> | undefined;

async function show(branches: RemovedBranch[]): Promise<void> {
	removedBranches.mockResolvedValueOnce(branches);
	switcher = mount(BranchSwitcher, { target: document.body });
	workspace.openBranchSwitcher();
	await vi.waitFor(() => expect(workspace.branchSwitcher.removed).toHaveLength(branches.length));
	flushSync();
}

const button = (text: string) =>
	[...document.querySelectorAll('button')].find((el) => el.textContent?.trim().startsWith(text));

function click(text: string): void {
	button(text)!.click();
	flushSync();
}

beforeEach(() => {
	vi.clearAllMocks();
	branchList.mockResolvedValue({ local: [], prs: [], prStatus: { kind: 'ok' } });
	removedBranches.mockResolvedValue([]);
	restoreBranch.mockResolvedValue(undefined);
});
afterEach(async () => {
	workspace.closeBranchSwitcher();
	await unmount(switcher!);
	document.body.innerHTML = '';
});

describe('recently removed branches', () => {
	it('is hidden when there are none', async () => {
		await show([]);
		expect(document.body.textContent).not.toContain('Recently removed');
	});

	it('opens to show each branch and its days left', async () => {
		await show([removed('feat/a', 5), removed('feat/b', 1), removed('feat/c', 0)]);
		expect(document.body.textContent).not.toContain('feat/a');

		click('Recently removed (3)');

		for (const text of ['feat/a', 'work on feat/b', '5 days left', '1 day left', 'last day']) {
			expect(document.body.textContent).toContain(text);
		}
	});

	it('filters by the query and opens by itself', async () => {
		await show([removed('feat/a', 5), removed('fix/b', 5)]);
		const input = document.querySelector('input')!;

		input.value = 'fix';
		input.dispatchEvent(new Event('input', { bubbles: true }));
		flushSync();

		expect(document.body.textContent).toContain('Recently removed (1)');
		expect(document.body.textContent).toContain('fix/b');
		expect(document.body.textContent).not.toContain('feat/a');
	});

	it('restores a branch and refreshes both lists', async () => {
		await show([removed('feat/a', 5)]);
		click('Recently removed');

		click('Restore');

		await vi.waitFor(() => expect(button('Recently removed')).toBeUndefined());
		expect(restoreBranch).toHaveBeenCalledWith('refs/rook/removed/1700000000/feat/a');
		expect(branchList).toHaveBeenCalledTimes(2);
		expect(removedBranches).toHaveBeenCalledTimes(2);
	});

	it('gives the keyboard back to the input, also while the lists still load', async () => {
		await show([removed('feat/a', 5)]);
		const input = document.querySelector('input')!;
		button('Recently removed')!.focus();
		click('Recently removed');
		expect(document.activeElement).toBe(input);

		branchList.mockReturnValueOnce(new Promise(() => {}));
		button('Restore')!.focus();
		click('Restore');
		await vi.waitFor(() => expect(document.activeElement).toBe(input));
	});

	it('ignores the toggle while a query keeps the list open', async () => {
		await show([removed('feat/a', 5)]);
		const input = document.querySelector('input')!;
		const type = (text: string) => {
			input.value = text;
			input.dispatchEvent(new Event('input', { bubbles: true }));
			flushSync();
		};
		type('feat');
		click('Recently removed');
		type('');
		expect(document.body.textContent).not.toContain('feat/a');
	});

	it('ignores a late answer about the folder it was opened in before', async () => {
		let answerLate = (_branches: RemovedBranch[]) => {};
		removedBranches.mockReturnValueOnce(new Promise((resolve) => (answerLate = resolve)));
		workspace.openBranchSwitcher();
		workspace.closeBranchSwitcher();
		await show([removed('here', 5)]);
		answerLate([removed('elsewhere', 5), removed('elsewhere-2', 5)]);
		await new Promise((resolve) => setTimeout(resolve));
		expect(workspace.branchSwitcher.removed.map((branch) => branch.name)).toEqual(['here']);
	});

	it('says why a branch was not restored', async () => {
		restoreBranch.mockRejectedValueOnce(new Error('branch `feat/a` exists again, so it was not overwritten'));
		await show([removed('feat/a', 5)]);
		click('Recently removed');

		click('Restore');

		await vi.waitFor(() => expect(workspace.toast).toContain('exists again'));
	});
});
