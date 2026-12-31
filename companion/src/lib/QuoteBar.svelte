<!-- Long-press to select reply text, then comment on it from a bar above the message box. -->
<script lang="ts">
	import { readQuoteSelection } from './quoteSelection';
	import type { ReplyQuote } from './replyQuotes';

	type Props = {
		container: HTMLElement | undefined;
		selector: string;
		onQuote: (quote: ReplyQuote) => void;
	};

	let { container, selector, onQuote }: Props = $props();

	// A tap on the button can clear the selection before its click lands.
	const CLEAR_DELAY_MS = 400;

	// The selected text, copied out at once.
	let picked = $state<string | null>(null);
	let writing = $state(false);
	let comment = $state('');
	let clearTimer: number | undefined;

	// Touch selection handles send no pointer events, so follow the selection itself.
	function refresh(): void {
		if (writing) {
			return;
		}
		window.clearTimeout(clearTimer);
		const found = readQuoteSelection(container, selector);
		if (found !== null) {
			picked = found.text;
			return;
		}
		clearTimer = window.setTimeout(() => (picked = null), CLEAR_DELAY_MS);
	}

	function startWriting(): void {
		window.clearTimeout(clearTimer);
		writing = true;
	}

	function close(): void {
		picked = null;
		writing = false;
		comment = '';
		window.getSelection()?.removeAllRanges();
	}

	function add(): void {
		if (picked === null) {
			return;
		}
		const quote = { text: picked, comment: comment.trim() };
		close();
		onQuote(quote);
	}

	$effect(() => {
		document.addEventListener('selectionchange', refresh);
		return () => {
			window.clearTimeout(clearTimer);
			document.removeEventListener('selectionchange', refresh);
		};
	});
</script>

<div class="anchor">
	{#if picked !== null}
		<div class="bar">
			{#if writing}
				<p>“{picked}”</p>
				<textarea
					bind:value={comment}
					rows="2"
					aria-label="Comment on the selected text"
					placeholder="Comment (optional)"
					{@attach (node) => node.focus({ preventScroll: true })}
				></textarea>
				<div class="actions">
					<button class="ghost" type="button" onclick={close}>Cancel</button>
					<button type="button" onclick={add}>Add</button>
				</div>
			{:else}
				<button type="button" onpointerdown={(event) => event.preventDefault()} onclick={startWriting}>Comment</button>
			{/if}
		</div>
	{/if}
</div>

<style>
	/* Takes no height, so showing the bar never shifts the text being selected. */
	.anchor {
		position: relative;
		height: 0;
		z-index: 5;
	}
	.bar {
		position: absolute;
		right: 0.75rem;
		bottom: 0.4rem;
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
		max-width: calc(100% - 1.5rem);
		padding: 0.4rem;
		background: var(--bg-elev);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius);
		box-shadow: 0 6px 24px rgba(0, 0, 0, 0.4);
	}
	p {
		margin: 0;
		max-height: 3lh;
		overflow: hidden;
		overflow-wrap: anywhere;
		color: var(--fg-muted);
		font-size: 0.8rem;
	}
	textarea {
		width: min(20rem, 80vw);
		resize: none;
		/* Below 16px iOS zooms the page on focus. */
		font-size: 16px;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.4rem;
	}
</style>
