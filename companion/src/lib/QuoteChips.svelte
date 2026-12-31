<!-- Quotes waiting to be sent, above the message box. -->
<script lang="ts">
	import type { DraftQuote } from './replyQuotes';

	type Props = { quotes: readonly DraftQuote[]; onRemove: (quote: DraftQuote) => void };

	let { quotes, onRemove }: Props = $props();
</script>

{#if quotes.length > 0}
	<div class="chips">
		{#each quotes as quote (quote.id)}
			<div class="chip">
				<span>“{quote.comment || quote.text}</span>
				<button class="ghost" type="button" aria-label="Remove quote" onclick={() => onRemove(quote)}>✕</button>
			</div>
		{/each}
	</div>
{/if}

<style>
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin: 0 0.75rem 0.3rem;
		max-height: 30vh;
		overflow-y: auto;
	}
	.chip {
		display: flex;
		align-items: center;
		max-width: 100%;
		background: var(--bg-elev-2);
		border: 1px solid var(--border);
		border-radius: 999px;
		font-size: 0.8rem;
		padding-left: 0.7rem;
	}
	span {
		max-width: 14rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button {
		padding: 0.35rem 0.6rem;
		border: 0;
		background: transparent;
	}
</style>
