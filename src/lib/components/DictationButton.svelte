<!-- The main chat's microphone: dictates into the draft, never sends (ADR 0182). -->
<script lang="ts">
	import { coder } from '../coder.svelte';
	import { dictation, mergeWords } from '../dictation.svelte';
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
			? 'Stop and add the words to the chat where you started (Esc to discard)'
			: 'Stop and add the words to the message (Esc to discard)';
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
		void dictation.start({
			surface: 'panel',
			chat,
			add: (words) => add(chat, words),
			report: (message) => workspace.flash(message),
		});
	}

	// At the caret while that chat is on screen, else on the end of its draft.
	function add(chat: { draft: string }, words: string): void {
		if (composer?.isConnected && coder.currentSession === chat && composer.value === chat.draft) {
			insertAtCaret(composer, words);
			return;
		}
		chat.draft = mergeWords(chat.draft, words);
	}

	// Through `insertText` so the dictation is one native undo step.
	function insertAtCaret(el: HTMLTextAreaElement, words: string): void {
		// After any selection, so selected text is not replaced.
		const at = el.selectionEnd;
		const before = el.value.slice(0, at);
		const after = el.value.slice(at);
		const lead = before === '' || /\s$/.test(before) ? '' : ' ';
		const trail = after === '' || /^\s/.test(after) ? '' : ' ';
		el.focus();
		el.setSelectionRange(at, at);
		if (document.activeElement !== el || !document.execCommand('insertText', false, lead + words + trail)) {
			coder.draft = before + lead + words + trail + after;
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
	onclick={toggle}
>
	<MicIcon size={12} />
	{#if phase === 'starting'}
		Starting…
	{:else if phase === 'recording'}
		{elsewhere ? 'Listening for another chat…' : 'Listening…'}
	{:else if phase === 'transcribing'}
		Transcribing…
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
