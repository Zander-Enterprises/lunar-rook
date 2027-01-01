import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
	abortMerge,
	commit,
	revertAll,
	setMode,
	suggestMessage,
	sync,
	undoCommit,
	updateFromDefault,
} from './commitActions';
import { CommitComposer } from './commitComposer.svelte';

const fake = vi.hoisted(() => ({
	workspace: {} as Record<string, unknown>,
	commitChanges: vi.fn(),
	commitChangesOnNewBranch: vi.fn(),
	commitMerge: vi.fn(),
	pushChanges: vi.fn(),
	head: vi.fn(),
	suggest: vi.fn(),
	confirm: vi.fn(),
	undo: vi.fn(),
	abort: vi.fn(),
	pull: vi.fn(),
	update: vi.fn(),
	discard: vi.fn(),
	refreshBranch: vi.fn(),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: fake.confirm }));
vi.mock('./state.svelte', () => ({ workspace: fake.workspace }));
vi.mock('./coder.svelte', () => ({ coder: { signedIn: false } }));
vi.mock('./ipc', () => ({
	ipc: {
		fs: { gitHeadCommit: fake.head, gitUndoCommit: fake.undo },
		coder: { suggestCommitMessage: fake.suggest },
	},
}));

let composer: CommitComposer;

beforeEach(() => {
	vi.resetAllMocks();
	fake.confirm.mockResolvedValue(true);
	composer = new CommitComposer();
	composer.summary = 'Fix it';
	composer.description = 'Why';
	Object.assign(fake.workspace, {
		commitComposer: composer,
		canSelectChanges: true,
		gitMergeState: { inProgress: false, unmergedPaths: [] },
		gitSelection: { get: () => undefined, picks: () => [] },
		scmFilterPaths: ['a.ts'],
		commitChanges: fake.commitChanges,
		commitChangesOnNewBranch: fake.commitChangesOnNewBranch,
		commitMerge: fake.commitMerge,
		pushChanges: fake.pushChanges,
		flash: vi.fn(),
		abortMerge: fake.abort,
		pullChanges: fake.pull,
		mergeDefaultBranch: fake.update,
		discardPaths: fake.discard,
		refreshGitBranch: fake.refreshBranch,
		refreshActiveFolder: vi.fn(),
		activeFolderPath: '/sample',
		gitBranch: { name: 'topic', hasUpstream: true, upstreamTracked: true },
	});
});

const headA = { head: { branch: 'refs/heads/topic', sha: 'a'.repeat(40) }, message: 'Old subject' };
const headB = { head: { branch: 'refs/heads/topic', sha: 'b'.repeat(40) }, message: 'New subject' };

describe('commit', () => {
	it('clears the draft after committing, and never pushes', async () => {
		fake.commitChanges.mockResolvedValue(true);
		await commit();
		expect(fake.commitChanges).toHaveBeenCalledWith('Fix it\n\nWhy', null);
		expect([composer.summary, composer.description, composer.isCommitted]).toEqual(['', '', true]);
		expect(fake.pushChanges).not.toHaveBeenCalled();
	});

	it('keeps the whole draft when the commit fails', async () => {
		fake.commitChanges.mockResolvedValue(false);
		await commit();
		expect([composer.summary, composer.description, composer.running]).toEqual(['Fix it', 'Why', null]);
	});

	it('ignores a second press while the first is running', async () => {
		let finish: (done: boolean) => void = () => {};
		fake.commitChanges.mockReturnValue(new Promise<boolean>((resolve) => (finish = resolve)));
		const first = commit();
		await commit();
		finish(true);
		await first;
		expect(fake.commitChanges).toHaveBeenCalledOnce();
	});

	it('clears only the project it committed, after a folder switch', async () => {
		const other = new CommitComposer();
		other.summary = 'Unrelated';
		fake.commitChanges.mockImplementation(async () => {
			fake.workspace['commitComposer'] = other;
			return true;
		});
		await commit();
		expect([composer.summary, other.summary]).toEqual(['', 'Unrelated']);
	});

	it('uses the new branch name in new-branch mode', async () => {
		composer.mode = 'new-branch';
		composer.branchName = 'topic';
		fake.commitChangesOnNewBranch.mockResolvedValue(true);
		await commit();
		expect(fake.commitChangesOnNewBranch).toHaveBeenCalledWith('topic', 'Fix it\n\nWhy');
		expect(fake.commitChanges).not.toHaveBeenCalled();
	});

	it('keeps the description when committing a merge', async () => {
		fake.workspace['gitMergeState'] = { inProgress: true, unmergedPaths: [] };
		fake.commitMerge.mockResolvedValue(true);
		await commit();
		expect(fake.commitMerge).toHaveBeenCalledWith('Fix it');
		expect([composer.summary, composer.description]).toEqual(['', 'Why']);
	});

	it('does nothing when the draft is not ready', async () => {
		composer.summary = '';
		await commit();
		expect(fake.commitChanges).not.toHaveBeenCalled();
	});
});

