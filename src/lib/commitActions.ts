// The git gestures of the Git panel and the commit tab, shared by both.
import { confirm } from '@tauri-apps/plugin-dialog';

import { coder } from './coder.svelte';
import { commitBlocker, type CommitComposer, type CommitMode, type GitRun } from './commitComposer.svelte';
import { ipc } from './ipc';
import { formatError } from './protocol';
import { workspace } from './state.svelte';

/** Run one git operation; a second one in the same project is ignored. */
async function exclusively(run: GitRun, work: (composer: CommitComposer) => Promise<void>): Promise<void> {
	const composer = workspace.commitComposer;
	if (composer.running !== null) {
		return;
	}
	composer.running = run;
	try {
		await work(composer);
	} finally {
		composer.running = null;
	}
}

/** Suggestions and prefills belong to the project that asked for them. */
function isStillShowing(composer: CommitComposer): boolean {
	return composer === workspace.commitComposer;
}

export function blockerFor(composer: CommitComposer, { isBusy = composer.running !== null } = {}): string | null {
	const selection = workspace.gitSelection;
	return commitBlocker({
		mergeMode: workspace.gitMergeState.inProgress,
		unmergedCount: workspace.gitMergeState.unmergedPaths.length,
		selectable: workspace.canSelectChanges,
		selectedCount: workspace.scmFilterPaths.filter((path) => selection.get(path) !== null).length,
		mode: composer.mode,
		hasAmendTarget: composer.amendTarget !== null,
		summary: composer.summary,
		branchName: composer.branchName,
		isBusy,
	});
}

export function commit(): Promise<void> {
	return exclusively('commit', async (composer) => {
		if (blockerFor(composer, { isBusy: false }) !== null) {
			return;
		}
		composer.error = null;
		const isMerge = workspace.gitMergeState.inProgress;
		if (!(await runCommit(composer))) {
			return;
		}
		// A merge commit uses only the summary; the rest of the draft waits.
		if (isMerge) {
			composer.summary = '';
			composer.mergePrefill = '';
		} else {
			composer.clear();
		}
		composer.isCommitted = true;
	});
}

function runCommit(composer: CommitComposer): Promise<boolean> {
	if (workspace.gitMergeState.inProgress) {
		return workspace.commitMerge(composer.summary);
	}
	if (composer.mode === 'new-branch') {
		return workspace.commitChangesOnNewBranch(composer.branchName, composer.message);
	}
	return workspace.commitChanges(composer.message, composer.mode === 'amend' ? composer.amendTarget : null);
}

/** Switch between a normal commit, an amend and a commit on a new branch. */
export async function setMode(next: CommitMode): Promise<void> {
	const composer = workspace.commitComposer;
	const previous = composer.mode;
	if (next === previous) {
		return;
	}
	composer.mode = next;
	composer.error = null;
	composer.amendTarget = null;
	composer.amendRead += 1;
	if (previous === 'amend' && composer.amendPrefill && composer.summary === composer.amendPrefill) {
		composer.summary = '';
		composer.amendPrefill = '';
	}
	if (next === 'amend') {
		await prefillHeadMessage(composer);
	}
	if (next === 'new-branch' && coder.signedIn) {
		void suggestMessage({ isAsked: false });
		void suggestBranchName({ isAsked: false });
	}
}

/** Takes note of the commit to amend, and offers its message for an empty
 *  field. Both come from one read, so they cannot be of different commits. */
async function prefillHeadMessage(composer: CommitComposer): Promise<void> {
	const asked = composer.amendRead;
	try {
		const last = await ipc.fs.gitHeadCommit();
		if (!last || !isStillShowing(composer) || asked !== composer.amendRead) {
			return;
		}
		composer.amendTarget = last.head;
		if (composer.summary.trim()) {
			return;
		}
		composer.summary = last.message;
		composer.amendPrefill = last.message;
	} catch {
		// The missing target keeps the commit button off, with the reason.
	}
}

/** `isAsked` suggestions report failure and replace what is there;
 *  automatic ones stay quiet and only fill an empty field. */
