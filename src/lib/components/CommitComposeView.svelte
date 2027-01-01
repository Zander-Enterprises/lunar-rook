<!-- Where the next commit is written; the Git panel picks its files. -->
<script lang="ts">
	import { textInputUndo } from '../actions/textInputUndo';
	import { coder } from '../coder.svelte';
	import { blockerFor, commit, publish, setMode, suggestBranchName, suggestMessage, sync } from '../commitActions';
	import type { CommitMode } from '../commitComposer.svelte';
	import type { SplitSide } from '../protocol';
	import { workspace } from '../state.svelte';
	import { COMPOSE_PATH } from '../util/composePath';

	let { side }: { side: SplitSide } = $props();

	const MODES: { id: CommitMode; label: string }[] = [
		{ id: 'normal', label: 'Normal commit' },
		{ id: 'amend', label: 'Amend last commit' },
		{ id: 'new-branch', label: 'Commit on new branch' },
	];

	const composer = $derived(workspace.commitComposer);
	const branch = $derived(workspace.gitBranch);
	const mergeMode = $derived(workspace.gitMergeState.inProgress);
	const selection = $derived(workspace.gitSelection);
	const paths = $derived(workspace.scmFilterPaths);
	const selected = $derived(paths.filter((path) => selection.get(path) !== null));
	const isComparingElsewhere = $derived(!mergeMode && !workspace.canSelectChanges);
	const blocker = $derived(blockerFor(composer));
	const isBusy = $derived(composer.running !== null);
	const needsPublish = $derived(branch.name !== null && (!branch.hasUpstream || branch.upstreamForeign));

	const target = $derived(branch.name ?? (branch.headShortSha ? `detached at ${branch.headShortSha}` : 'no branch'));
	const commitLabel = $derived.by(() => {
		if (mergeMode) {
			return 'Commit merge';
		}
		if (composer.mode === 'new-branch') {
			return 'Commit to new branch';
		}
		if (composer.mode === 'amend') {
			return 'Amend';
		}
		const files = `${selected.length} ${selected.length === 1 ? 'file' : 'files'}`;
		return `Commit ${files}${branch.name ? ` to ${branch.name}` : ''}`;
	});

	// A new draft retires the last commit's confirmation.
	function onDraftInput(): void {
		composer.isCommitted = false;
		composer.error = null;
	}

	function onKeydown(event: KeyboardEvent): void {
		if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !event.isComposing) {
			event.preventDefault();
			void commit();
		}
	}
</script>

