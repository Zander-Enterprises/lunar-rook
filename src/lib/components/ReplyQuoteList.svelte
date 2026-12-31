<!-- The reply quotes a sent message carried, with the comment on each. -->
<script lang="ts">
	import type { ReplyQuote } from '../replyQuotes';

	let { quotes }: { quotes: readonly ReplyQuote[] } = $props();
</script>

<div class="quotes">
	{#each quotes as quote, index (index)}
		<div class="quote">
			<blockquote>{quote.text}</blockquote>
			{#if quote.comment !== ''}
				<p>{quote.comment}</p>
			{/if}
		</div>
	{/each}
</div>

<style>
	.quotes {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: var(--m-space-2);
	}
	.quote {
		max-width: 85%;
		background: var(--m-bg-2);
		border-radius: var(--m-radius-lg);
		padding: var(--m-space-2);
		overflow-wrap: anywhere;
	}
	blockquote {
		margin: 0;
		padding-left: var(--m-space-2);
		border-left: 2px solid var(--m-border-strong);
		color: var(--m-fg-muted);
		font-size: var(--m-text-sm);
		white-space: pre-wrap;
		max-height: 8lh;
		overflow: auto;
	}
	p {
		margin: var(--m-space-1) 0 0;
		white-space: pre-wrap;
	}
</style>
