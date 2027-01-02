<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { coder } from '../coder.svelte';
	import { workspace } from '../state.svelte';
	import { resolveAppInfo } from '../workspace-id';
	import { ipc } from '../ipc';
	import { subscribe } from '../transport';
	import { formatError } from '../protocol';
	import { needsRequest, sessionRequest, type SessionRequest } from '../rook-assistant';
	import { lookRequest } from '../canopy-look';
	import { dictation } from '../dictation.svelte';
	import { draftField } from '../draftField';
	import CanopyQueue from './CanopyQueue.svelte';
	import RookAssistant from './RookAssistant.svelte';
	import ToolBodyAskUser from './ToolBodyAskUser.svelte';
	import MicIcon from './icons/MicIcon.svelte';
	import EyeIcon from './icons/EyeIcon.svelte';
	import CloseIcon from './icons/CloseIcon.svelte';
	import PlusIcon from './icons/PlusIcon.svelte';
	import ChevronDownIcon from './icons/ChevronDownIcon.svelte';
	import ChevronUpIcon from './icons/ChevronUpIcon.svelte';
	import StopIcon from './icons/StopIcon.svelte';

	let input: HTMLTextAreaElement | undefined = $state();
	let transcript: HTMLDivElement | undefined = $state();
	let shell: HTMLDivElement;
	let folded = $state(false);
	let sending = $state(false);
	let sessions = $state(false);
	let request = $state<SessionRequest | null>(null);
	let open = $state(false);
	let ready = $state(false);
	// Counts the times the owner asked what needs them, since the last other message.
	let asked = $state(0);
	// Counts the height changes of what shares the column with the queue.
	let moved = $state(0);
	let error = $state('');
	const voicePhase = $derived(dictation.phaseFor('popup'));
	const recording = $derived(voicePhase === 'recording');
	const converting = $derived(voicePhase !== 'idle' && !recording);
	const locked = $derived(converting || recording || sending);
	// Only subscribe to the scratch bucket after the runtime has created it.
	// During startup the panel returns a temporary, empty session.
	const rows = $derived(ready ? coder.rows : []);
	const key = 'rook-popup-session';
	$effect(() => {
		void coder.draft;
		if (input) {
			input.style.height = '1px';
			input.style.height = Math.min(96, input.scrollHeight) + 'px';
		}
	});
	$effect(() => {
		const latest = rows.at(-1);
		if (latest?.kind === 'assistant') {
			void latest.text;
		}
		const follow = !transcript || transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 64;
		void tick().then(() => {
			if (transcript && follow) {
				transcript.scrollTop = transcript.scrollHeight;
			}
		});
	});

	// On everything around the queue, so that a click can't land on a button
	// that just moved under the pointer.
	function watchHeight(node: Element) {
		let height: number | undefined;
		const observer = new ResizeObserver(() => {
			const next = node.getBoundingClientRect().height;
			if (next !== height) {
				height = next;
				moved += 1;
			}
		});
		observer.observe(node);
		return () => {
			observer.disconnect();
			moved += 1;
		};
	}

	async function back() {
		sessions = false;
		request = null;
		asked = 0;
		await tick();
		input?.focus();
	}
	async function show(visible: boolean) {
		open = visible;
		if (!visible) {
			dictation.stopListening('popup');
			sessions = false;
			request = null;
			asked = 0;
		}
		await ipc.assistant.visible(visible);
		if (visible) {
			await back();
			if (ready) {
				await syncModel();
			}
		}
	}
	async function syncModel() {
		const [settings, pick] = await Promise.all([ipc.assistant.model(), ipc.assistantModel.get()]);
		coder.modelSettings = settings;
		const account = pick?.provider;
		if (account?.kind === 'user' && !settings.providers.some((p) => p.id === account.id)) {
			throw new Error('The selected account is unavailable. Choose a model in IDE Settings → Models.');
		}
		const current = coder.sessionProvider;
		if (
			current?.kind !== account?.kind ||
			(account?.kind === 'user' && current?.kind === 'user' && current.id !== account.id)
		) {
			await coder.setSessionProvider(account ?? null);
		}
		if (pick && coder.sessionModel !== pick.model) {
			await coder.setSessionModel(pick.model);
		}
	}
	async function newChat() {
		error = '';
		folded = false;
		await coder.newSession();
		await coder.refreshStatus();
		if (ready) {
			await syncModel().catch((err) => {
				error = formatError(err);
			});
		}
		if (coder.activeSession) {
			localStorage.setItem(key, coder.activeSession.id);
		}
		await back();
	}
	async function start() {
		await resolveAppInfo();
		await coder.wireRuntime(true);
		await coder.refreshStatus();
		const saved = localStorage.getItem(key);
		if (saved && (await ipc.coder.listSessions()).some((s) => s.id === saved)) {
			await coder.openSession(saved);
			await coder.refreshStatus();
		} else {
			await newChat();
		}
		ready = true;
		input?.focus();
		await syncModel();
	}
	onMount(() => {
		const observer = new ResizeObserver(() => {
			void ipc.assistant.resize(Math.ceil(shell.getBoundingClientRect().height)).catch((err) => {
				error = formatError(err);
			});
		});
		observer.observe(shell);
		const off = subscribe('rook-assistant-toggle', (visible: boolean) => {
			void show(visible).catch((err) => {
				error = formatError(err);
			});
		});
		void show(true)
			.then(start)
			.catch((err) => {
				error = formatError(err);
			});
		return () => {
			dictation.stopListening('popup');
			observer.disconnect();
			void off.then((fn) => fn());
		};
	});
	// The words go to the chat on screen when recording began.
	function dictate() {
		if (recording) {
			input?.focus();
			void dictation.finish();
			return;
		}
		if (converting) {
			void dictation.cancel();
			return;
		}
		error = '';
		const chat = coder.currentSession;
		const field = draftField({
			read: () => chat.draft,
			write: (draft) => {
				chat.draft = draft;
			},
			box: () => (coder.currentSession === chat ? input : undefined),
		});
		input?.focus();
		void dictation.start({
			surface: 'popup',
			chat,
			field,
			report: (message) => {
				error = message;
			},
		});
	}
	async function send() {
		if (!ready || locked || !coder.draft.trim()) {
			return;
		}
		error = '';
		// Answered here. Nothing of the queue reaches a model.
		if (needsRequest(coder.draft)) {
			coder.draft = '';
			asked += 1;
			return;
		}
		asked = 0;
		request = sessionRequest(coder.draft);
		if (request) {
			sessions = true;
			return;
		}
		sending = true;
		folded = false;
		try {
			await syncModel();
			await coder.send();
		} catch (err) {
			error = formatError(err);
		} finally {
			sending = false;
			input?.focus();
		}
	}
	// Asks Rook to look. The model calls look_at_screen, and the owner is asked first.
	async function look() {
		if (!ready || locked) {
			return;
		}
		coder.draft = lookRequest(coder.draft);
		await send();
	}
	function drag(event: PointerEvent) {
		if (!event.isPrimary || event.button !== 0) {
			return;
		}
		event.preventDefault();
		void ipc.assistant.drag().catch((err) => {
			error = formatError(err);
		});
	}
	function escape(e: KeyboardEvent) {
		if (e.key !== 'Escape') {
			return;
		}
		e.preventDefault();
		if (dictation.phase !== 'idle') {
			void dictation.cancel();
			return;
		}
		if (sessions) {
			void back();
			return;
		}
		void show(false);
	}
