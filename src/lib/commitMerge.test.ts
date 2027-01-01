// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';

import { commit } from './commitActions';
import { CommitComposer } from './commitComposer.svelte';
import { workspace } from './state.svelte';

const { gitCommit, gitCommitSelected } = vi.hoisted(() => ({ gitCommit: vi.fn(), gitCommitSelected: vi.fn() }));
vi.mock('./ipc', () => ({
	ipc: { fs: { gitCommit, gitCommitSelected, gitStagedApart: () => Promise.resolve([]) } },
}));

// `git commit` for a merge runs in whichever folder is active.
describe('commitMerge', () => {
	it('commits nothing if the folder changed while it was checking', async () => {
		let active = new CommitComposer();
		Object.defineProperty(workspace, 'commitComposer', { get: () => active, configurable: true });
		vi.spyOn(workspace, 'findLeftoverConflictMarkerFiles').mockImplementation(async () => {
			active = new CommitComposer();
			return [];
		});
		await expect(workspace.commitMerge('Merge main')).resolves.toBe(false);
		expect(gitCommit).not.toHaveBeenCalled();
	});
});

describe('a refused amend', () => {
	it('says why and keeps the draft and its target', async () => {
		const composer = new CommitComposer();
		const target = { branch: 'refs/heads/topic', sha: 'a'.repeat(40) };
		composer.mode = 'amend';
		composer.amendTarget = target;
		composer.summary = 'My words';
		const selection = { picks: () => [{ path: 'a.ts', partial: null }], get: () => ({}) };
		for (const [name, value] of Object.entries({
			commitComposer: composer,
			gitSelection: selection,
			scmFilterPaths: ['a.ts'],
			canSelectChanges: true,
			activeFolderPath: '/sample',
		})) {
			Object.defineProperty(workspace, name, { get: () => value, configurable: true });
		}
		gitCommitSelected.mockRejectedValue(new Error('The branch or commit changed since Amend was chosen.'));
		await commit();
		expect(gitCommitSelected).toHaveBeenCalledWith('/sample', 'My words', target, selection.picks(), false, null);
		expect(composer.error).toContain('changed since Amend');
		expect([composer.summary, composer.mode, composer.running]).toEqual(['My words', 'amend', null]);
		expect(composer.amendTarget).toEqual(target);
	});
});