describe('setMode', () => {
	it('prefills an empty amend and takes the untouched prefill back', async () => {
		composer.summary = '';
		fake.head.mockResolvedValue({ ...headA, message: 'Old subject' });
		await setMode('amend');
		expect(composer.summary).toBe('Old subject');
		await setMode('normal');
		expect(composer.summary).toBe('');
	});

	it('keeps a typed message across mode changes', async () => {
		await setMode('amend');
		await setMode('normal');
		expect(composer.summary).toBe('Fix it');
	});
});

describe('suggestMessage', () => {
	it('drops a suggestion that arrives after a folder switch', async () => {
		const other = new CommitComposer();
		fake.suggest.mockImplementation(async () => {
			fake.workspace['commitComposer'] = other;
			return 'Suggested';
		});
		await suggestMessage({ isAsked: true });
		expect([composer.summary, other.summary]).toEqual(['Fix it', '']);
	});
});

/** What the panel does while the merge state refreshes: the prefill marker
 *  is dropped before `abortMerge` returns. */
function endMergeLikeThePanel(): Promise<boolean> {
	if (composer.summary === composer.mergePrefill) {
		composer.summary = '';
	}
	composer.mergePrefill = '';
	return Promise.resolve(true);
}

describe('abortMerge', () => {
	it('keeps a typed summary', async () => {
		composer.mergePrefill = 'Merge main';
		composer.summary = 'Merge main, keeping our table';
		fake.abort.mockImplementation(endMergeLikeThePanel);
		await abortMerge();
		expect(composer.summary).toBe('Merge main, keeping our table');
	});

	it('keeps a summary that was there before the merge', async () => {
		fake.abort.mockImplementation(endMergeLikeThePanel);
		await abortMerge();
		expect(composer.summary).toBe('Fix it');
	});

	it('removes an untouched prefill', async () => {
		composer.mergePrefill = composer.summary = 'Merge main';
		fake.abort.mockResolvedValue(true);
		await abortMerge();
		expect(composer.summary).toBe('');
	});

	it.each([
		['the confirmation is refused', () => fake.confirm.mockResolvedValue(false), 0],
		['git fails', () => fake.abort.mockResolvedValue(false), 1],
		[
			'the folder changed while asking',
			() =>
				fake.confirm.mockImplementation(async () => {
					fake.workspace['commitComposer'] = new CommitComposer();
					return true;
				}),
			0,
		],
	])('changes nothing when %s', async (_name, arrange, calls) => {
		composer.mergePrefill = composer.summary = 'Merge main';
		arrange();
		await abortMerge();
		expect(fake.abort).toHaveBeenCalledTimes(calls);
		expect([composer.summary, composer.running]).toEqual(['Merge main', null]);
	});
});

