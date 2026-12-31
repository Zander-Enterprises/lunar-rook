<!-- The reply quotes a sent message carried, with the comment on each. -->
<script lang="ts">
	import type { ReplyQuote } from './replyQuotes';

	let { quotes }: { quotes: readonly ReplyQuote[] } = $props();
</script>

{#each quotes as quote, index (index)}
	<div class="quote">
		<blockquote>{quote.text}</blockquote>
		{#if quote.comment !== ''}
			<div>{quote.comment}</div>
		{/if}
	</div>
{/each}

<style>
	.quote {
		margin-bottom: 0.4rem;
		overflow-wrap: anywhere;
		white-space: pre-wrap;
	}
	blockquote {
		margin: 0 0 0.2rem;
		padding-left: 0.5rem;
		border-left: 2px solid var(--border-strong);
		color: var(--fg-muted);
		font-size: 0.85rem;
		max-height: 8lh;
		overflow: auto;
	}
</style>
