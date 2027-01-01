// What one project's next commit says. Kept per project, so switching
// folders never carries a draft into another repository.

import type { GitHead } from './protocol';

export type CommitMode = 'normal' | 'amend' | 'new-branch';

/** The git operation in flight; one at a time per project. */
export type GitRun = 'commit' | 'sync' | 'merge' | 'abort' | 'revert' | 'fetch' | 'undo';

export class CommitComposer {
	summary = $state('');
	description = $state('');
	mode = $state<CommitMode>('normal');
	branchName = $state('');
	running = $state<GitRun | null>(null);
	suggestingMessage = $state(false);
	suggestingBranch = $state(false);
	/** Why the last commit failed. */
	error = $state<string | null>(null);
	/** Set after a commit, until the draft changes again. */
	isCommitted = $state(false);
	/** The commit an amend replaces. Set only by choosing Amend. */
	amendTarget = $state<GitHead | null>(null);
	/** Counts mode changes, so only the latest amend read is used. */
	amendRead = 0;
	/** Text written here for an amend or a merge, cleared again if untouched. */
	amendPrefill = '';
	mergePrefill = '';

	get message(): string {
		const description = this.mode === 'amend' ? '' : this.description.trim();
		return description ? `${this.summary.trim()}\n\n${description}` : this.summary;
	}

	clear(): void {
		this.summary = '';
		this.description = '';
		this.mode = 'normal';
		this.branchName = '';
		this.amendPrefill = '';
		this.amendTarget = null;
		this.amendRead += 1;
		this.mergePrefill = '';
		this.error = null;
	}
}

export type CommitReadiness = {
	mergeMode: boolean;
	unmergedCount: number;
	/** Whether files can be picked, i.e. the view compares against HEAD. */
	selectable: boolean;
	selectedCount: number;
	mode: CommitMode;
	hasAmendTarget: boolean;
	summary: string;
	branchName: string;
	isBusy: boolean;
};

/** Why the commit button is disabled, or `null` when it may be pressed. */
export function commitBlocker(state: CommitReadiness): string | null {
	if (state.isBusy) {
		return 'Wait for the running git operation.';
	}
	const hasSummary = state.summary.trim().length > 0;
	if (state.mergeMode) {
		if (state.unmergedCount > 0) {
			return `Resolve ${state.unmergedCount} conflicted file${state.unmergedCount === 1 ? '' : 's'} first.`;
		}
		return hasSummary ? null : 'Write a merge commit message.';
	}
	if (!state.selectable) {
		return 'Compare with HEAD to commit.';
	}
	// An amend may change only the message, or keep it.
	if (state.mode === 'amend') {
		return state.hasAmendTarget ? null : 'No commit to amend was read. Choose Normal, then Amend, to try again.';
	}
	if (state.selectedCount === 0) {
		return 'Include at least one file.';
	}
	if (!hasSummary) {
		return 'Write a summary.';
	}
	if (state.mode === 'new-branch' && state.branchName.trim().length === 0) {
		return 'Name the new branch.';
	}
	return null;
}
