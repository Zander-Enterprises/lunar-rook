<script lang="ts">
	// One issue on the board. Its title opens it in the browser.
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { relativeTime } from '../inboxSections';
	import type { IssueRow } from '../protocol';
	import Pill from './Pill.svelte';
	import CommentIcon from './icons/CommentIcon.svelte';

	type Props = { issue: IssueRow; now: number };
	let { issue, now }: Props = $props();

	const shortRepo = $derived(issue.repo.split('/').at(-1));
</script>

<div class="card" class:done={issue.column === 'done'}>
	<button type="button" class="title" title="Open in the browser" onclick={() => void openUrl(issue.url)}>
		{issue.title}
	</button>

	{#if issue.chat !== null}
		<div class="chat" class:waiting={issue.column === 'needs_you'}>
			<span class="dot" aria-hidden="true"></span>
			<span class="chat-text">
				<span class="chat-title">{issue.chat.title}</span>
				{#if issue.chat.note !== null}
					<span>{issue.chat.note}</span>
				{/if}
			</span>
		</div>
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
			{#if issue.column === 'done'}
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
	}
	.card:hover {
		border-color: var(--m-border-strong);
	}
	.title {
		padding: 0;
		border: 0;
		background: none;
		color: var(--m-fg);
		font: inherit;
		line-height: 1.45;
		text-align: left;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	.done .title {
		color: var(--m-fg-muted);
	}
	.chat {
		display: flex;
		gap: var(--m-space-2);
		color: var(--m-fg-muted);
		line-height: 1.4;
	}
	.chat-text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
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
	.waiting .dot {
		background: var(--m-warning);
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
</style>