export async function suggestMessage({ isAsked }: { isAsked: boolean }): Promise<void> {
	const composer = workspace.commitComposer;
	if (composer.suggestingMessage || composer.running !== null || (!isAsked && composer.summary.trim())) {
		return;
	}
	composer.suggestingMessage = true;
	try {
		const selection = workspace.gitSelection;
		const picks = workspace.canSelectChanges ? selection.picks(workspace.scmFilterPaths) : null;
		const next = await ipc.coder.suggestCommitMessage(composer.summary, picks);
		if (!next.trim() || !isStillShowing(composer) || (!isAsked && composer.summary.trim())) {
			return;
		}
		composer.summary = next;
		composer.amendPrefill = '';
	} catch (err) {
		if (isAsked) {
			workspace.flash(`Could not suggest a commit message: ${formatError(err)}`);
		}
	} finally {
		composer.suggestingMessage = false;
	}
}

export async function suggestBranchName({ isAsked }: { isAsked: boolean }): Promise<void> {
	const composer = workspace.commitComposer;
	if (composer.suggestingBranch || (!isAsked && composer.branchName)) {
		return;
	}
	composer.suggestingBranch = true;
	try {
		const name = await ipc.coder.suggestBranchName(composer.summary);
		if (!name.trim() || !isStillShowing(composer) || (!isAsked && composer.branchName)) {
			return;
		}
		composer.branchName = name;
	} catch (err) {
		if (isAsked) {
			workspace.flash(`Could not suggest a branch name: ${formatError(err)}`);
		}
	} finally {
		composer.suggestingBranch = false;
	}
}

export function abortMerge(): Promise<void> {
	return exclusively('abort', async (composer) => {
		const isSure = await confirm('Abort the merge? Conflict resolutions made so far are discarded.', {
			title: 'Abort merge',
			kind: 'warning',
		});
		if (!isSure || !isStillShowing(composer)) {
			return;
		}
		// Read first: the panel drops the marker while the abort refreshes.
		const prefill = composer.mergePrefill;
		if (!(await workspace.abortMerge())) {
			return;
		}
		if (prefill && composer.summary === prefill) {
			composer.summary = '';
		}
		composer.mergePrefill = '';
	});
}

export function fetchOrigin(): Promise<void> {
	return exclusively('fetch', async () => {
		try {
			await ipc.fs.gitFetch();
			await workspace.refreshGitBranch();
		} catch (error) {
			workspace.flash(formatError(error));
		}
	});
}

export function publish(): Promise<void> {
	return exclusively('sync', async () => {
		await workspace.publishBranch();
	});
}

/** Pull first when behind; a diverged branch is pushed on the next click,
 *  after the rebased history has been seen. */
export function sync(): Promise<void> {
	return exclusively('sync', async () => {
		const branch = workspace.gitBranch;
		const isUntracked = branch.hasUpstream && !branch.upstreamTracked;
		if (!isUntracked && branch.ahead === 0 && branch.behind === 0) {
			return;
		}
		if (branch.behind > 0) {
			await workspace.pullChanges();
			return;
		}
		await workspace.pushChanges();
		// Refresh before the button re-enables, so it does not flicker back.
		await workspace.refreshGitBranch();
	});
}

export function updateFromDefault(): Promise<void> {
	return exclusively('merge', async () => {
		const ref = workspace.gitBranch.defaultBranchRemoteRef;
		if (ref === null) {
			return;
		}
		await workspace.mergeDefaultBranch(ref);
		await workspace.refreshGitBranch();
	});
}

export function revertAll(): Promise<void> {
	return exclusively('revert', async () => {
		if (workspace.scmFilterPaths.length > 0) {
			await workspace.discardPaths(workspace.scmFilterPaths);
		}
	});
}

export function undoCommit(): Promise<void> {
	return exclusively('undo', async (composer) => {
		const selection = workspace.gitSelection;
		const last = selection.lastCommit;
		const folder = workspace.activeFolderPath;
		if (!last || !folder) {
			return;
		}
		const isSure = await confirm(`Undo ${last.sha} on ${last.branch}? Your files and staged changes will be kept.`, {
			title: 'Undo local commit',
			kind: 'warning',
		});
		if (!isSure) {
			return;
		}
		try {
			await ipc.fs.gitUndoCommit(folder, last.branch, last.sha);
			selection.lastCommit = null;
			if (!composer.summary && !composer.description) {
				composer.summary = last.message;
			}
			composer.isCommitted = false;
		} catch (error) {
			workspace.flash(formatError(error));
		}
		// A failed undo can still have moved the commit, so refresh either way.
		if (folder === workspace.activeFolderPath) {
			await workspace.refreshGitBranch();
			await workspace.refreshActiveFolder();
		}
	});
}
