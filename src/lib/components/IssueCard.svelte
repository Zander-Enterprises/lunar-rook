<script lang="ts" module>
	const ARROWS = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'] as const;
	export type Arrow = (typeof ARROWS)[number];
</script>

<script lang="ts">
	// One issue on the board. Its title opens it beside the board, and Alt with
	// an arrow key moves it.
	import { relativeTime } from '../inboxSections';
	import type { IssueRow } from '../protocol';
	import Pill from './Pill.svelte';
	import CommentIcon from './icons/CommentIcon.svelte';
	import PlayIcon from './icons/PlayIcon.svelte';

	type Props = {
		issue: IssueRow;
		now: number;
		/** Its place in Todo, from 1. */
		rank: number | null;
		saving: boolean;
		/** It is the one shown beside the board. */
		open: boolean;
		/** Why its last move was undone. */
		problem: string | undefined;
		onOpen: () => void;
		onStart: () => void;
		onOpenChat: () => void;
		onKeyMove: (arrow: Arrow) => void;
	};
	let { issue, now, rank, saving, open, problem, onOpen, onStart, onOpenChat, onKeyMove }: Props = $props();

	const shortRepo = $derived(issue.repo.split('/').at(-1));
	const waits = $derived(issue.chat?.state === 'waiting_for_owner' || issue.chat?.state === 'done');

	function onKeydown(event: KeyboardEvent) {
		const arrow = ARROWS.find((key) => key === event.key);
		if (event.altKey && arrow !== undefined) {
			event.preventDefault();
			onKeyMove(arrow);
		}
	}
</script>

<div class="card" class:done={issue.column === 'done'} class:saving class:open aria-busy={saving}>
	<div class="top">
		{#if rank !== null}
			<span class="rank" title="Its place in Todo">{rank}</span>
		{/if}
		<button
			type="button"
			class="title"
			title="Open. Alt with an arrow key moves the card."
			aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight Alt+ArrowUp Alt+ArrowDown"
			aria-expanded={open}
			onclick={onOpen}
			onkeydown={onKeydown}
		>
			{issue.title}
		</button>
	</div>

	{#if problem !== undefined}
		<p class="problem">{problem}</p>
	{/if}

	{#if issue.chat !== null && issue.column !== 'backlog'}
		<button type="button" class="chat" title="Open its chat" onclick={onOpenChat}>
			<span
				class="dot"
				class:waits
				class:stalled={issue.chat.state === 'stalled'}
				class:rests={issue.chat.state === 'idle' || issue.column === 'done'}
				aria-hidden="true"
			></span>
			<span class="chat-text">
				<span class="chat-title">{issue.chat.title}</span>
				{#if issue.chat.note !== '' && issue.column !== 'done'}
					<span>{issue.chat.note}</span>
				{/if}
			</span>
		</button>
	{/if}

	{#if issue.waitsFor.length > 0}
		<p class="waits-for">Waits for {issue.waitsFor.join(', ')}</p>
	{/if}

	<div class="meta">
		<span>{shortRepo} #{issue.number}</span>
		{#each issue.labels as label (label.name)}
			<Pill><span class="swatch" style:background="#{label.color}"></span>{label.name}</Pill>
		{/each}
		{#if issue.milestone !== null}
			<Pill title="Milestone">{issue.milestone}</Pill>
		{/if}
		<span class="end">
			{#if issue.commentCount > 0}
				<span class="comments" title="{issue.commentCount} comments"><CommentIcon size={13} />{issue.commentCount}</span
				>
			{/if}
			{#if saving}
				<span>Saving…</span>
			{:else if issue.column === 'todo'}
				<button type="button" class="start" title="Start a chat on this issue now" onclick={onStart}>
					<PlayIcon size={12} />Start
				</button>
			{:else if issue.column === 'done'}
				<time datetime={issue.updatedAt}>{relativeTime(issue.updatedAt, now)}</time>
			{/if}
		</span>
	</div>
</div>

<style>
	.card {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		padding: var(--m-space-3);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
		cursor: grab;
	}
	.saving {
		cursor: progress;
	}
	.card:hover {
		border-color: var(--m-border-strong);
	}
	.open {
		border-color: var(--m-current);
	}
	.top {
		display: flex;
		gap: var(--m-space-2);
	}
	.rank {
		flex: none;
		min-width: 1ch;
		color: var(--m-fg-muted);
		line-height: 1.45;
		font-variant-numeric: tabular-nums;
	}
	.title,
	.chat {
		padding: 0;
		border: 0;
		background: none;
		color: var(--m-fg);
		font: inherit;
		text-align: left;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	.title {
		flex: 1;
		min-width: 0;
		line-height: 1.45;
	}
	.done .title {
		color: var(--m-fg-muted);
	}
	.problem,
	.waits-for {
		margin: 0;
		line-height: 1.4;
		overflow-wrap: anywhere;
	}
	.problem {
		color: var(--m-danger);
	}
	.waits-for {
		color: var(--m-fg-muted);
	}
	.chat {
		display: flex;
		gap: var(--m-space-2);
		color: var(--m-fg-muted);
		line-height: 1.4;
	}
	.chat:hover .chat-title {
		text-decoration: underline;
	}
	.chat-text {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.chat-title {
		color: var(--m-fg);
	}
	.dot {
		flex: none;
		width: 8px;
		height: 8px;
		margin-top: 5px;
		border-radius: 50%;
		background: var(--m-success);
	}
	.waits {
		background: var(--m-warning);
	}
	.stalled {
		background: var(--m-danger);
	}
	.rests {
		background: var(--m-fg-subtle);
	}
	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--m-space-1) var(--m-space-2);
		min-height: 24px;
		color: var(--m-fg-muted);
	}
	/* A long milestone is cut off at the card's edge. */
	.meta :global(.pill) {
		display: inline-block;
		max-width: 100%;
		line-height: 16px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.swatch {
		display: inline-block;
		margin-right: var(--m-space-1);
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.end {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-2);
		margin-left: auto;
	}
	.comments {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-1);
	}
	.start {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-1);
		height: 24px;
		padding: 0 var(--m-space-2);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-sm);
		background: none;
		color: var(--m-fg);
		font: inherit;
		cursor: pointer;
	}
	.start:hover {
		background: var(--m-wash-hover);
	}
</style>