<div class="compose">
	<div class="column">
		<h2>Commit changes</h2>
		<p class="target">
			<span>{workspace.activeFolderPath?.split('/').at(-1) ?? ''}</span>
			<strong>{target}</strong>
		</p>

		{#if composer.isCommitted}
			<div class="done" role="status">
				<span>Committed. Nothing was pushed.</span>
				{#if needsPublish}
					<button type="button" disabled={isBusy} onclick={publish}>Publish branch</button>
				{:else if branch.ahead > 0 || branch.behind > 0 || !branch.upstreamTracked}
					<button type="button" disabled={isBusy} onclick={sync}>Sync changes</button>
				{/if}
			</div>
		{/if}

		<p class="files">
			{#if mergeMode}
				Merging {workspace.gitMergeState.mergingRef ?? 'another branch'}
			{:else}
				{selected.length} of {paths.length} files included
			{/if}
			<button type="button" disabled={paths.length === 0} onclick={() => workspace.openReviewTab(side)}>
				{mergeMode ? 'Review changes' : 'Review selected'}
			</button>
		</p>

		<label>
			<span>{mergeMode ? 'Merge commit message' : 'Summary'}</span>
			<textarea
				bind:value={composer.summary}
				use:textInputUndo
				rows="3"
				placeholder={composer.mode === 'amend' ? 'Leave empty to keep the old message' : ''}
				aria-label="Commit message"
				disabled={isBusy}
				oninput={onDraftInput}
				onkeydown={onKeydown}
			></textarea>
		</label>

		{#if !mergeMode && composer.mode !== 'amend'}
			<details open={composer.description !== ''}>
				<summary>Add description</summary>
				<textarea
					bind:value={composer.description}
					use:textInputUndo
					rows="6"
					aria-label="Commit description"
					disabled={isBusy}
					oninput={onDraftInput}
					onkeydown={onKeydown}
				></textarea>
			</details>
		{/if}

		{#if coder.signedIn}
			<button
				type="button"
				class="start"
				disabled={isBusy || composer.suggestingMessage}
				onclick={() => void suggestMessage({ isAsked: true })}
			>
				{composer.suggestingMessage ? 'Suggesting…' : 'Suggest message'}
			</button>
		{/if}

		{#if !mergeMode}
			<fieldset disabled={isBusy}>
				<legend>Mode</legend>
				{#each MODES as mode (mode.id)}
					<label class="mode">
						<input
							type="radio"
							name="commit-mode-{side}"
							checked={composer.mode === mode.id}
							onchange={() => void setMode(mode.id)}
						/>
						{mode.label}
					</label>
				{/each}
			</fieldset>
			{#if composer.mode === 'amend' && composer.amendTarget}
				<p class="hint">Rewrites commit {composer.amendTarget.sha.slice(0, 7)}.</p>
			{/if}
			{#if composer.mode === 'new-branch'}
				<div class="branch-name">
					<input
						type="text"
						bind:value={composer.branchName}
						use:textInputUndo
						placeholder="new-branch-name"
						aria-label="New branch name"
						spellcheck="false"
						autocomplete="off"
						autocapitalize="off"
						disabled={isBusy}
						onkeydown={onKeydown}
					/>
					{#if coder.signedIn}
						<button
							type="button"
							disabled={isBusy || composer.suggestingBranch}
							onclick={() => void suggestBranchName({ isAsked: true })}
						>
							{composer.suggestingBranch ? 'Suggesting…' : 'Suggest branch name'}
						</button>
					{/if}
				</div>
			{/if}
		{/if}

		{#if composer.error}
			<p class="error" role="alert">{composer.error}</p>
		{/if}

		<div class="actions">
			{#if isComparingElsewhere}
				<button type="button" class="primary" onclick={() => workspace.setCompareBaseline('head')}>
					Compare with HEAD to commit
				</button>
			{:else}
				<button type="button" class="primary" disabled={blocker !== null} onclick={() => void commit()}>
					{composer.running === 'commit' ? 'Committing…' : commitLabel}
				</button>
			{/if}
			<button type="button" onclick={() => void workspace.closeFile(COMPOSE_PATH, side)}>Cancel</button>
		</div>
		{#if blocker !== null && !isComparingElsewhere}
			<p class="hint" role="status">{blocker}</p>
		{/if}
	</div>
</div>

<style>
	.compose {
		/* The pane is a flex row, and a size container has no width of its own. */
		flex: 1;
		min-width: 0;
		height: 100%;
		overflow: auto;
		background: var(--m-bg);
		container-type: inline-size;
		font-size: 13px;
	}
	.column {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-3);
		max-width: 720px;
		padding: 24px;
	}
	@container (max-width: 480px) {
		.column {
			padding: 16px;
		}
	}
	h2 {
		margin: 0;
		font-size: 18px;
		font-weight: 600;
		line-height: 26px;
	}
	p {
		margin: 0;
	}
	.target {
		display: flex;
		flex-wrap: wrap;
		gap: var(--m-space-2);
		color: var(--m-fg-muted);
		overflow-wrap: anywhere;
	}
	.target strong {
		color: var(--m-fg);
		font-weight: 600;
	}
	.files,
	.done,
	.actions,
	.branch-name,
	fieldset {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--m-space-2);
	}
	.done {
		color: var(--m-success);
	}
	label:not(.mode),
	details {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
	}
	summary {
		cursor: pointer;
		line-height: 32px;
	}
	details textarea {
		box-sizing: border-box;
		width: 100%;
	}
	textarea,
	input[type='text'] {
		padding: 8px 12px;
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-sm);
		background: var(--m-bg-2);
		color: var(--m-fg);
		font: inherit;
		line-height: 20px;
	}
	textarea {
		min-height: 64px;
		resize: vertical;
	}
	input[type='text'] {
		flex: 1 1 200px;
		height: 32px;
		box-sizing: border-box;
	}
	fieldset {
		margin: 0;
		padding: 0;
		border: 0;
		column-gap: var(--m-space-4);
	}
	.mode {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-height: 28px;
	}
	input[type='radio'] {
		accent-color: var(--m-accent);
	}
	button {
		height: 32px;
		padding: 0 var(--m-space-3);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-sm);
		background: transparent;
		color: var(--m-fg);
		font: inherit;
		cursor: pointer;
	}
	button:hover:not(:disabled) {
		background: var(--m-bg-3);
	}
	button:disabled {
		opacity: 0.45;
		cursor: default;
	}
	button.primary,
	button.primary:hover:not(:disabled) {
		border-color: var(--m-accent);
		background: var(--m-accent);
		color: var(--m-bg);
		font-weight: 550;
	}
	.start {
		align-self: flex-start;
	}
	:is(button, textarea, input, summary):focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
	.hint {
		color: var(--m-fg-muted);
	}
	.error {
		color: var(--m-danger);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
