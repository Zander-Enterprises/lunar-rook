<script module lang="ts">
	import { ipc } from '../ipc';
	import { NotesView } from '../notesView';

	// One for every visit: the last visit may still be waiting for the notes.
	const view = new NotesView(ipc.notes);
</script>

<script lang="ts">
	// The Notes screen: the nav bar, and room for the notes' own view, which
	// the desktop shell lays over it (ADR 0138).
	import type { Attachment } from 'svelte/attachments';
	import { formatError } from '../protocol';
	import NavBar from './NavBar.svelte';

	/** Points checked per side for something lying over the notes. */
	const GRID = 12;

	let error = $state<string | null>(null);
	let attempt = $state(0);

	// The notes' view is above everything this page draws. While a menu or a
	// dialog reaches into its room, it steps aside.
	const room: Attachment<HTMLElement> = (node) => {
		void attempt;
		let shown = false;
		let frame = 0;

		function isCovered(): boolean {
			const box = node.getBoundingClientRect();
			for (let i = 0; i < GRID * GRID; i += 1) {
				const x = box.left + ((i % GRID) + 0.5) * (box.width / GRID);
				const y = box.top + (Math.floor(i / GRID) + 0.5) * (box.height / GRID);
				const top = document.elementFromPoint(x, y);
				// A passing message is no reason to blink.
				if (top !== null && !node.contains(top) && top.closest('[role="status"]') === null) {
					return true;
				}
			}
			return false;
		}

		function update(): void {
			frame = 0;
			const show = !isCovered();
			if (show === shown) {
				return;
			}
			shown = show;
			if (!show) {
				void view.hide();
				return;
			}
			const box = node.getBoundingClientRect();
			view
				.show(Math.round(box.top), Math.round(window.innerHeight - box.bottom))
				.then(() => {
					error = null;
				})
				.catch((err: unknown) => {
					error = formatError(err);
				});
		}

		function schedule(): void {
			frame ||= requestAnimationFrame(update);
		}

		schedule();
		const observer = new MutationObserver(schedule);
		observer.observe(document.body, { childList: true, subtree: true });
		return () => {
			observer.disconnect();
			cancelAnimationFrame(frame);
			void view.hide();
		};
	};
</script>

<div class="notes">
	<NavBar />
	<div class="room" {@attach room}>
		{#if error !== null}
			<p class="error" role="alert">{error}</p>
			<button type="button" onclick={() => (attempt += 1)}>Try again</button>
		{:else}
			<p>Opening notes…</p>
		{/if}
	</div>
</div>

<style>
	/* Over the other screens, which stay as they are underneath; under the
	   dialogs. */
	.notes {
		position: fixed;
		inset: 0 0 24px;
		z-index: 20;
		display: flex;
		flex-direction: column;
		background: var(--m-bg);
	}
	.room {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--m-space-3);
		padding: var(--m-space-4);
		color: var(--m-fg-muted);
		text-align: center;
	}
	p {
		max-width: 60ch;
		margin: 0;
	}
	.error {
		color: var(--m-danger);
	}
	button {
		height: 32px;
		padding: 0 var(--m-space-4);
		border: 0;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-3);
		color: var(--m-fg);
		cursor: pointer;
	}
</style>
