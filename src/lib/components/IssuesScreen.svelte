<script lang="ts" module>
	import { NO_FILTERS } from '../issues';

	// Kept while the window is open, as the board is.
	let filters = $state({ ...NO_FILTERS });
	/** What is shown beside the board: an issue's key, a new issue, or Rook. */
	let beside = $state<{ kind: 'issue'; key: string } | { kind: 'new' } | { kind: 'rook' } | null>(null);
</script>

<script lang="ts">
	// The Issues screen: a board where the owner chooses and orders the work, and
	// chats carry it out (ADR 0193, 0197, 0198).
	import { onMount, tick } from 'svelte';
	import { coder } from '../coder.svelte';
	import { issueBoard } from '../issueBoard.svelte';
	import { choices, COLUMNS, isFiltered, keyOf, matches, NONE, startsChat } from '../issues';
	import type { IssueColumn, IssueRow, IssueSpot, IssueMade } from '../protocol';
	import { screen } from '../screen.svelte';
	import { workspace } from '../state.svelte';
	import CanopyChat from './CanopyChat.svelte';
	import IssueCard, { type Arrow } from './IssueCard.svelte';
	import IssueForm from './IssueForm.svelte';
	import IssuePanel from './IssuePanel.svelte';
	import PlusIcon from './icons/PlusIcon.svelte';
	import RefreshIcon from './icons/RefreshIcon.svelte';
	import SparklesIcon from './icons/SparklesIcon.svelte';

	let board: HTMLDivElement | undefined = $state();
	let dragged = $state<string | null>(null);
	let target = $state<{ column: IssueColumn; spot: IssueSpot } | null>(null);
	let announcement = $state('');

	const list = $derived(issueBoard.list);
	const starts = $derived(list?.starts ?? { isOn: false, limit: 2, rests: null });
	const filtered = $derived(isFiltered(filters));
	const visible = $derived(issueBoard.issues.filter((issue) => matches(issue, filters)));
	const todo = $derived(issueBoard.issues.filter((issue) => issue.column === 'todo').map(keyOf));
	const repos = $derived(list?.repos ?? []);
	const failed = $derived(repos.filter((repo) => repo.error !== null));
	/** Repositories an issue can be made in. */
	const open = $derived(repos.filter((repo) => repo.error === null));
	const labels = $derived(list === null ? [] : choices(list, (issue) => issue.labels.map((label) => label.name)));
	const milestones = $derived(
		list === null ? [] : choices(list, (issue) => (issue.milestone === null ? [] : [issue.milestone])),
	);
	const shown = $derived(beside?.kind === 'issue' ? issueBoard.find(beside.key) : undefined);
	const cardsIn = (column: IssueColumn) => visible.filter((issue) => issue.column === column);
	const hasIssuesOf = (repo: string) => list?.issues.some((issue) => issue.repo === repo) === true;

	onMount(() => issueBoard.attach());

	/** The repository a new issue begins with: the one that is filtered by, or
	 * of the folder the owner is in. */
	const firstRepo = $derived(
		(
			open.find((repo) => repo.id === filters.repo) ??
			open.find((repo) => workspace.activeFolderPath?.startsWith(repo.folderPath) === true) ??
			open[0]
		)?.id ?? '',
	);

	async function move(issue: IssueRow, column: IssueColumn, spot: IssueSpot = { kind: 'last' }) {
		const key = keyOf(issue);
		const title = COLUMNS.find((entry) => entry.id === column)?.title ?? column;
		const starting = startsChat(issue, column);
		announcement = starting ? `${issue.title}: starting a chat` : `${issue.title}: to ${title}`;
		await (starting ? issueBoard.start(key) : issueBoard.move(key, column, spot));
		const problem = issueBoard.problems.get(key);
		if (problem !== undefined) {
			announcement = `${issue.title}: ${problem}`;
		}
	}

	async function openChat(issue: IssueRow) {
		if (issue.chat !== null) {
			screen.show('chat');
			await coder.openSessionInFolder(issue.chat.folderPath, issue.chat.session);
		}
	}

	function onMade(issue: IssueMade) {
		beside = { kind: 'issue', key: keyOf(issue) };
		if (issue.problem !== null) {
			issueBoard.problems.set(keyOf(issue), issue.problem);
		}
		void issueBoard.refresh(true);
	}

	/** Alt with left or right changes the column. Up and down change the place
	 * in Todo, the only column with an order of its own. */
	async function moveByKey(issue: IssueRow, arrow: Arrow) {
		const key = keyOf(issue);
		if (arrow === 'ArrowLeft' || arrow === 'ArrowRight') {
			const column = COLUMNS.findIndex((entry) => entry.id === issue.column);
			const next = COLUMNS[column + (arrow === 'ArrowLeft' ? -1 : 1)];
			if (next !== undefined) {
				await keepFocus(key, move(issue, next.id));
			}
			return;
		}
		const cards = cardsIn('todo').map(keyOf);
		const other = cards[cards.indexOf(key) + (arrow === 'ArrowUp' ? -1 : 1)];
		if (issue.column === 'todo' && other !== undefined) {
			await keepFocus(key, move(issue, 'todo', { kind: arrow === 'ArrowUp' ? 'before' : 'after', key: other }));
		}
	}

	/** The card is drawn anew in another column: when it goes, and again when it
	 * comes back. */
	async function keepFocus(key: string, moved: Promise<void>) {
		const focus = async () => {
			await tick();
			if (document.activeElement === null || document.activeElement === document.body) {
				board?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"] .title`)?.focus();
			}
		};
		await focus();
		await moved;
		await focus();
	}

	function onDragStart(event: DragEvent, key: string) {
		event.dataTransfer?.setData('text/plain', key);
		dragged = key;
	}

	/** In Todo, a card goes above the first one whose middle is below the
	 * pointer, or after the last. */
	function spotAt(column: HTMLElement, y: number): IssueSpot {
		const cards = [...column.querySelectorAll<HTMLElement>('[data-key]')].filter(
			(card) => card.dataset['key'] !== dragged,
		);
		const below = cards.find((card) => {
			const box = card.getBoundingClientRect();
			return y < box.top + box.height / 2;
		});
		const key = (below ?? cards.at(-1))?.dataset['key'];
		return key === undefined ? { kind: 'last' } : { kind: below === undefined ? 'after' : 'before', key };
	}

	function onDragOver(event: DragEvent & { currentTarget: HTMLElement }, column: IssueColumn) {
		if (dragged === null) {
			return;
		}
		event.preventDefault();
		target = { column, spot: column === 'todo' ? spotAt(event.currentTarget, event.clientY) : { kind: 'last' } };
	}

	function onDrop(event: DragEvent) {
		event.preventDefault();
		const issue = dragged === null ? undefined : issueBoard.find(dragged);
		if (issue !== undefined && target !== null && (issue.column !== target.column || target.column === 'todo')) {
			void move(issue, target.column, target.spot);
		}
		endDrag();
	}

	function endDrag() {
		dragged = null;
		target = null;
	}

	const isSpot = (kind: 'before' | 'after', key: string) =>
		target?.spot.kind === kind && 'key' in target.spot && target.spot.key === key;
