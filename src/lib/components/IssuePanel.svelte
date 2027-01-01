<script lang="ts" module>
	import { SvelteMap } from 'svelte/reactivity';
	import type { IssueText, IssueWords } from '../protocol';

	type Edit = { was: IssueWords; now: IssueWords; theirs: IssueWords | null };

	// What is being written, by issue. Kept until it is saved or dropped, also
	// while another issue is looked at.
	const edits = new SvelteMap<string, Edit>();
	const comments = new SvelteMap<string, string>();
	// Why something could not be saved, by issue.
	const problems = new SvelteMap<string, string>();
	// The last answer for each issue, to show at once.
	const lastRead = new Map<string, IssueText>();
</script>

<script lang="ts">
	// An issue beside the board: its text, labels, milestone and comments, which
	// can all be changed (ADR 0198).
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { githubMarkdown, openMarkdownLinks } from '../githubMarkdown';
	import { relativeTime } from '../inboxSections';
	import { ipc } from '../ipc';
	import { COLUMNS, keyOf, repoPageOf } from '../issues';
	import { formatError, type IssueColumn, type IssueOptions, type IssueRow } from '../protocol';
	import Conversation from './Conversation.svelte';
	import Pill from './Pill.svelte';
	import CloseIcon from './icons/CloseIcon.svelte';
	import EditIcon from './icons/EditIcon.svelte';
	import ExternalLinkIcon from './icons/ExternalLinkIcon.svelte';
	import PlayIcon from './icons/PlayIcon.svelte';

	type Props = {
		issue: IssueRow;
		now: number;
		/** Another change of the card is being saved. */
		busy: boolean;
		onMove: (column: IssueColumn) => void;
		onStart: () => void;
		onOpenChat: () => void;
		onClose: () => void;
	};
	let { issue, now, busy, onMove, onStart, onOpenChat, onClose }: Props = $props();

	// Each refresh of the board makes a new `issue`. These change only with what
	// they say, so that the server is not asked again every time.
	const key = $derived(keyOf(issue));
	const repo = $derived(issue.repo);
	const number = $derived(issue.number);
	const updatedAt = $derived(issue.updatedAt);
	let text = $state.raw<IssueText | null>(null);
	let options = $state.raw<IssueOptions>({ labels: [], milestones: [] });
	let readProblem = $state('');
	const problem = $derived(problems.get(key) ?? readProblem);
	let saving = $state(false);

	const edit = $derived(edits.get(key));
	const comment = $derived(comments.get(key) ?? '');
	const moreLabels = $derived(
		options.labels.filter((label) => text?.labels.every((known) => known.name !== label.name) === true),
	);

	// Read when another issue is opened, and when this one changed.
	$effect(() => {
		void updatedAt;
		text = lastRead.get(key) ?? null;
		readProblem = '';
		void read(key, repo, number);
	});

	$effect(() => {
		const wanted = repo;
		options = { labels: [], milestones: [] };
		ipc.issues.options(wanted).then(
			(found) => {
				if (wanted === repo) {
					options = found;
				}
			},
			// The choices are missing then, and the issue still shows.
			() => undefined,
		);
	});

	/** Reads an issue, and shows it unless another was opened meanwhile. */
	async function read(wanted: string, from: string, which: number) {
		try {
			const found = await ipc.issues.read(from, which);
			lastRead.set(wanted, found);
			if (wanted === key) {
				text = found;
				readProblem = '';
			}
		} catch (err) {
			if (wanted === key) {
				readProblem = formatError(err);
			}
		}
	}

	/** Saves something, one thing at a time. False when it failed. */
	async function save(change: () => Promise<unknown>): Promise<boolean> {
		if (saving) {
			return false;
		}
		const [wanted, from, which] = [key, repo, number];
		saving = true;
		problems.delete(wanted);
		try {
			await change();
		} catch (err) {
			problems.set(wanted, formatError(err));
			return false;
		} finally {
			saving = false;
		}
		await read(wanted, from, which);
		return true;
	}

	function startEdit() {
		if (text !== null) {
			edits.set(key, { was: text.words, now: { ...text.words }, theirs: null });
		}
	}

	function write(change: Partial<IssueWords>) {
		if (edit !== undefined) {
			edits.set(key, { ...edit, now: { ...edit.now, ...change } });
		}
	}

	/** Saves the text over `was`, which is what the owner has seen last. */
	async function saveEdit(was: IssueWords) {
		const wanted = key;
		const current = edit;
		if (current === undefined) {
			return;
		}
		await save(async () => {
			const result = await ipc.issues.edit({ repo, number, was, now: current.now });
			if (result.kind === 'saved' && wanted === key && text !== null) {
				text = { ...text, words: current.now };
			}
			// The owner can have gone on writing, or cancelled.
			const latest = edits.get(wanted);
			if (latest === undefined) {
				return;
			}
			if (result.kind === 'changed') {
				edits.set(wanted, { ...latest, theirs: result.theirs });
			} else if (latest.now === current.now) {
				edits.delete(wanted);
			} else {
				edits.set(wanted, { was: current.now, now: latest.now, theirs: null });
			}
		});
	}

	async function addComment() {
		const wanted = key;
		const sent = comment;
		await save(async () => {
			await ipc.issues.comment(repo, number, sent);
			// What was written since is the next comment.
			if (comments.get(wanted) === sent) {
				comments.delete(wanted);
			}
		});
	}

	const sort = (change: { addLabels?: string[]; removeLabels?: string[]; milestone?: string }) =>
		void save(() => ipc.issues.sort({ repo, number, ...change }));
