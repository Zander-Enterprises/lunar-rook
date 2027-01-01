<!-- Select text inside a quotable element, then comment on it. -->
<script lang="ts">
	import { readQuoteSelection } from '../quoteSelection';
	import type { ReplyQuote } from '../replyQuotes';

	type Props = {
		container: HTMLElement | undefined;
		selector: string;
		onQuote: (quote: ReplyQuote) => void;
	};

	let { container, selector, onQuote }: Props = $props();

	const MARGIN = 8;
	const BUTTON = { width: 90, height: 28 };
	const BOX = { width: 280, height: 80 };

	// The text is copied out at once: a streaming reply can replace the
	// selected nodes while the comment is being typed.
	let picked = $state<{ text: string; range: Range; rect: DOMRect } | null>(null);
	let writing = $state(false);
	let comment = $state('');
	let root: HTMLDivElement | undefined = $state();
	let dragging = false;

	const position = $derived.by(() => {
		if (!picked) {
			return { left: 0, top: 0 };
		}
		const size = writing ? BOX : BUTTON;
		const { rect } = picked;
		const below = rect.bottom + 4;
		const top = below + size.height <= window.innerHeight - MARGIN ? below : rect.top - size.height - 4;
		return {
			left: clamp(rect.left, window.innerWidth - size.width - MARGIN),
			top: clamp(top, window.innerHeight - size.height - MARGIN),
		};
	});

	function clamp(value: number, max: number): number {
		return Math.max(MARGIN, Math.min(value, max));
	}

	/** The current selection and where it is on screen. */
	function readSelection(): typeof picked {
		const found = readQuoteSelection(container, selector);
		return found && { ...found, rect: found.range.getBoundingClientRect() };
	}

	function refresh(): void {
		if (writing || dragging) {
			return;
		}
		picked = readSelection();
	}

	function close(): void {
		picked = null;
		writing = false;
		comment = '';
	}

	function add(): void {
		if (!picked) {
			return;
		}
		const quote = { text: picked.text, comment: comment.trim() };
		close();
		window.getSelection()?.removeAllRanges();
		onQuote(quote);
	}

	function onKeydown(event: KeyboardEvent): void {
		if (event.isComposing) {
			return;
		}
		if (event.key === 'Escape') {
			event.preventDefault();
			// The panel's Escape stops the running turn.
			event.stopPropagation();
			close();
			window.getSelection()?.removeAllRanges();
			container?.focus({ preventScroll: true });
			return;
		}
		if (event.key === 'Enter' && !event.shiftKey) {
			event.preventDefault();
			add();
		}
	}

	function onPointerDown(event: PointerEvent): void {
		if (event.target instanceof Node && root?.contains(event.target)) {
			return;
		}
		// A comment already typed stays until Enter or Escape.
		if (writing && comment.trim() !== '') {
			return;
		}
		dragging = true;
		close();
	}

	// The selection settles just after the pointer is released.
	function onPointerUp(): void {
		if (!dragging) {
			return;
		}
		dragging = false;
		window.setTimeout(refresh);
	}

	/** Follow the quoted text. If its nodes are gone, stay where we are. */
	function onScroll(event: Event): void {
		if (!picked || !picked.range.startContainer.isConnected || picked.range.collapsed) {
			return;
		}
		// The scroller may be `container` or something around it.
		const scroller = event.target;
		if (!(scroller instanceof Element) || !scroller.contains(picked.range.startContainer)) {
			return;
		}
		const rect = picked.range.getBoundingClientRect();
		const view = scroller.getBoundingClientRect();
		// Hide the button once its text has scrolled away; an open box stays.
		if (!writing && (rect.bottom < view.top || rect.top > view.bottom)) {
			picked = null;
			return;
		}
		picked = { ...picked, rect };
	}

	$effect(() => {
		document.addEventListener('selectionchange', refresh);
		document.addEventListener('scroll', onScroll, true);
		return () => {
			document.removeEventListener('selectionchange', refresh);
			document.removeEventListener('scroll', onScroll, true);
		};
	});
</script>

<svelte:window onpointerdowncapture={onPointerDown} onpointerup={onPointerUp} onpointercancel={onPointerUp} />

{#if picked}
	<div class="quote-comment" bind:this={root} style="top: {position.top}px; left: {position.left}px;">
		{#if writing}
			<textarea
				bind:value={comment}
				rows="3"
				aria-label="Comment on the selected text"
				placeholder="Comment (Enter to add, Esc to cancel)"
				onkeydown={onKeydown}
				{@attach (node) => node.focus({ preventScroll: true })}
			></textarea>
		{:else}
			<button
				type="button"
				aria-label="Comment on the selected text"
				onmousedown={(event) => event.preventDefault()}
				onclick={() => (writing = true)}>Comment</button
			>
		{/if}
	</div>
{/if}

<style>
	.quote-comment {
		position: fixed;
		z-index: 9999;
		display: flex;
		padding: 4px;
		background: var(--m-bg-2);
		border: 1px solid var(--m-border-strong);
		border-radius: 6px;
		box-shadow: 0 6px 24px rgba(0, 0, 0, 0.5);
	}
	button,
	textarea {
		font: inherit;
		font-size: 13px;
		color: var(--m-fg);
		background: transparent;
		border: 1px solid transparent;
		border-radius: 4px;
	}
	button {
		padding: 4px 10px;
		cursor: pointer;
	}
	button:hover,
	button:focus-visible {
		background: var(--m-bg-overlay);
	}
	textarea {
		width: 270px;
		padding: 4px 6px;
		resize: none;
		border-color: var(--m-border);
	}
</style>
