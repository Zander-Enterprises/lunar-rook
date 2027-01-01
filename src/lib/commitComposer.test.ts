import { describe, expect, it } from 'vitest';

import { commitBlocker, CommitComposer, type CommitReadiness } from './commitComposer.svelte';

const ready: CommitReadiness = {
	mergeMode: false,
	unmergedCount: 0,
	selectable: true,
	selectedCount: 1,
	mode: 'normal',
	hasAmendTarget: false,
	summary: 'Fix it',
	branchName: '',
	isBusy: false,
};

describe('commitBlocker', () => {
	// Each row flips one condition of a passing state, so each is shown to decide.
	it.each<[string, Partial<CommitReadiness>, boolean]>([
		['a ready normal commit', {}, false],
		['a running operation', { isBusy: true }, true],
		['a comparison other than HEAD', { selectable: false }, true],
		['no included file', { selectedCount: 0 }, true],
		['a blank summary', { summary: '  ' }, true],
		['a new branch without a name', { mode: 'new-branch' }, true],
		['a new branch with a name', { mode: 'new-branch', branchName: 'x' }, false],
		['a new branch without files', { mode: 'new-branch', branchName: 'x', selectedCount: 0 }, true],
		['an amend of the message only', { mode: 'amend', hasAmendTarget: true, selectedCount: 0 }, false],
		['an amend keeping the message', { mode: 'amend', hasAmendTarget: true, selectedCount: 0, summary: '' }, false],
		['an amend without a commit to replace', { mode: 'amend' }, true],
		['an amend against another base', { mode: 'amend', selectable: false, hasAmendTarget: true }, true],
		['a resolved merge', { mergeMode: true, selectable: false, selectedCount: 0 }, false],
		['an unresolved merge', { mergeMode: true, unmergedCount: 1 }, true],
		['a merge without a message', { mergeMode: true, summary: '' }, true],
	])('%s', (_name, change, isBlocked) => {
		expect(commitBlocker({ ...ready, ...change }) !== null).toBe(isBlocked);
	});
});

describe('CommitComposer.message', () => {
	it('joins summary and description, but not for an amend', () => {
		const composer = new CommitComposer();
		composer.summary = 'Subject ';
		composer.description = 'Body';
		expect(composer.message).toBe('Subject\n\nBody');
		composer.mode = 'amend';
		expect(composer.message).toBe('Subject ');
	});
});