</script>

<svelte:window onkeydown={escape} />
<div class="popup" bind:this={shell}>
	{#if sessions}
		<div class="sessions panel">
			<RookAssistant {request} back={() => void back()} />
			<button class="close" title="Back to chat (Esc)" aria-label="Back to chat" onclick={() => void back()}
				><CloseIcon size={17} /></button
			>
		</div>
	{:else}
		{#if ready && !folded}
			<div
				class="thread"
				class:empty={rows.length === 0 && !coder.busy}
				bind:this={transcript}
				aria-live="polite"
				{@attach watchHeight}
			>
				{#each rows as row (row.id)}
					{#if row.kind === 'user' || (row.kind === 'assistant' && row.text) || row.kind === 'error'}
						<p class="message" class:mine={row.kind === 'user'} class:problem={row.kind === 'error'}>{row.text}</p>
					{:else if row.kind === 'tool' && row.name === 'ask_user' && !row.hasResult}
						<div class="message">
							<ToolBodyAskUser args={row.args} result={row.result} hasResult={row.hasResult} callId={row.id} />
						</div>
					{/if}
				{/each}
				{#if coder.busy}
					<div class="working"><span></span>{coder.awaitingInput ? 'Waiting for you' : 'Working…'}</div>
				{/if}
			</div>
		{/if}
		{#if error}
			<div class="alert panel" role="alert" {@attach watchHeight}>
				{error}<button title="Dismiss" aria-label="Dismiss" onclick={() => (error = '')}><CloseIcon /></button>
			</div>
		{/if}
		{#if open}
			<CanopyQueue {asked} {moved} onfocuslost={() => input?.focus()} />
		{/if}
		<div class="bar" class:recording class:busy={coder.busy || converting} {@attach watchHeight}>
			<div class="orbit" role="presentation" onpointerdown={drag} title="Drag anywhere here to move Canopy">
				<svg width="68" height="46" viewBox="0 0 146 91" aria-hidden="true">
					<defs>
						<linearGradient id="metal" x2=".22" y2="1"
							><stop stop-color="#fff" /><stop offset=".28" stop-color="#85909f" /><stop
								offset=".52"
								stop-color="#252c38"
							/><stop offset=".86" stop-color="#b8c6d7" /><stop offset="1" stop-color="#fff" /></linearGradient
						>
						<linearGradient id="rim"
							><stop stop-color="#97efff" /><stop offset=".25" stop-color="#8aa9ff" /><stop
								offset=".58"
								stop-color="#dba1ff"
							/><stop offset=".8" stop-color="#ff95c7" /><stop offset="1" stop-color="#ffdb9b" /></linearGradient
						>
						<radialGradient id="lens" cx=".34" cy=".28" r=".78"
							><stop stop-color="#c5eeff" /><stop offset=".18" stop-color="#799bbd" /><stop
								offset=".46"
								stop-color="#26324a"
							/><stop offset=".78" stop-color="#070811" /><stop offset=".94" stop-color="#644e7e" /><stop
								offset="1"
								stop-color="#ffdea3"
							/></radialGradient
						>
					</defs>
					<g transform="rotate(-21 73 46)">
						<ellipse cx="73" cy="46" rx="58" ry="13" stroke="url(#metal)" fill="none" stroke-width="1.6" />
						<circle cx="73" cy="46" r="32" fill="url(#metal)" />
						<circle cx="73" cy="46" r="29.7" fill="url(#lens)" />
						<path d="M15 46a58 13 0 0 0 116 0" stroke="#040405" stroke-width="6" fill="none" />
						<path d="M15 46a58 13 0 0 0 116 0" stroke="url(#rim)" stroke-width="3" fill="none" />
						<path d="M19 51q15 10 65 8" stroke="#eefaff" stroke-width=".8" fill="none" />
					</g>
					<path d="M110 7q0 10 9 10-9 0-9 10 0-10-9-10 9 0 9-10" fill="#fff" />
				</svg>
			</div>
			<div class="entry">
				<textarea
					bind:this={input}
					bind:value={coder.draft}
					aria-label="Message Rook"
					rows="1"
					readonly={sending}
					placeholder={recording ? 'Listening…' : converting ? 'Transcribing…' : 'Ask Rook anything'}
					onkeydown={(e) => {
						if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
							e.preventDefault();
							void send();
						}
					}}
				></textarea>
				<div class="model" title="IDE Settings → Models → Canopy model">
					{#if recording || converting}
						<span class="wave" aria-hidden="true"
							>{#each [6, 11, 8, 13, 6] as h}<i style:height={h + 'px'}></i>{/each}</span
						>
						{recording ? 'Local microphone' : 'Local transcription'}
					{:else}
						{coder.currentModelName ?? 'Rook'}
					{/if}
				</div>
			</div>
			{#if rows.length > 0 || coder.busy}
				<button
					aria-label="New chat"
					title="New chat"
					disabled={!ready || locked || coder.busy}
					onclick={() => void newChat()}><PlusIcon size={17} /></button
				>
				<button
					aria-expanded={!folded}
					aria-label={folded ? 'Show conversation' : 'Collapse conversation'}
					title={folded ? 'Show conversation' : 'Collapse conversation'}
					onclick={() => {
						folded = !folded;
						input?.focus();
					}}
				>
					{#if folded}<ChevronUpIcon size={17} />{:else}<ChevronDownIcon size={17} />{/if}</button
				>
			{/if}
			<button aria-label="Sessions" title="Sessions" disabled={locked} onclick={() => (sessions = true)}>
				<svg
					aria-hidden="true"
					width="19"
					height="19"
					viewBox="0 0 24 24"
					fill="none"
					stroke="currentColor"
					stroke-width="1.65"
					stroke-linejoin="round"
					stroke-linecap="round"><path d="M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l3 2" /></svg
				>
			</button>
			<button
				aria-label="Look at my screen"
				title="Look at my screen (you are asked first)"
				disabled={!ready || locked || coder.busy}
				onclick={() => void look()}><EyeIcon size={19} /></button
			>
			<button
				class="mic"
				aria-label={recording ? 'Finish dictation' : converting ? 'Cancel dictation' : 'Dictate locally'}
				title={recording ? 'Finish dictation' : converting ? 'Cancel dictation' : 'Dictate locally'}
				aria-pressed={recording}
				disabled={!ready || voicePhase === 'cancelling' || sending}
				onclick={dictate}><MicIcon size={19} /></button
			>
			{#if coder.busy && !coder.draft.trim()}
				<button class="send" title="Stop answer" aria-label="Stop answer" onclick={() => void coder.abort()}
					><StopIcon /></button
				>
			{:else}
				<button
					class="send"
					aria-label="Send"
					title="Send (Enter)"
					disabled={!ready || locked || !coder.draft.trim()}
					onclick={() => void send()}
				>
					<svg
						width="20"
						height="20"
						viewBox="0 0 20 20"
						fill="none"
						stroke="currentColor"
						stroke-linecap="round"
						stroke-linejoin="round"
						stroke-width="1.9"
						aria-hidden="true"><path d="M10 16V4m-5 5 5-5 5 5" /></svg
					>
				</button>
			{/if}
			<button aria-label="Hide Canopy" title="Hide Canopy (Esc)" onclick={() => void show(false)}
				><CloseIcon size={15} /></button
			>
		</div>
	{/if}
	{#if workspace.toast}<div class="notice panel" role="status">{workspace.toast}</div>{/if}
</div>

<style>
	@font-face {
		font-family: RookGeist;
		src: url('../rook-fonts/geist.woff2') format('woff2');
		font-weight: 100 900;
	}
	@font-face {
		font-family: RookMono;
		src: url('../rook-fonts/mono.woff2') format('woff2');
	}
	:global(html:root:has(.popup)),
	:global(body:has(.popup)),
	:global(#app:has(.popup)) {
		background: transparent;
		overflow: hidden;
	}
	.popup {
		--m-fg: #f6f8fb;
		--m-fg-muted: #aeb1bb;
		--m-border: #28292d;
		--m-bg-1: #040405;
		--m-bg-3: #18191d;
		--m-accent: #b9d7ff;
		--m-text-sm: 13px;
		--m-text-xs: 12px;
		--m-danger: #ff9b9b;
		--m-radius-md: 9px;
		display: flex;
		flex-direction: column;
		color: var(--m-fg);
		padding: 4px;
		gap: 8px;
		position: relative;
		max-height: 560px;
		box-sizing: border-box;
		font:
			400 15px/1.45 RookGeist,
			sans-serif;
		letter-spacing: -0.024em;
	}
	.panel,
	.message,
	.working {
		background: #08090d;
		border: 1px solid #383b44;
		border-radius: 24px;
	}
	.bar {
		flex: none;
		display: flex;
		align-items: center;
		min-height: 76px;
		gap: 3px;
		border: 1.5px solid transparent;
		border-radius: 38px;
		padding: 0 10px 0 0;
		background:
			radial-gradient(ellipse 88px 64px at 43px 52%, #1e2c43, transparent 90%) padding-box,
			linear-gradient(165deg, #101218 0%, #050509 43%, #000 93%) padding-box,
			linear-gradient(112deg, #9eeaff, #7997de 13%, #52475f 25%, #383945 62%, #656778 85%, #b3b5bf) border-box;
		box-shadow: inset 0 1px 2px #fafdff16;
	}
	.bar:focus-within {
		background:
			radial-gradient(ellipse 88px 64px at 43px 52%, #1e2c43, transparent 90%) padding-box,
			linear-gradient(165deg, #101218 0%, #050509 43%, #000 93%) padding-box,
			linear-gradient(
					115deg,
					#a8f7ff 0%,
					#81a9ff 10%,
					#d0a7f5 21%,
					#695674 33%,
					#34333e 49%,
					#474958 77%,
					#adb5c9 93%,
					#b9e7ff
				)
				border-box;
	}
	.orbit {
		flex: none;
		align-self: stretch;
		display: flex;
		align-items: center;
		gap: 2px;
		padding: 0 4px 0 12px;
		border-radius: 38px 0 0 38px;
		cursor: grab;
		touch-action: none;
		user-select: none;
		color: #b6cbe2;
	}
	.orbit::before {
		content: '';
		width: 14px;
		height: 28px;
		background: radial-gradient(circle, currentColor 1.5px, transparent 2px) 0 0 / 7px 7px;
	}
	.orbit:hover,
	.orbit:active {
		color: white;
		background: linear-gradient(90deg, #a7d6ff30, transparent);
	}
	.orbit:active {
		cursor: grabbing;
	}
	.orbit svg {
		pointer-events: none;
		filter: drop-shadow(0 0 7px #83aff547);
	}
	:is(.recording, .busy) .orbit svg {
		animation: breathe 1.4s ease-in-out infinite alternate;
	}
	.entry {
		padding-block: 11px;
		min-width: 0;
		flex: 1;
	}
	textarea {
		display: block;
		background: transparent;
		border: 0;
		color: #f6f8fb;
		resize: none;
		width: 100%;
		padding: 0;
		font:
			460 16px/24px RookGeist,
			sans-serif;
		letter-spacing: -0.03em;
		outline: none;
		scrollbar-width: thin;
	}
	textarea::placeholder {
		color: #e0e3eb;
	}
	.model {
		margin-top: 2px;
		font:
			11px/16px RookMono,
			monospace;
		color: #aeb1bb;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	button {
		display: grid;
		place-items: center;
		flex: none;
		width: 31px;
		height: 31px;
		border: 0;
		border-radius: 50%;
		padding: 0;
		cursor: pointer;
		color: #b9bfca;
	}
	button:hover:enabled {
		background: #ffffff20;
		color: white;
	}
	button:focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: 1px;
	}
	button:disabled {
		cursor: default;
		opacity: 0.48;
	}
	.mic {
		color: #f6f8fb;
	}
	.send {
		width: 39px;
		height: 39px;
		margin: 0 2px 0 4px;
		background: linear-gradient(#fff, #c4ccda);
		color: #06070a;
		box-shadow: inset 0 0 0 1px #fff7;
		transition:
			opacity 0.16s ease,
			transform 0.16s ease;
	}
	.send:disabled {
		opacity: 0.7;
	}
	.send:hover:enabled {
		background: var(--m-accent);
		color: black;
		transform: scale(1.06);
	}
	.recording .mic {
		background: #b9d7ff;
		color: #050609;
	}
	.wave {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		vertical-align: middle;
		margin-right: 5px;
	}
	.wave i {
		width: 2px;
		border-radius: 3px;
		background: #b9d7ff;
		animation: wave 0.6s ease-in-out infinite alternate;
	}
	.wave i:nth-child(even) {
		animation-delay: -0.35s;
	}
	.thread.empty {
		display: none;
	}
	.thread {
		display: flex;
		flex-direction: column;
		max-height: 300px;
		gap: 8px;
		overflow: auto;
		scrollbar-width: thin;
	}
	.message,
	.working {
		flex: none;
		margin: 0;
		padding: 12px 18px;
		max-width: 94%;
		align-self: flex-start;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		border-bottom-left-radius: 7px;
		animation: reveal 0.18s ease-out;
	}
	.mine {
		align-self: flex-end;
		color: #f4f7ff;
		background: linear-gradient(125deg, #20293c, #181a27);
		border-color: #4d5770;
		border-radius: 24px 24px 7px 24px;
		max-width: 84%;
	}
	.working {
		display: flex;
		gap: 8px;
		align-items: center;
		padding: 9px 14px;
		font-size: 13px;
		color: #ccd4e8;
	}
	.working span {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: #addfff;
		box-shadow: 0 0 8px #7aaeff;
		animation: breathe 0.75s ease-in-out infinite alternate;
	}
	.sessions {
		display: flex;
		flex-direction: column;
		height: 370px;
		padding: 14px;
		position: relative;
		animation: reveal 0.16s ease-out;
	}
	.sessions :global(header) {
		padding-right: 34px;
	}
	.close {
		position: absolute;
		right: 14px;
		top: 14px;
	}
	.alert {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 8px 14px;
		max-height: 82px;
		overflow: auto;
		overflow-wrap: anywhere;
		font-size: 13px;
	}
	.alert,
	.problem {
		color: var(--m-danger);
	}
	.notice {
		position: absolute;
		bottom: 8px;
		left: 10%;
		max-width: 80%;
		padding: 9px 14px;
		font-size: 13px;
		pointer-events: none;
	}
	@keyframes reveal {
		from {
			opacity: 0;
			transform: translateY(5px);
		}
	}
	@keyframes breathe {
		from {
			opacity: 0.65;
			transform: scale(0.91);
		}
		to {
			opacity: 1;
			transform: scale(1.05);
		}
	}
	@keyframes wave {
		to {
			transform: scaleY(0.42);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.popup * {
			animation: none !important;
			transition: none !important;
		}
	}
</style>
