<script lang="ts">
	// The way into the GitHub inbox (ADR 0112), at the top of the
	// sidebar: the inbox is where a working session starts, so its
	// count is always in view.
	import { inbox } from '../inbox.svelte';
	import { workspace } from '../state.svelte';
	import { INBOX_PATH } from '../util/inboxPath';
	import InboxIcon from './icons/InboxIcon.svelte';

	const active = $derived(workspace.activePath === INBOX_PATH);
	const counts = $derived(inbox.counts);
	const total = $derived(counts.unread + counts.review + counts.watched);
	const summary = $derived(
		`GitHub inbox (Ctrl+Shift+G): ${counts.unread} unread, ${counts.review} waiting for your review, ${counts.watched} open from watched authors`,
	);
</script>

<button
	type="button"
	class="inbox-button"
	class:active
	title={summary}
	aria-label={summary}
	onclick={() => workspace.openInboxTab()}
>
	<InboxIcon size={15} />
	{#if total > 0}
		<span class="badge" class:review={counts.review > 0}>{total}</span>
	{/if}
</button>

<style>
	.inbox-button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		min-width: 28px;
		height: 28px;
		padding: 0 6px;
		border: 0;
		border-radius: var(--m-radius-md);
		background: transparent;
		color: var(--m-fg-muted);
		cursor: pointer;
	}
	.inbox-button:hover {
		color: var(--m-fg);
	}
	.inbox-button.active {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.badge {
		font-size: var(--m-text-xs);
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.review {
		color: var(--m-warning);
	}
</style>