</script>

<aside class="panel" aria-label="Issue #{issue.number}">
	<header>
		<span class="number">#{issue.number}</span>
		<select
			aria-label="Column"
			value={issue.column}
			disabled={busy}
			onchange={(event) => onMove(event.currentTarget.value as IssueColumn)}
		>
			{#each COLUMNS as column (column.id)}
				<option value={column.id}>{column.title}</option>
			{/each}
		</select>
		{#if issue.chat !== null}
			<button type="button" class="button" onclick={onOpenChat}>Open chat</button>
		{/if}
		{#if issue.column === 'backlog' || issue.column === 'todo'}
			<button type="button" class="button" disabled={busy} onclick={onStart}><PlayIcon size={12} />Start</button>
		{/if}
		<span class="spacer"></span>
		<button
			type="button"
			class="icon"
			title="Open on the server"
			aria-label="Open on the server"
			onclick={() => void openUrl(issue.url)}
		>
			<ExternalLinkIcon size={15} />
		</button>
		<button type="button" class="icon" title="Close" aria-label="Close" onclick={onClose}
			><CloseIcon size={15} /></button
		>
	</header>

	<div class="content">
		{#if problem !== ''}
			<p class="problem" role="alert">{problem}</p>
		{/if}
		{#if edit !== undefined}
			{#if edit.theirs !== null}
				<div class="theirs" role="alert">
					<p>Someone changed this issue while you were writing. Nothing was saved. This is theirs:</p>
					<strong>{edit.theirs.title}</strong>
					<pre>{edit.theirs.body}</pre>
					<div class="row">
						<button
							type="button"
							class="button"
							disabled={saving}
							onclick={() => void saveEdit(edit.theirs ?? edit.was)}
						>
							Save mine over theirs
						</button>
						<button type="button" class="button" onclick={() => edits.delete(key)}>Keep theirs, drop mine</button>
					</div>
				</div>
			{/if}
			<input
				class="title-field"
				aria-label="Title"
				value={edit.now.title}
				oninput={(event) => write({ title: event.currentTarget.value })}
			/>
			<textarea
				class="body-field"
				aria-label="Description"
				value={edit.now.body}
				oninput={(event) => write({ body: event.currentTarget.value })}
			></textarea>
			<div class="row">
				<button
					type="button"
					class="button main"
					disabled={saving || edit.now.title.trim() === ''}
					onclick={() => void saveEdit(edit.was)}>{saving ? 'Saving…' : 'Save'}</button
				>
				<button type="button" class="button" onclick={() => edits.delete(key)}>Cancel</button>
			</div>
		{:else}
			<div class="heading">
				<h2>{text?.words.title ?? issue.title}</h2>
				<button
					type="button"
					class="icon"
					title="Edit title and description"
					aria-label="Edit title and description"
					disabled={text === null}
					onclick={startEdit}><EditIcon size={15} /></button
				>
			</div>
			{#if text !== null}
				<p class="muted">{text.author ?? 'Someone'} opened it {relativeTime(text.createdAt, now)} ago</p>
				{#if text.words.body.trim() !== ''}
					<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (delegated link clicks; the links themselves are focusable) -->
					<div
						class="markdown-body"
						use:githubMarkdown={{ text: text.words.body, repoUrl: repoPageOf(issue.url) }}
						onclick={openMarkdownLinks}
					></div>
				{:else}
					<p class="muted">No description.</p>
				{/if}
			{:else if problem === ''}
				<p class="muted">Loading…</p>
			{/if}
		{/if}

		{#if text !== null}
			<section aria-label="Labels and milestone">
				{#each text.labels as label (label.name)}
					<Pill>
						<span class="swatch" style:background="#{label.color}"></span>{label.name}
						<button
							type="button"
							class="remove"
							aria-label="Remove the label {label.name}"
							disabled={saving}
							onclick={() => sort({ removeLabels: [label.name] })}><CloseIcon size={10} /></button
						>
					</Pill>
				{/each}
				{#if moreLabels.length > 0}
					<select
						aria-label="Add a label"
						value=""
						disabled={saving}
						onchange={(event) => {
							sort({ addLabels: [event.currentTarget.value] });
							event.currentTarget.value = '';
						}}
					>
						<option value="">Add a label…</option>
						{#each moreLabels as label (label.name)}
							<option>{label.name}</option>
						{/each}
					</select>
				{/if}
				{#if options.milestones.length > 0 || text.milestone !== null}
					<select
						aria-label="Milestone"
						value={text.milestone ?? ''}
						disabled={saving}
						onchange={(event) => sort({ milestone: event.currentTarget.value })}
					>
						<option value="">No milestone</option>
						{#if text.milestone !== null && !options.milestones.includes(text.milestone)}
							<option>{text.milestone}</option>
						{/if}
						{#each options.milestones as milestone (milestone)}
							<option>{milestone}</option>
						{/each}
					</select>
				{/if}
			</section>

			{#if text.comments.length > 0}
				<h3>{text.comments.length} comment{text.comments.length === 1 ? '' : 's'}</h3>
				<Conversation comments={text.comments} repoUrl={repoPageOf(issue.url)} />
			{/if}
			<textarea
				class="comment-field"
				aria-label="New comment"
				placeholder="Write a comment"
				value={comment}
				oninput={(event) => comments.set(key, event.currentTarget.value)}
			></textarea>
			<div class="row">
				<button
					type="button"
					class="button"
					disabled={saving || comment.trim() === ''}
					onclick={() => void addComment()}
				>
					{saving ? 'Saving…' : 'Comment'}
				</button>
			</div>
		{/if}
	</div>
</aside>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		border-left: 1px solid var(--m-border);
		background: var(--m-bg);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		padding: var(--m-space-3) var(--m-space-4);
		border-bottom: 1px solid var(--m-border);
	}
	.spacer {
		flex: 1;
	}
	.number,
	.muted {
		color: var(--m-fg-muted);
	}
	.content {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--m-space-3);
		min-height: 0;
		padding: var(--m-space-4);
		overflow: auto;
	}
	.content > :global(*) {
		flex-shrink: 0;
	}
	p {
		margin: 0;
	}
	.heading,
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		gap: var(--m-space-2);
	}
	.heading {
		flex-wrap: nowrap;
	}
	h2 {
		flex: 1;
		min-width: 0;
		margin: 0;
		font-size: var(--m-text-lg);
		font-weight: 600;
		line-height: 1.4;
		overflow-wrap: anywhere;
	}
	h3 {
		margin: 0;
		font-size: var(--m-text-md);
		font-weight: 600;
	}
	section {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--m-space-2);
	}
	.problem {
		color: var(--m-danger);
		overflow-wrap: anywhere;
	}
	.theirs {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		padding: var(--m-space-3);
		border: 1px solid var(--m-warning);
		border-radius: var(--m-radius-md);
	}
	pre {
		max-height: 240px;
		margin: 0;
		overflow: auto;
		font: inherit;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	select,
	input,
	textarea {
		box-sizing: border-box;
		min-height: 32px;
		padding: var(--m-space-1) var(--m-space-2);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-sm);
		background: var(--m-bg-1);
		color: var(--m-fg);
		font: inherit;
	}
	select {
		max-width: 200px;
	}
	textarea {
		width: 100%;
		line-height: 1.5;
		resize: vertical;
	}
	.body-field {
		min-height: 320px;
	}
	.comment-field {
		min-height: 72px;
	}
	.button,
	.icon {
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
	.main {
		border-color: var(--m-border-strong);
	}
	.icon {
		padding: 0 var(--m-space-2);
		border-color: transparent;
		color: var(--m-fg-muted);
	}
	.button:not(:disabled):hover,
	.icon:not(:disabled):hover {
		background: var(--m-wash-hover);
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.swatch {
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.remove {
		display: inline-flex;
		padding: 2px;
		border: 0;
		background: none;
		color: inherit;
		cursor: pointer;
	}
</style>
