<script lang="ts">
	// The Git panel: where you are, what changed, what goes into the next
	// commit and what needs publishing. The message is written in the commit tab.
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { workspace } from '../state.svelte';
	import { ipc } from '../ipc';
	import {
		abortMerge,
		fetchOrigin,
		publish,
		revertAll,
		setMode,
		sync,
		undoCommit,
		updateFromDefault,
	} from '../commitActions';
	import { isReviewPath } from '../util/reviewPath';
	import type { GitStatusEntry } from '../protocol';
	import ContextMenu from './ContextMenu.svelte';
	import type { ContextMenuItem } from './contextMenu';
	import BranchIcon from './icons/BranchIcon.svelte';
	import RefreshIcon from './icons/RefreshIcon.svelte';

	const branch = $derived(workspace.gitBranch);

	// Short label for the SCM compare-baseline pill — e.g.
	// `'main'` / `'master'`. Resolved from
	// `FolderState.defaultBranchName` when the `'default'`
	// baseline is active and applicable, else falls back to
	// `branch.defaultBranchRemoteRef` so the pill can suggest
	// "vs main" before the user ever flips the toggle (lets the
	// affordance signal what it'd compare against). `null` means
	// "no default branch resolvable" — the pill suppresses
	// itself entirely in that case.
	const compareLabel = $derived.by(() => {
		const ref = workspace.defaultBranchName ?? branch.defaultBranchRemoteRef;
		if (ref === null) {
			return null;
		}
		const slash = ref.indexOf('/');
		return slash === -1 ? ref : ref.slice(slash + 1);
	});

	// On the default branch itself the toggle is meaningless
	// (merge-base = HEAD, diff is empty). Suppress the pill
	// rather than rendering an inert "vs main" you can't click
	// usefully.
	const compareToggleApplicable = $derived(
		compareLabel !== null && branch.name !== null && branch.name !== compareLabel,
	);
	const branchLabel = $derived.by(() => {
		if (branch.name !== null) {
			return branch.name;
		}
		if (branch.headShortSha !== null) {
			// Detached HEAD: surface the SHA so the user knows
			// where they are. Parens distinguish "this is a hash,
			// not a branch name".
			return `(${branch.headShortSha})`;
		}
		return null;
	});

	const composer = $derived(workspace.commitComposer);
	const busy = $derived(composer.running !== null);
	const mergeMode = $derived(workspace.gitMergeState.inProgress);
	const unmergedCount = $derived(workspace.gitMergeState.unmergedPaths.length);
	const mergeRefLabel = $derived(workspace.gitMergeState.mergingRef ?? 'merge');

	const changeCount = $derived(workspace.scmChangeCount);
	let historyOpen = $state(false);
	let filter = $state('');
	const selectable = $derived(workspace.canSelectChanges);
	const paths = $derived(workspace.scmFilterPaths);
	const selection = $derived(workspace.gitSelection);
	const selected = $derived(paths.filter((path) => selection.get(path) !== null));
	const allSelected = $derived(paths.length > 0 && paths.every((path) => selection.get(path) === undefined));
	const visible = $derived.by(() => {
		const wanted = filter.toLowerCase();
		// Git names a path twice that was unstaged and is still there.
		const seen = new Set<string>();
		const entries = workspace.gitStatusEntries.filter((entry) => {
			if (entry.status === 'ignored' || seen.has(entry.path) || !entry.path.toLowerCase().includes(wanted)) {
				return false;
			}
			seen.add(entry.path);
			return true;
		});
		return entries.toSorted((one, other) => Number(isConflicted(other)) - Number(isConflicted(one)));
	});
	const commits = $derived(
		workspace.gitCommits.filter((c) =>
			(c.subject + ' ' + c.author + ' ' + c.sha).toLowerCase().includes(filter.toLowerCase()),
		),
	);
	const canUndo = $derived(
		selection.lastCommit !== null &&
			selection.lastCommit.branch === branch.name &&
			selection.lastCommit.sha === branch.headShortSha &&
			(!branch.hasUpstream || branch.ahead > 0),
	);
	const checkout = $derived.by(() => {
		const name = workspace.activeFolderPath?.split('/').at(-1) ?? '';
		return workspace.activeFolder?.origin.kind === 'worktree' ? `Worktree ${name}` : `Checkout ${name}`;
	});

	function isConflicted(entry: GitStatusEntry): boolean {
		return entry.status === 'conflicted';
	}

	function review(entry: GitStatusEntry) {
		const { path } = entry;
		// Only the plain editor offers Accept current / incoming / both.
		if (isConflicted(entry)) {
			openSource(path);
			return;
		}
		if (workspace.isReviewTabVisible) {
			workspace.requestReviewScroll(path);
			return;
		}
		workspace.setDiffMode(path, true);
		void workspace.openFile(path);
	}

	function openSource(path: string) {
		workspace.setDiffMode(path, false);
		void workspace.openFile(path);
	}

	async function amendLastCommit() {
		await setMode('amend');
		workspace.openCommitComposer();
	}

	// "Publish branch" lives in the same slot as the sync button
	// and takes priority: when a real branch is checked out but
	// has no upstream configured (freshly-created locally, never
	// pushed), `git push` would fail with "no upstream branch" —
	// the user actually wants `git push -u origin <branch>` here.
	// The same applies to a *foreign* upstream (`upstreamForeign`):
	// a branch made with `git checkout -b feature origin/main`
	// tracks `refs/heads/main`, so a plain push would target the
	// shared branch. Publishing creates `origin/<branch>` and
	// re-points tracking instead. Detached HEAD (`branch.name ===
	// null`) is excluded; there's nothing to publish.
	const needsPublish = $derived(branch.name !== null && (!branch.hasUpstream || branch.upstreamForeign));

	// "Open PR" button visibility. We surface the affordance only
	// when:
	//   - the backend produced a PR URL (recognised remote host
	//     and a non-detached branch, so `prUrl !== null`),
	//   - the branch has been published — i.e. not `needsPublish`
	//     (no point asking GitHub to PR a remote branch that
	//     doesn't exist yet, including the foreign-upstream case
	//     where the branch only tracks the shared default branch),
	//   - the branch isn't main / master (PR'ing the default branch
	//     into itself is never the intent — and the extra click on
	//     the branch you most often have checked out would be a
	//     papercut).
	// Hardcoding the default-branch names is the "hardcode first,
	// configure later" rule from AGENTS.md; if a team uses a
	// different default we'll add a config knob then.
	//
	// When `workspace.gitExistingPrUrl` is set (a `gh pr list
	// --head <branch>` call resolved a matching open PR), prefer
	// that over `branch.prUrl` so the button takes the user to the
	// existing PR rather than the create-PR form. The gating above
	// still applies to the visibility decision; the URL swap is
	// orthogonal.
	const prButtonVisible = $derived.by(() => {
		if (branch.prUrl === null || needsPublish) {
			return false;
		}
		if (branch.name === 'main' || branch.name === 'master') {
			return false;
		}
		return true;
	});

	const prUrl = $derived.by(() => {
		if (!prButtonVisible) {
			return null;
		}
		return workspace.gitExistingPrUrl ?? branch.prUrl;
	});

	const prIsExisting = $derived(prButtonVisible && workspace.gitExistingPrUrl !== null);

	function openPr() {
		if (prUrl === null) {
			return;
		}
		const url = prUrl;
		void (async () => {
			await openUrl(prIsExisting ? url : await withTraceFooter(url));
		})();
	}

	// GitHub's create-PR page prefills the description from a
	// `?body=` query param, so the create path appends a footer
	// linking the currently open coder session's Hub trace — but
	// only when the workspace has a bucket bound and that session
	// has actually been uploaded (the viewer URL 404s otherwise).
	// Best-effort by design: any miss (no session, IPC error)
	// falls back to the plain create-PR URL rather than blocking
	// the click. The existing-PR path never gets here — query
	// params do nothing on an already-open PR.
	async function withTraceFooter(base: string): Promise<string> {
		try {
			const [binding, session] = await Promise.all([ipc.coder.hubGetBinding(), ipc.coder.activeSession()]);
			if (binding === null || session === null || binding.uploaded[session.id] === undefined) {
				return base;
			}
			const traceUrl = await ipc.coder.hubSessionUrl(session.id);
			return `${base}?body=${encodeURIComponent(`---\n\nAgent trace: ${traceUrl}`)}`;
		} catch {
			return base;
		}
	}

	// `true` iff the branch has commits to pull or push — the sync
	// button is shown otherwise. Counts render as separate spans
	// inside the button so each direction can carry its own glyph
	// (`N↓` for behind, `M↑` for ahead). Diverged branches show
	// both, matching Cursor's / VSCode's "Sync Changes" pattern.
	//
	// For a fork-PR upstream (`!upstreamTracked`) we can't compute
	// ahead / behind without a network call, so the counters are
	// always 0. We surface the sync button anyway — without the
	// count badges — so the user can still push commits back to
	// the fork after committing locally. The button is a no-op
	// (git reports "Everything up-to-date") when there's nothing
	// to push, which is acceptable for the edge case.
	const canSync = $derived(!needsPublish && (branch.ahead > 0 || branch.behind > 0 || !branch.upstreamTracked));

	// Local short name of the repo's default branch, derived from
	// the remote-tracking ref (`origin/main` → `main`). Used in
	// the "Update from <name>" button label and confirm-flash so
	// the user sees the local-style name they recognise rather
	// than the disambiguated remote-tracking string.
	const defaultBranchShortName = $derived.by(() => {
		const ref = branch.defaultBranchRemoteRef;
		if (ref === null) {
			return null;
		}
		const slash = ref.indexOf('/');
		if (slash < 0) {
			return ref;
		}
		return ref.slice(slash + 1);
	});

	// "Update from main" affordance. Only shown when the remote
	// default branch has commits we don't, AND we're not on it
	// ourselves (the regular `Sync Changes` button covers the
	// "I'm on main and origin/main moved" case via `behind`).
	// Auto-fetch keeps `defaultBranchBehind` current; we don't
	// fetch here, the merge runs against whatever the local
	// remote-tracking ref points at right now.
	const canMergeDefault = $derived(!busy && branch.defaultBranchRemoteRef !== null && branch.defaultBranchBehind > 0);

	// One-click "switch to the default branch". Shown only when a
	// default is known and we're not already on it — the common
	// "I'm done on this branch, take me back to main to start fresh"
	// gesture, without opening the branch switcher. A dirty tree is
	// surfaced by git's own refusal (via `switchToBranch`).
	const canSwitchToDefault = $derived(
		!busy && defaultBranchShortName !== null && branch.name !== null && branch.name !== defaultBranchShortName,
	);
	async function switchToDefault() {
		if (defaultBranchShortName === null) {
			return;
		}
		await workspace.switchToBranch({ kind: 'local', name: defaultBranchShortName });
	}

	// "Switch back" — the inverse of `switchToDefault`, shown when we're
	// sitting on the default branch and git remembers a previous branch
	// (`@{-1}`). Reuses the same `git switch <name>` path so a dirty tree
	// is surfaced by git's own refusal and the branch label refreshes
	// through the regular `switchToBranch` flow. Hidden when there's no
	// recorded previous branch (fresh repo, or the previous state was
	// detached HEAD) or when it would target the branch we're already on.
	const canSwitchToPrevious = $derived(
		!busy &&
			workspace.gitBranch.name !== null &&
			workspace.gitBranch.name === defaultBranchShortName &&
			workspace.gitBranch.previousBranch !== null &&
			workspace.gitBranch.previousBranch !== workspace.gitBranch.name,
	);
	async function switchToPrevious() {
		const target = workspace.gitBranch.previousBranch;
		if (target === null || target === workspace.gitBranch.name) {
			return;
		}
		await workspace.switchToBranch({ kind: 'local', name: target });
	}

	// Tooltip detail for the sync button. Plain-text fallback for
	// the (Push / Pull / Sync) labels that we used to bake into
	// the button text.
	const syncTitle = $derived.by(() => {
		const a = branch.ahead;
		const b = branch.behind;
		if (a > 0 && b > 0) {
			// Diverged: first click rebases local commits on top
			// of upstream, second click pushes. The tooltip
			// mirrors what the click will actually do *right
			// now* so it doesn't oversell the operation.
			return `Rebase ${a} commit${a === 1 ? '' : 's'} onto ${b} upstream commit${b === 1 ? '' : 's'} (push on next click)`;
		}
		if (a > 0) {
			return `Push ${a} commit${a === 1 ? '' : 's'} to upstream`;
		}
		if (b > 0) {
			return `Pull ${b} commit${b === 1 ? '' : 's'} from upstream`;
		}
		if (branch.hasUpstream && !branch.upstreamTracked) {
			// Fork-PR upstream — we don't have a remote-tracking
			// ref to count against, so the button is "push any
			// local commits back to the fork" without a count.
			return 'Push commits to upstream fork';
		}
		return '';
	});

	const upstreamLabel = $derived.by(() => {
		if (branch.name === null) {
			return 'Detached HEAD: switch to a branch to publish';
		}
		if (needsPublish) {
			return 'Not published';
		}
		if (!branch.upstreamTracked) {
			return 'Upstream not tracked locally';
		}
		const counts = [
			branch.ahead > 0 ? `${branch.ahead} to push` : '',
			branch.behind > 0 ? `${branch.behind} to pull` : '',
		].filter((part) => part !== '');
		return counts.join(' · ') || 'Up to date';
	});

	const commitEntry = $derived.by(() => {
		if (mergeMode) {
			return 'Commit merge…';
		}
		if (composer.mode === 'amend') {
			return 'Amend last commit…';
		}
		if (!selectable || selected.length === 0) {
			return 'Commit…';
		}
		return `Commit ${selected.length} ${selected.length === 1 ? 'file' : 'files'}…`;
	});

	/** The branch menu keeps every branch action reachable at any height. */
	function branchItems(): ContextMenuItem[] {
		const items: ContextMenuItem[] = [];
		const add = (group: string, label: string, onSelect: () => void, disabled = busy) =>
			items.push({ id: label, group, label, onSelect, disabled });
		add('switch', 'Switch branch…', () => workspace.openBranchSwitcher(), false);
		if (canSwitchToDefault) {
			add('switch', `Switch to ${defaultBranchShortName}`, () => void switchToDefault());
		}
		if (canSwitchToPrevious) {
			add('switch', `Switch back to ${branch.previousBranch}`, () => void switchToPrevious());
		}
		if (prUrl !== null) {
			add('remote', prIsExisting ? 'View pull request on GitHub' : 'Open pull request on GitHub', openPr, false);
		}
		add('remote', 'Fetch origin', () => void fetchOrigin());
		if (!mergeMode && needsPublish) {
			add('remote', 'Publish branch', () => void publish());
		}
		if (!mergeMode && canSync) {
			add('remote', 'Sync changes', () => void sync());
		}
		if (!mergeMode && canMergeDefault) {
			add('remote', `Update from ${defaultBranchShortName}`, () => void updateFromDefault());
		}
		if (changeCount > 0) {
			items.push({
				id: 'revert-all',
				group: 'danger',
				kind: 'danger',
				label: 'Revert all changes…',
				disabled: busy,
				onSelect: () => void revertAll(),
			});
		}
		return items;
	}

	type Menu = { items: ContextMenuItem[]; anchorRect: DOMRect | { left: number; top: number; width: 0; height: 0 } };
	let menu = $state.raw<Menu | null>(null);

	function openBranchMenu(event: MouseEvent & { currentTarget: HTMLButtonElement }) {
		menu = { items: branchItems(), anchorRect: event.currentTarget.getBoundingClientRect() };
	}

	function openFileMenu(event: MouseEvent, path: string) {
		event.preventDefault();
		menu = {
			anchorRect: { left: event.clientX, top: event.clientY, width: 0, height: 0 },
			items: [
				{ id: 'open', label: 'Open source', onSelect: () => openSource(path) },
				{
					id: 'revert',
					label: 'Revert changes…',
					kind: 'danger',
					disabled: busy,
					onSelect: () => void workspace.discardPaths([path]),
				},
			],
		};
	}

	// Merge-in-progress prefill: seed an empty message with git's own
	// `.git/MERGE_MSG`, and take it back if the merge ends untouched.
	$effect(() => {
		const state = workspace.gitMergeState;
		if (!state.inProgress) {
			if (composer.mergePrefill && composer.summary === composer.mergePrefill) {
				composer.summary = '';
			}
			composer.mergePrefill = '';
			return;
		}
		const message = state.defaultMessage;
		if (composer.summary.length > 0 || message === null || message.trim().length === 0) {
			return;
		}
		composer.summary = message;
		composer.mergePrefill = message;
	});

	// Post-flush marker for folder-swap profiling: fires after the
	// SCM panel has reconciled. See the matching mark in CoderPanel
	// for the wider strategy.
	$effect(() => {
		void workspace.activeFolderPath;
		void workspace.gitStatusEntries;
		void workspace.scmFilterOn;
		performance.mark('moon:scmPanel.update');
	});
