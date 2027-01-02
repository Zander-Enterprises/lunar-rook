<!-- The main chat's microphone: words appear in the draft and are never sent (ADR 0182, 0209). -->
<script lang="ts">
	import { coder } from '../coder.svelte';
	import { dictation } from '../dictation.svelte';
	import { draftField } from '../draftField';
	import { workspace } from '../state.svelte';
	import MicIcon from './icons/MicIcon.svelte';

	let { composer }: { composer: HTMLTextAreaElement | undefined } = $props();

	const phase = $derived(dictation.phaseFor('panel'));
	// The owner switched chats since recording began.
	const elsewhere = $derived(phase !== 'idle' && dictation.target?.chat !== coder.currentSession);
	const title = $derived.by(() => {
		if (phase === 'idle') {
			return 'Dictate on this PC';
		}
		if (phase !== 'recording') {
			return 'Cancel dictation (Esc)';
		}
		return elsewhere
			? 'Stop; the words stay in the chat where you started (Esc takes them out)'
			: 'Stop and keep the words (Esc takes them out)';
	});

	function toggle(): void {
		if (phase === 'recording') {
			void dictation.finish();
			return;
		}
		if (phase !== 'idle') {
			void dictation.cancel();
			return;
		}
		const chat = coder.currentSession;
		const field = draftField({
			read: () => chat.draft,
			write: (draft) => {
				chat.draft = draft;
			},
			box: () => (coder.currentSession === chat ? composer : undefined),
		});
		void dictation.start({ surface: 'panel', chat, field, report: (message) => workspace.flash(message) });
	}

	// The composer keeps the focus: typing goes on, and Ctrl+Z covers the dictated words.
	function keepFocus(event: PointerEvent): void {
		event.preventDefault();
		if (!elsewhere) {
			composer?.focus();
		}
	}

	$effect(() => {
		if (phase === 'idle') {
			return;
		}
		const onKey = (event: KeyboardEvent) => {
			if (event.key !== 'Escape') {
				return;
			}
			event.preventDefault();
			event.stopPropagation();
			void dictation.cancel();
		};
		window.addEventListener('keydown', onKey, true);
		return () => window.removeEventListener('keydown', onKey, true);
	});

	$effect(() => {
		return () => dictation.stopListening('panel');
	});
</script>

<button
	type="button"
	class="voice"
	class:recording={phase === 'recording'}
	disabled={phase === 'cancelling'}
	{title}
	aria-label={title}
	aria-pressed={phase === 'recording'}
	onpointerdown={keepFocus}
	onclick={toggle}
>
	<MicIcon size={12} />
	{#if phase === 'starting'}
		Starting…
	{:else if phase === 'recording'}
		{elsewhere ? 'Listening for another chat…' : 'Listening…'}
	{:else if phase === 'transcribing'}
		Finishing…
	{/if}
</button>

<style>
	.voice {
		flex: none;
		white-space: nowrap;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 0 6px;
		background: transparent;
		color: var(--m-fg-muted);
		border: none;
		border-radius: var(--m-radius-md);
		font: inherit;
		font-size: var(--m-text-sm);
		cursor: pointer;
		height: var(--m-icon-btn);
		min-width: var(--m-icon-btn);
		justify-content: center;
	}
	.voice:hover:not(:disabled) {
		color: var(--m-fg);
		background: var(--m-bg-3);
	}
	.voice:disabled {
		cursor: progress;
	}
	.voice.recording {
		color: var(--m-danger);
		animation: voice-pulse 1.2s ease-in-out infinite;
		background: color-mix(in srgb, var(--m-danger) 14%, transparent);
	}
	@keyframes voice-pulse {
		50% {
			opacity: 0.55;
		}
	}
</style>
