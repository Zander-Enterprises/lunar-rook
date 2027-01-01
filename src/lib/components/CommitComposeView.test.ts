// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { CommitComposer } from '../commitComposer.svelte';
import CommitComposeView from './CommitComposeView.svelte';

const fake = vi.hoisted(() => ({ workspace: {} as Record<string, unknown>, commit: vi.fn() }));
vi.mock('../state.svelte', () => ({ workspace: fake.workspace }));
vi.mock('../coder.svelte', () => ({ coder: { signedIn: false } }));
vi.mock('../commitActions', () => ({ blockerFor: () => null, commit: fake.commit }));

let composer: CommitComposer;
let view: ReturnType<typeof mount> | undefined;
const setCompareBaseline = vi.fn();
const closeFile = vi.fn();

function show(overrides: Record<string, unknown> = {}): void {
	Object.assign(fake.workspace, {
		commitComposer: composer,
		gitBranch: { name: 'topic', hasUpstream: true, upstreamTracked: true, ahead: 0, behind: 0 },
		gitMergeState: { inProgress: false, unmergedPaths: [] },
		gitSelection: { get: () => undefined },
		scmFilterPaths: ['a.ts'],
		canSelectChanges: true,
		activeFolderPath: '/sample',
		setCompareBaseline,
		closeFile,
		...overrides,
	});
	view = mount(CommitComposeView, { target: document.body, props: { side: 'left' } });
	flushSync();
}

const button = (text: string) =>
	[...document.querySelectorAll('button')].find((el) => el.textContent?.trim().startsWith(text))!;

beforeEach(() => {
	vi.clearAllMocks();
	composer = new CommitComposer();
	composer.summary = 'Draft';
});
afterEach(async () => {
	await unmount(view!);
	document.body.innerHTML = '';
});

describe('commit tab', () => {
	it('offers to compare with HEAD, keeping the draft', () => {
		show({ canSelectChanges: false });
		button('Compare with HEAD to commit').click();
		expect(setCompareBaseline).toHaveBeenCalledWith('head');
		expect(composer.summary).toBe('Draft');
	});

	it('commits on Ctrl+Enter, not on a plain Enter', () => {
		show();
		const field = document.querySelector('[aria-label="Commit message"]')!;
		field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
		expect(fake.commit).not.toHaveBeenCalled();
		field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true }));
		expect(fake.commit).toHaveBeenCalledOnce();
	});

	it('names the commit chosen for amending, not where HEAD is now', () => {
		composer.mode = 'amend';
		composer.amendTarget = { branch: 'refs/heads/topic', sha: `1234567${'0'.repeat(33)}` };
		show({ gitBranch: { name: 'topic', headShortSha: 'fffffff', hasUpstream: true, ahead: 0, behind: 0 } });
		expect(document.body.textContent).toContain('Rewrites commit 1234567.');
		expect(document.body.textContent).not.toContain('fffffff');
	});

	it('shows why a commit was refused, with the draft still there', () => {
		composer.error = 'Commit failed: the branch or commit changed';
		show();
		expect(document.querySelector('[role="alert"]')?.textContent).toContain('branch or commit changed');
		expect(document.querySelector<HTMLTextAreaElement>('[aria-label="Commit message"]')?.value).toBe('Draft');
	});

	it('keeps the draft on Cancel', () => {
		show();
		button('Cancel').click();
		expect(closeFile).toHaveBeenCalledWith('compose://commit', 'left');
		expect(composer.summary).toBe('Draft');
	});
});
