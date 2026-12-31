<!-- A quote waiting to be sent, shown above a message box. -->
<script lang="ts">
	import type { ReplyQuote } from '../replyQuotes';
	import CloseIcon from './icons/CloseIcon.svelte';

	let { quote, onRemove }: { quote: ReplyQuote; onRemove: () => void } = $props();

	// The comment, else the start of the quote.
	const label = $derived((quote.comment || quote.text).replace(/\s+/g, ' '));
	const short = $derived(label.length > 40 ? `${label.slice(0, 40)}…` : label);
	const title = $derived(quote.comment === '' ? `"${quote.text}"` : `"${quote.text}"\n\n${quote.comment}`);
</script>

<div class="chip">
	<span class="body" {title}>
		<span class="glyph" aria-hidden="true">“</span>
		<span class="label">{short}</span>
	</span>
	<button type="button" title="Remove quote" aria-label="Remove quote" onclick={onRemove}>
		<CloseIcon size={10} />
	</button>
</div>

<style>
	.chip {
		display: inline-flex;
		align-items: stretch;
		max-width: 100%;
		min-width: 0;
		min-height: 22px;
		overflow: hidden;
		font-size: var(--m-text-xs);
		background: var(--m-bg-2);
		border-radius: var(--m-radius-md);
	}
	.body {
		display: inline-flex;
		align-items: center;
		gap: var(--m-space-1);
		max-width: 220px;
		min-width: 0;
		padding: 0 var(--m-space-1) 0 var(--m-space-2);
		color: var(--m-fg);
	}
	.glyph {
		flex-shrink: 0;
		color: var(--m-fg-muted);
	}
	.label {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button {
		display: inline-flex;
		align-items: center;
		padding: 0 6px;
		background: transparent;
		border: 0;
		color: var(--m-fg-subtle);
		cursor: pointer;
	}
	button:hover {
		color: var(--m-danger);
		background: var(--m-bg-3);
	}
</style>