</script>

<section class="scm" aria-label="Source control">
	{#if branchLabel !== null}
		<div class="where">
			<div class="branch-row">
				<button
					type="button"
					class="branch"
					title={branch.name === null
						? 'Detached HEAD — click to switch'
						: `Branch: ${branch.name} — click to switch (Ctrl+Shift+B)`}
					onclick={() => workspace.openBranchSwitcher()}
				>
					<BranchIcon size={16} />
					<span class="truncate mono">{branchLabel}</span>
				</button>
				<button
					type="button"
					class="quiet square"
					aria-label="Branch actions"
					title="Branch actions"
					aria-haspopup="menu"
					onpointerdown={(event) => event.stopPropagation()}
					onclick={openBranchMenu}>⋯</button
				>
			</div>
			<p class="truncate" title={workspace.activeFolderPath}>{checkout}</p>
			<p class="truncate">{upstreamLabel}</p>
		</div>
	{/if}
	{#if mergeMode}
		<div class="merge-banner" role="status">
			<strong>Merge in progress · {unmergedCount} unresolved</strong>
			<span class="truncate mono" title={mergeRefLabel}>{mergeRefLabel}</span>
		</div>
	{/if}
	<div class="switcher">
		<button
			type="button"
			aria-pressed={!historyOpen}
			onclick={() => {
				historyOpen = false;
				filter = '';
			}}>Changes</button
		>
		<button
			type="button"
			aria-pressed={historyOpen}
			onclick={() => {
				historyOpen = true;
				filter = '';
			}}>History</button
		>
		<button
			type="button"
			class="square fetch"
			title="Fetch origin"
			aria-label="Fetch origin"
			disabled={busy}
			onclick={fetchOrigin}><span class:rotating={composer.running === 'fetch'}><RefreshIcon size={16} /></span></button
		>
	</div>
	{#if !historyOpen}
		{#if compareToggleApplicable || workspace.compareBaseline === 'default'}
			<select
				aria-label="Compare the working tree against"
				value={workspace.compareBaseline}
				onchange={(event) => workspace.setCompareBaseline(event.currentTarget.value === 'default' ? 'default' : 'head')}
			>
				<option value="head">Working tree · HEAD</option>
				<option value="default">Branch changes · vs {compareLabel ?? 'default'}</option>
			</select>
		{/if}
		<button
			type="button"
			class="secondary"
			disabled={changeCount === 0}
			aria-pressed={workspace.activePath !== null && isReviewPath(workspace.activePath)}
			onclick={() => void workspace.toggleReviewTab()}>Review changes</button
		>
	{/if}
	<input
		type="text"
		bind:value={filter}
		placeholder={historyOpen ? 'Filter commits' : 'Filter files'}
		aria-label={historyOpen ? 'Filter commits' : 'Filter files'}
	/>
	{#if !historyOpen && paths.length > 0}
		{#if selectable}
			<label class="total">
				<input
					type="checkbox"
					checked={allSelected}
					indeterminate={!allSelected && selected.length > 0}
					disabled={busy}
					onchange={(event) => selection.set(paths, event.currentTarget.checked)}
				/>
				{selected.length} of {paths.length} included
			</label>
		{:else}
			<p class="total">{paths.length} changed {paths.length === 1 ? 'file' : 'files'}</p>
		{/if}
	{/if}
	<div class="changes-list">
		{#if historyOpen}
			{#each commits as c (c.sha)}
				<button type="button" class="entry" title={c.subject} onclick={() => workspace.openCommitTab(c.sha, c.subject)}>
					<span class="names">
						<span class="truncate">{c.subject}</span>
						<span class="truncate muted">{c.shortSha} · {c.author} · {c.dateRelative}</span>
					</span>
				</button>
			{:else}
				<p class="nothing">No matching commits</p>
			{/each}
		{:else}
			{#each visible as entry (entry.path)}
				{@const path = entry.path}
				{@const state = selection.get(path)}
				<div class="change" class:current={workspace.activePath === path}>
					{#if selectable}
						<input
							type="checkbox"
							aria-label="Include {path}"
							checked={state === undefined}
							indeterminate={!!state}
							disabled={busy}
							onchange={(event) => selection.set([path], event.currentTarget.checked)}
						/>
					{/if}
					<button
						type="button"
						class="entry"
						title={path}
						onclick={() => review(entry)}
						oncontextmenu={(event) => openFileMenu(event, path)}
					>
						<span class="names">
							<span class="truncate">{path.split('/').at(-1)}</span>
							{#if path.includes('/')}
								<span class="truncate muted">{path.slice(0, path.lastIndexOf('/') + 1)}</span>
							{/if}
						</span>
						<strong
							class="letter"
							class:added={entry.status === 'untracked' || entry.status === 'added'}
							class:deleted={entry.status === 'deleted' || entry.status === 'conflicted'}
							title={entry.status}>{entry.status === 'untracked' ? 'A' : entry.status.charAt(0).toUpperCase()}</strong
						>
					</button>
				</div>
			{:else}
				{#if paths.length > 0}
					<p class="nothing">No matching files</p>
				{:else}
					<div class="nothing">
						<p>No changes to commit</p>
						{#if !mergeMode && selectable}
							<button type="button" class="secondary" disabled={busy} onclick={amendLastCommit}>
								Edit the last commit
							</button>
						{/if}
					</div>
				{/if}
			{/each}
		{/if}
	</div>
	<div class="footer">
		{#if canUndo}
			<button type="button" class="secondary" disabled={busy} onclick={undoCommit}>
				Undo commit {selection.lastCommit?.sha} (keeps files)
			</button>
		{/if}
		{#if !historyOpen && (paths.length > 0 || mergeMode || composer.mode === 'amend')}
			<button type="button" class="primary" onclick={() => workspace.openCommitComposer()}>{commitEntry}</button>
		{/if}
		{#if mergeMode}
			<button type="button" class="secondary danger" disabled={busy} onclick={abortMerge}>
				{composer.running === 'abort' ? 'Aborting…' : 'Abort merge…'}
			</button>
		{:else if needsPublish}
			<button
				type="button"
				class="secondary"
				title={`Push the local branch and set its upstream (git push -u origin ${branch.name ?? 'HEAD'})`}
				disabled={busy}
				onclick={publish}>{composer.running === 'sync' ? 'Publishing…' : 'Publish branch ↑'}</button
			>
		{:else if canSync}
			<button type="button" class="secondary" title={syncTitle} disabled={busy} onclick={sync}>
				{composer.running === 'sync' ? 'Syncing…' : 'Sync changes'}
				{#if branch.behind > 0}<span>{branch.behind}↓</span>{/if}
				{#if branch.ahead > 0}<span>{branch.ahead}↑</span>{/if}
			</button>
		{:else if branch.name !== null}
			<p class="muted up-to-date">Up to date</p>
		{/if}
		{#if !mergeMode && canMergeDefault && defaultBranchShortName !== null}
			<button
				type="button"
				class="secondary"
				title={`Merge ${branch.defaultBranchRemoteRef} into the current branch`}
				disabled={busy}
				onclick={updateFromDefault}
			>
				{composer.running === 'merge'
					? `Merging ${defaultBranchShortName}…`
					: `Update from ${defaultBranchShortName} · ${branch.defaultBranchBehind}`}
			</button>
		{/if}
	</div>
</section>

{#if menu !== null}
	<ContextMenu items={menu.items} anchorRect={menu.anchorRect} onClose={() => (menu = null)} />
{/if}

<style>
	.scm {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		height: 100%;
		box-sizing: border-box;
		padding: var(--m-space-1) var(--m-space-3) var(--m-space-2);
		font-size: 13px;
		line-height: 20px;
	}
	p {
		margin: 0;
	}
	.truncate {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mono {
		font-family: var(--m-font-mono, monospace);
	}
	.muted,
	.where p,
	.total,
	.nothing {
		color: var(--m-fg-muted);
	}
	button,
	select,
	input[type='text'] {
		box-sizing: border-box;
		flex: none;
		min-height: 32px;
		border: 1px solid transparent;
		border-radius: var(--m-radius-sm);
		font: inherit;
		color: var(--m-fg);
	}
	button {
		background: transparent;
		cursor: pointer;
	}
	button:hover:not(:disabled) {
		background: var(--m-bg-3);
	}
	button:disabled {
		opacity: 0.45;
		cursor: default;
	}
	select,
	input[type='text'] {
		width: 100%;
		padding: 0 var(--m-space-2);
		border-color: var(--m-border-strong);
		background: var(--m-bg-2);
	}
	.secondary {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: var(--m-space-2);
		padding: 0 var(--m-space-2);
		border-color: var(--m-border-strong);
	}
	.secondary[aria-pressed='true'] {
		background: var(--m-bg-3);
	}
	.secondary.danger {
		color: var(--m-danger);
	}
	.primary,
	.primary:hover:not(:disabled) {
		background: var(--m-accent);
		color: var(--m-bg);
		font-weight: 550;
	}
	.square {
		width: 32px;
		padding: 0;
		display: inline-flex;
		align-items: center;
		justify-content: center;
	}
	.branch-row,
	.switcher {
		display: flex;
		align-items: center;
		gap: var(--m-space-1);
	}
	.branch {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--m-space-2);
		min-width: 0;
		padding: 0 var(--m-space-1);
		text-align: left;
	}
	.merge-banner {
		display: flex;
		flex-direction: column;
		padding: var(--m-space-2);
		border: 1px solid var(--m-warning);
		border-radius: var(--m-radius-sm);
		color: var(--m-warning);
	}
	.switcher button {
		min-height: 36px;
		padding: 0 var(--m-space-3);
		color: var(--m-fg-muted);
	}
	.switcher button[aria-pressed='true'] {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.switcher .fetch {
		margin-left: auto;
	}
	.total {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-height: 28px;
		padding: 0 var(--m-space-1);
	}
	.changes-list {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 64px;
		overflow-y: auto;
		scrollbar-width: thin;
	}
	.change {
		display: flex;
		flex: none;
		align-items: center;
		gap: var(--m-space-2);
		padding: 0 var(--m-space-1);
		border-radius: var(--m-radius-sm);
	}
	.change:hover,
	.change.current {
		background: var(--m-bg-2);
	}
	.entry {
		display: flex;
		flex: 1 0 auto;
		align-items: center;
		justify-content: space-between;
		gap: var(--m-space-2);
		min-width: 0;
		min-height: 36px;
		padding: var(--m-space-1);
		text-align: left;
	}
	.change .entry {
		flex: 1;
	}
	.names {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 22px;
	}
	.letter {
		color: var(--m-git-modified);
		font-weight: 600;
	}
	.letter.added {
		color: var(--m-git-added);
	}
	.letter.deleted {
		color: var(--m-git-deleted);
	}
	input[type='checkbox'] {
		flex: none;
		width: 16px;
		height: 16px;
		margin: 0;
		accent-color: var(--m-accent);
		cursor: pointer;
	}
	.nothing {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--m-space-2);
		padding: var(--m-space-4) var(--m-space-2);
		text-align: center;
	}
	.footer {
		display: flex;
		flex: none;
		flex-direction: column;
		gap: var(--m-space-1);
		max-height: 45%;
		overflow-y: auto;
	}
	.up-to-date {
		text-align: center;
	}
	.rotating {
		display: inline-flex;
		animation: spin 900ms linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.rotating {
			animation: none;
		}
	}
	:is(button, select, input):focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: -2px;
	}
</style>