</script>

{#snippet picker(label: string, key: 'label' | 'milestone', names: string[], none?: string)}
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

<main class="screen" class:split={beside !== null}>
	<div class="work">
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
				<select class="field" class:on={filters.repo !== ''} aria-label="Repository" bind:value={filters.repo}>
					<option value="">Repository: any</option>
					{#each repos as repo (repo.id)}
						<option value={repo.id}>{repo.name}</option>
					{/each}
				</select>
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
				disabled={issueBoard.loading && list === null}
				onclick={() => void issueBoard.refresh(true)}
			>
				<RefreshIcon size={15} />
			</button>
			<label class="auto" title="Rook takes the first of Todo whenever there is room">
				<input
					type="checkbox"
					checked={starts.isOn}
					disabled={list === null}
					onchange={(event) => void issueBoard.setStarts(event.currentTarget.checked, starts.limit)}
				/>
				Start Todo by itself,
			</label>
			<label class="auto">
				<select
					class="field"
					value={starts.limit}
					disabled={list === null}
					onchange={(event) => void issueBoard.setStarts(starts.isOn, Number(event.currentTarget.value))}
				>
					{#each [1, 2, 3, 4, 5, 6, 7, 8] as count (count)}
						<option value={count}>{count}</option>
					{/each}
				</select>
				at a time
			</label>
			<button
				type="button"
				class="button"
				aria-expanded={beside?.kind === 'rook'}
				onclick={() => (beside = beside?.kind === 'rook' ? null : { kind: 'rook' })}
			>
				<SparklesIcon size={14} />Ask Rook
			</button>
			<button type="button" class="button main" disabled={open.length === 0} onclick={() => (beside = { kind: 'new' })}>
				<PlusIcon size={14} />New issue
			</button>
		</header>

		{#if starts.rests !== null}
			<p class="notice waits" role="status">Nothing new starts: {starts.rests}</p>
		{/if}

		{#if list === null && issueBoard.loading}
			<p class="notice" role="status">Reading the issues…</p>
		{/if}
		{#if issueBoard.loadError !== ''}
			<p class="notice failed" role="alert">Could not read the issues: {issueBoard.loadError}</p>
		{/if}
		{#each failed as repo (repo.id)}
			<p class="notice failed" role="alert">
				Could not read {repo.name}{hasIssuesOf(repo.id) ? ', so its cards may be out of date' : ''}: {repo.error}
			</p>
		{/each}

		<div class="board" bind:this={board}>
			{#each COLUMNS as column (column.id)}
				{@const cards = cardsIn(column.id)}
				<section
					class:target={target?.column === column.id}
					aria-label={column.title}
					ondragover={(event) => onDragOver(event, column.id)}
					ondrop={onDrop}
				>
					<h2>
						{column.title} <span class="count">{cards.length}{column.id === 'done' ? ' closed in 30 days' : ''}</span>
					</h2>
					<ul>
						{#each cards as issue (keyOf(issue))}
							{@const key = keyOf(issue)}
							{@const saving = issueBoard.trips.has(key)}
							<li
								data-key={key}
								class:dragged={dragged === key}
								class:above={isSpot('before', key)}
								class:below={isSpot('after', key)}
								draggable={!saving}
								ondragstart={(event) => onDragStart(event, key)}
								ondragend={endDrag}
							>
								<IssueCard
									{issue}
									now={issueBoard.now}
									rank={issue.column === 'todo' ? todo.indexOf(key) + 1 : null}
									{saving}
									open={beside?.kind === 'issue' && beside.key === key}
									problem={issueBoard.problems.get(key)}
									onOpen={() => (beside = { kind: 'issue', key })}
									onStart={() => void issueBoard.start(key)}
									onOpenChat={() => void openChat(issue)}
									onKeyMove={(arrow) => void moveByKey(issue, arrow)}
								/>
							</li>
						{:else}
							{#if list !== null}
								<li class="empty">{filtered ? 'No issue here matches the filters.' : column.empty}</li>
							{/if}
						{/each}
					</ul>
				</section>
			{/each}
		</div>
		<p class="announcement" role="status">{announcement}</p>
	</div>
	{#if beside?.kind === 'rook'}
		<CanopyChat />
	{:else if beside?.kind === 'new'}
		<IssueForm repos={open} repo={firstRepo} {onMade} onClose={() => (beside = null)} />
	{:else if shown !== undefined}
		<IssuePanel
			issue={shown}
			now={issueBoard.now}
			busy={issueBoard.trips.has(keyOf(shown))}
			onMove={(column) => void move(shown, column)}
			onStart={() => void issueBoard.start(keyOf(shown))}
			onOpenChat={() => void openChat(shown)}
			onClose={() => (beside = null)}
		/>
	{:else if beside?.kind === 'issue'}
		<p class="notice">This issue is not on the board any more.</p>
	{/if}
</main>

<style>
	/* Over the other screens, like Notes. */
	.screen {
		position: fixed;
		inset: var(--m-nav-height) 0 24px;
		z-index: 20;
		display: grid;
		grid-template-rows: minmax(0, 1fr);
		grid-template-columns: minmax(0, 1fr);
		background: var(--m-bg);
		font-size: var(--m-text-md);
	}
	.split {
		grid-template-columns: minmax(0, 1fr) minmax(320px, 480px);
	}
	.work {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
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
	.auto {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-1);
		color: var(--m-fg-muted);
	}
	.button {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-1);
		height: 32px;
		padding: 0 var(--m-space-3);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-sm);
		background: none;
		color: var(--m-fg);
		font: inherit;
		cursor: pointer;
	}
	.button.main {
		border-color: var(--m-border-strong);
	}
	.button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.button:not(:disabled):hover {
		background: var(--m-wash-hover);
	}
	.waits {
		color: var(--m-warning);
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
		border: 1px solid transparent;
		border-radius: var(--m-radius-lg);
		background: var(--m-bg-1);
	}
	section.target {
		border-color: var(--m-current);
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
	li.dragged {
		opacity: 0.4;
	}
	/* Where the card would go. */
	li.above {
		box-shadow: 0 -5px 0 -3px var(--m-current);
	}
	li.below {
		box-shadow: 0 5px 0 -3px var(--m-current);
	}
	.announcement {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: 0;
		overflow: hidden;
		clip-path: inset(50%);
	}
	.empty {
		padding: var(--m-space-2);
		color: var(--m-fg-muted);
		line-height: 1.45;
	}
</style>
