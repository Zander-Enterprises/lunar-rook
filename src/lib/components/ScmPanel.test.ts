// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { CommitComposer } from '../commitComposer.svelte';
import { GitSelection } from '../gitSelection.svelte';
import ScmPanel from './ScmPanel.svelte';

const fake = vi.hoisted(() => ({ workspace: {} as Record<string, unknown> }));
vi.mock('../state.svelte', () => ({ workspace: fake.workspace }));
vi.mock('../coder.svelte', () => ({ coder: {} }));
vi.mock('../ipc', () => ({ ipc: {} }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));

const entries = [
	{ path: 'src/one.ts', status: 'modified' },
	{ path: 'two.ts', status: 'conflicted' },
];
const openFile = vi.fn();
const setDiffMode = vi.fn();
const openCommitComposer = vi.fn();
let selection: GitSelection;
let panel: ReturnType<typeof mount> | undefined;

function show(overrides: Record<string, unknown> = {}): void {
	Object.assign(fake.workspace, {
		gitBranch: {
			name: 'topic',
			hasUpstream: true,
			upstreamTracked: true,
			ahead: 0,
			behind: 0,
			prUrl: null,
			previousBranch: null,
			defaultBranchRemoteRef: null,
			defaultBranchBehind: 0,
		},
		gitMergeState: { inProgress: false, unmergedPaths: [] },
		commitComposer: new CommitComposer(),
		canSelectChanges: true,
		gitSelection: selection,
		gitStatusEntries: entries,
		scmFilterPaths: entries.map((entry) => entry.path),
		scmChangeCount: entries.length,
		gitCommits: [],
		compareBaseline: 'head',
		defaultBranchName: null,
		activePath: null,
		activeFolderPath: '/sample',
		activeFolder: null,
		openFile,
		setDiffMode,
		openCommitComposer,
		...overrides,
	});
	panel = mount(ScmPanel, { target: document.body });
	flushSync();
}

const button = (text: string) =>
	[...document.querySelectorAll('button')].find((el) => el.textContent?.trim().startsWith(text))!;

beforeEach(() => {
	vi.clearAllMocks();
	selection = new GitSelection();
});
afterEach(async () => {
	await unmount(panel!);
	document.body.innerHTML = '';
});

describe('Git panel', () => {
	it('opens the commit tab for the included files', () => {
		selection.set(['two.ts'], false);
		show();
		button('Commit 1 file…').click();
		expect(openCommitComposer).toHaveBeenCalledOnce();
	});

	it('leaves hidden files as they were when the filter is on', () => {
		selection.set(['two.ts'], false);
		show();
		const filter = document.querySelector<HTMLInputElement>('[aria-label="Filter files"]')!;
		filter.value = 'one';
		filter.dispatchEvent(new Event('input', { bubbles: true }));
		flushSync();
		expect(document.querySelectorAll('.change')).toHaveLength(1);
		expect(selection.get('two.ts')).toBeNull();
		expect(document.body.textContent).toContain('1 of 2 included');
	});

	it('opens a conflicted file in the editor and a changed one as a diff', () => {
		show();
		document.querySelector<HTMLButtonElement>('[title="two.ts"]')!.click();
		expect(setDiffMode).toHaveBeenLastCalledWith('two.ts', false);
		document.querySelector<HTMLButtonElement>('[title="src/one.ts"]')!.click();
		expect(setDiffMode).toHaveBeenLastCalledWith('src/one.ts', true);
	});

	it('seeds an empty merge message, and leaves a typed one alone', () => {
		const merging = { inProgress: true, unmergedPaths: [], defaultMessage: 'Merge main' };
		const empty = new CommitComposer();
		show({ gitMergeState: merging, commitComposer: empty });
		expect([empty.summary, empty.mergePrefill]).toEqual(['Merge main', 'Merge main']);
		const typed = new CommitComposer();
		typed.summary = 'Mine';
		show({ gitMergeState: merging, commitComposer: typed });
		expect([typed.summary, typed.mergePrefill]).toEqual(['Mine', '']);
	});

	it('offers no inclusion boxes against another base', () => {
		show({ canSelectChanges: false });
		expect(document.querySelector('input[type="checkbox"]')).toBeNull();
		expect(document.body.textContent).toContain('2 changed files');
	});
});
