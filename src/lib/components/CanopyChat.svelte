<script lang="ts">
	// Canopy's chat on the Sessions page. The popup process holds it and does the
	// work; this only shows it and sends the owner's words (ADR 0187).
	import { onMount } from 'svelte';
	import { ipc, type CanopyChatRequest, type CanopyView } from '../ipc';
	import { formatError, type QuestionAnswer } from '../protocol';
	import { chatLines } from '../rook-assistant';
	import { workspace } from '../state.svelte';
	import { subscribe } from '../transport';
	import ToolBodyAskUser from './ToolBodyAskUser.svelte';

	let chat = $state.raw<CanopyView>({ open: false, running: false, events: null });
	let draft = $state('');
	let busy = $state(false);
	let problem = $state('');
	let reading = false;
	let again = false;
	const view = $derived(chatLines(chat.events ?? []));

	async function run(request: CanopyChatRequest): Promise<boolean> {
		try {
			chat = await ipc.assistant.chat(request);
			problem = '';
			return true;
		} catch (err) {
			problem = formatError(err);
			return false;
		}
	}

	// One read at a time; a notice during one asks for another.
	async function read() {
		if (reading) {
			again = true;
			return;
		}
		reading = true;
		do {
			again = false;
			await run({ kind: 'read' });
		} while (again);
		reading = false;
	}

	async function send() {
		const text = draft.trim();
		if (!text || busy) {
			return;
		}
		busy = true;
		if (await run({ kind: 'send', text })) {
			draft = '';
		}
		busy = false;
	}

	async function answer(callId: string, answers: QuestionAnswer[]) {
		await run({ kind: 'answer', call_id: callId, answers });
	}

	function open() {
		void ipc.assistant.open().catch((err: unknown) => workspace.flash(formatError(err)));
	}

	onMount(() => {
		void read();
		const off = subscribe('canopy-chat-changed', () => void read());
		const focused = () => void read();
		window.addEventListener('focus', focused);
		return () => {
			window.removeEventListener('focus', focused);
			void off.then((stop) => stop());
		};
	});
</script>

<aside aria-label="Canopy">
	<header>
		<strong>Canopy</strong>
		<button type="button" onclick={open}>{chat.open ? 'Show or hide popup' : 'Open Canopy'}</button>
	</header>
	<div class="thread" aria-live="polite">
		{#each view.lines as line (line.id)}
			<p class:mine={line.mine}>{line.text}</p>
		{:else}
			<p>{chat.open ? 'Ask Canopy anything.' : 'Canopy is not running.'}</p>
		{/each}
		{#if view.question}
			{@const question = view.question}
			{#key question.callId}
				<ToolBodyAskUser
					args={question.args}
					result={undefined}
					hasResult={false}
					callId={question.callId}
					respond={(answers) => answer(question.callId, answers)}
				/>
			{/key}
		{:else if chat.running}
			<p>Working…</p>
		{/if}
	</div>
	{#if problem}<p class="problem" role="alert">{problem}</p>{/if}
	<textarea
		rows="3"
		aria-label="Message Canopy"
		placeholder="Message Canopy…"
		bind:value={draft}
		disabled={!chat.open || busy}
		onkeydown={(event) => {
			if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
				event.preventDefault();
				void send();
			}
		}}
	></textarea>
</aside>

<style>
	aside {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		min-height: 0;
		padding: var(--m-space-3);
		border-left: 1px solid var(--m-border);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.thread {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
	p {
		margin: 0 0 var(--m-space-2);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		color: var(--m-fg-muted);
	}
	.mine {
		color: var(--m-fg);
		padding: var(--m-space-2);
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
	}
	.problem {
		color: var(--m-danger);
	}
	textarea {
		font: inherit;
		resize: vertical;
		padding: var(--m-space-2);
		background: var(--m-bg-1);
		color: var(--m-fg);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-md);
	}
	button {
		height: var(--m-control-h);
		padding: 0 var(--m-space-3);
		border: 0;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-3);
		color: var(--m-fg);
		font: inherit;
		cursor: pointer;
	}
	button:focus-visible,
	textarea:focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
</style>
