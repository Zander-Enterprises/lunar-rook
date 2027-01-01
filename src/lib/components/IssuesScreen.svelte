<script lang="ts" module>
	import { NO_FILTERS } from '../issues';
	import type { IssueList } from '../protocol';

	// Kept while the window is open, so that coming back shows the same board.
	let list = $state.raw<IssueList | null>(null);
	let filters = $state({ ...NO_FILTERS });
</script>

<script lang="ts">
	// The Issues screen: the issues of the workspace's repositories, on a board
	// (ADR 0193).
	import { onMount } from 'svelte';
	import { ipc } from '../ipc';
	import { choices, COLUMNS, isFiltered, keyOf, matches, NONE } from '../issues';
	import { formatError, type IssueColumn } from '../protocol';
	import IssueCard from './IssueCard.svelte';
	import RefreshIcon from './icons/RefreshIcon.svelte';

	let loading = $state(false);
	let loadError = $state('');
	let now = $state(Date.now());

	const issues = $derived(list?.issues ?? []);
	const filtered = $derived(isFiltered(filters));
	const visible = $derived(issues.filter((issue) => matches(issue, filters)));
	const repos = $derived(list === null ? [] : list.repos.map((repo) => repo.repo));
	const labels = $derived(list === null ? [] : choices(list, (issue) => issue.labels.map((label) => label.name)));
	const milestones = $derived(
		list === null ? [] : choices(list, (issue) => (issue.milestone === null ? [] : [issue.milestone])),
	);
	const cardsIn = (column: IssueColumn) => visible.filter((issue) => issue.column === column);

	async function load() {
		loading = true;
		try {
			list = await ipc.issues.list();
			loadError = '';
		} catch (err) {
			loadError = formatError(err);
		}
		loading = false;
		now = Date.now();
	}

	onMount(() => void load());
</script>

{#snippet picker(label: string, key: 'repo' | 'label' | 'milestone', names: string[], none?: string)}
	<select class="field" class:on={filters[key] !== ''} aria-label={label} bind:value={filters[key]}>
		<option value="">{label}: any</option>
		{#if none !== undefined}
			<option value={NONE}>{none}</option>
		{/if}
		{#each names as name (name)}
			<option value={name}>{name}</option>
		{/each}
	</select>
{/snippet}

<main class="screen">
	<header>
		<h1>Issues</h1>
		<input
			class="field search"
			type="search"
			placeholder="Search title or number"
			aria-label="Search issues"
			bind:value={filters.text}
		/>
		{#if repos.length > 1}
			{@render picker('Repository', 'repo', repos)}
		{/if}
		{@render picker('Label', 'label', labels)}
		{#if milestones.length > 0}
			{@render picker('Milestone', 'milestone', milestones, 'No milestone')}
		{/if}
		{#if filtered}
			<button type="button" class="quiet" onclick={() => (filters = { ...NO_FILTERS })}>Clear</button>
		{/if}
		<span class="spacer"></span>
		<button
			type="button"
			class="quiet"
			title="Read the issues again"
			aria-label="Read the issues again"
			disabled={loading}
			onclick={() => void load()}
		>
			<RefreshIcon size={15} />
		</button>
	</header>

	<p class="notice" role="status">
		{list === null && loading ? 'Reading the issues…' : 'Cards can’t be moved here yet.'}
	</p>
	{#if loadError !== ''}
		<p class="notice failed" role="alert">Could not read the issues: {loadError}</p>
	{/if}
	{#each list?.repos.filter((repo) => repo.error !== null) ?? [] as repo (repo.repo)}
		<p class="notice failed" role="alert">Could not read {repo.repo}: {repo.error}</p>
	{/each}

	<div class="board">
		{#each COLUMNS as column (column.id)}
			{@const cards = cardsIn(column.id)}
			<section aria-label={column.title}>
				<h2>{column.title} <span class="count">{cards.length}</span></h2>
				<ul>
					{#each cards as issue (keyOf(issue))}
						<li><IssueCard {issue} {now} /></li>
					{:else}
						{#if list !== null}
							<li class="empty">{filtered ? 'No issue here matches the filters.' : column.empty}</li>
						{/if}
					{/each}
				</ul>
			</section>
		{/each}
	</div>
</main>

<style>
	/* Over the other screens, like Notes. */
	.screen {
		position: fixed;
		inset: var(--m-nav-height) 0 24px;
		z-index: 20;
		display: flex;
		flex-direction: column;
		background: var(--m-bg);
		font-size: var(--m-text-md);
	}
	header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--m-space-2);
		padding: var(--m-space-3) var(--m-space-4);
		border-bottom: 1px solid var(--m-border);
	}
	h1 {
		margin: 0 var(--m-space-2) 0 0;
		font-size: var(--m-text-lg);
		font-weight: 600;
	}
	.field {
		height: 32px;
		max-width: 170px;
		padding: 0 var(--m-space-2);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-sm);
		background: var(--m-bg-1);
		color: var(--m-fg-muted);
		font: inherit;
	}
	.field.on,
	.search {
		color: var(--m-fg);
	}
	.field.on {
		border-color: var(--m-border-strong);
	}
	.search {
		width: 200px;
		max-width: none;
	}
	.quiet {
		display: inline-flex;
		align-items: center;
		height: 32px;
		padding: 0 var(--m-space-2);
		border: 0;
		border-radius: var(--m-radius-sm);
		background: none;
		color: var(--m-fg-muted);
		font: inherit;
		cursor: pointer;
	}
	.quiet:hover {
		background: var(--m-wash-hover);
		color: var(--m-fg);
	}
	.spacer {
		flex: 1;
	}
	.notice {
		margin: 0;
		padding: var(--m-space-2) var(--m-space-4) 0;
		color: var(--m-fg-muted);
	}
	.failed {
		color: var(--m-danger);
	}
	.board {
		display: grid;
		flex: 1;
		grid-auto-columns: minmax(240px, 1fr);
		grid-auto-flow: column;
		grid-template-rows: minmax(0, 1fr);
		gap: var(--m-space-3);
		min-height: 0;
		padding: var(--m-space-3) var(--m-space-4);
		overflow-x: auto;
	}
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: var(--m-radius-lg);
		background: var(--m-bg-1);
	}
	h2 {
		margin: 0;
		padding: var(--m-space-3) var(--m-space-3) var(--m-space-2);
		font-size: var(--m-text-md);
		font-weight: 600;
	}
	.count {
		color: var(--m-fg-muted);
		font-weight: 400;
		font-variant-numeric: tabular-nums;
	}
	ul {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--m-space-2);
		min-height: 0;
		margin: 0;
		padding: 2px var(--m-space-2) var(--m-space-3);
		overflow-y: auto;
		list-style: none;
	}
	.empty {
		padding: var(--m-space-2);
		color: var(--m-fg-muted);
		line-height: 1.45;
	}
</style>