describe('amend target', () => {
	beforeEach(() => {
		composer.summary = '';
		fake.head.mockResolvedValue(headA);
	});

	it('sends the commit the message was read from, even if HEAD moves later', async () => {
		await setMode('amend');
		fake.head.mockResolvedValue(headB);
		await commit();
		expect(fake.commitChanges).toHaveBeenCalledWith('Old subject', headA.head);
	});

	it('keeps draft and target when the host refuses', async () => {
		await setMode('amend');
		composer.summary = 'My words';
		fake.commitChanges.mockResolvedValue(false);
		await commit();
		await commit();
		expect(fake.commitChanges).toHaveBeenLastCalledWith('My words', headA.head);
		expect([composer.summary, composer.mode]).toEqual(['My words', 'amend']);
	});

	it('takes a new target only by choosing Amend again, keeping an edited draft', async () => {
		await setMode('amend');
		composer.summary = 'My words';
		fake.head.mockResolvedValue(headB);
		await setMode('normal');
		await setMode('amend');
		await commit();
		expect(fake.commitChanges).toHaveBeenCalledWith('My words', headB.head);
	});

	it('names a target for an amend that changes only the message, or nothing', async () => {
		composer.summary = 'Typed first';
		fake.workspace['scmFilterPaths'] = [];
		await setMode('amend');
		await commit();
		expect(fake.commitChanges).toHaveBeenCalledWith('Typed first', headA.head);
	});

	it.each([
		['is still being read', () => new Promise(() => {})],
		['could not be read', () => Promise.reject(new Error('no'))],
		['does not exist', () => Promise.resolve(null)],
	])('cannot commit while the target %s', async (_name, read) => {
		composer.summary = 'Typed first';
		fake.head.mockImplementation(read);
		void setMode('amend');
		await Promise.resolve();
		await commit();
		expect(fake.commitChanges).not.toHaveBeenCalled();
		expect(composer.summary).toBe('Typed first');
	});

	it.each([
		['first', [0, 1]],
		['last', [1, 0]],
	])('uses only the latest read when the older one answers %s', async (_name, order) => {
		const answers: ((last: typeof headA) => void)[] = [];
		fake.head.mockImplementation(() => new Promise((resolve) => answers.push(resolve)));
		const older = setMode('amend');
		await setMode('normal');
		const newer = setMode('amend');
		for (const index of order) {
			answers[index]?.([headA, headB][index] ?? headA);
			await Promise.resolve();
		}
		await Promise.all([older, newer]);
		expect([composer.summary, composer.amendTarget]).toEqual([headB.message, headB.head]);
	});

	it('ignores a read that answers after Amend was left', async () => {
		let answer = (_commit: typeof headA) => {};
		fake.head.mockReturnValue(new Promise((resolve) => (answer = resolve)));
		const choosing = setMode('amend');
		await setMode('normal');
		answer(headA);
		await choosing;
		expect([composer.amendTarget, composer.summary]).toEqual([null, '']);
	});
});

describe('undoCommit', () => {
	const last = { branch: 'topic', sha: 'aaaaaaa', message: 'Undone subject' };
	let selection: { lastCommit: typeof last | null };

	beforeEach(() => {
		composer.summary = composer.description = '';
		selection = { lastCommit: last };
		fake.workspace['gitSelection'] = selection;
	});

	it('brings the message back', async () => {
		await undoCommit();
		expect(fake.undo).toHaveBeenCalledWith('/sample', 'topic', 'aaaaaaa');
		expect([composer.summary, selection.lastCommit]).toEqual(['Undone subject', null]);
	});

	it('does nothing when refused', async () => {
		fake.confirm.mockResolvedValue(false);
		await undoCommit();
		expect(fake.undo).not.toHaveBeenCalled();
	});

	it('keeps what it knew when git refuses', async () => {
		fake.undo.mockRejectedValue(new Error('moved'));
		await undoCommit();
		expect([composer.summary, selection.lastCommit, composer.running]).toEqual(['', last, null]);
	});

	it('writes only to its own project after a folder switch', async () => {
		const other = new CommitComposer();
		fake.undo.mockImplementation(async () => {
			fake.workspace['commitComposer'] = other;
			fake.workspace['activeFolderPath'] = '/other';
		});
		await undoCommit();
		expect([composer.summary, other.summary]).toEqual(['Undone subject', '']);
		expect(fake.refreshBranch).not.toHaveBeenCalled();
	});
});

describe('remote and tree actions', () => {
	it('only pulls when behind, and never pushes on the same click', async () => {
		fake.workspace['gitBranch'] = { ahead: 2, behind: 1, hasUpstream: true, upstreamTracked: true };
		await sync();
		expect(fake.pull).toHaveBeenCalledOnce();
		expect(fake.pushChanges).not.toHaveBeenCalled();
	});

	it('updates from the default branch only when one is known', async () => {
		fake.workspace['gitBranch'] = { defaultBranchRemoteRef: null };
		await updateFromDefault();
		expect(fake.update).not.toHaveBeenCalled();
		fake.workspace['gitBranch'] = { defaultBranchRemoteRef: 'origin/main' };
		await updateFromDefault();
		expect(fake.update).toHaveBeenCalledWith('origin/main');
	});

	it.each([
		['update from main', () => updateFromDefault(), fake.update],
		['revert all', () => revertAll(), fake.discard],
		['sync', () => sync(), fake.pull],
	])('does not start %s while another git operation runs', async (_name, action, call) => {
		composer.running = 'commit';
		fake.workspace['gitBranch'] = { behind: 1, defaultBranchRemoteRef: 'origin/main' };
		await action();
		expect(call).not.toHaveBeenCalled();
	});

	it('reverts nothing when nothing changed', async () => {
		fake.workspace['scmFilterPaths'] = [];
		await revertAll();
		expect(fake.discard).not.toHaveBeenCalled();
	});
});
