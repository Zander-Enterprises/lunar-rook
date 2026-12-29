<script lang="ts">
	import type { LocalRookReply } from '../../../crates/moon-protocol/bindings/LocalRookReply';
	import type { LocalRookRequest } from '../../../crates/moon-protocol/bindings/LocalRookRequest';
	import { ipc } from '../ipc';
	import { workspace } from '../state.svelte';

	let { folder }: { folder: string } = $props();
	const modes = {
		ask: ['Ask', 'Ask about the saved code in this project'],
		search: ['Search', 'Describe a feature or enter a symbol'],
		graph: ['Graph', 'Enter an exact function name'],
		repair: ['Repair', 'Describe the failing behavior and expected result'],
	} as const;
	type Mode = keyof typeof modes;
	const choices = Object.keys(modes) as Mode[];
	let dialog: HTMLDialogElement;
	let input: HTMLTextAreaElement;
	let mode = $state<Mode>('ask');
	let query = $state('');
	let tests = $state('');
	let busy = $state(false);
	let reply = $state<LocalRookReply | null>(null);
	let error = $state('');
	const dirty = $derived(workspace.openFiles.some((file) => file.isDirty));
	const paths = $derived(
		tests
			.split('\n')
			.map((s) => s.trim())
			.filter(Boolean),
	);
	const blocked = $derived(busy || !query.trim() || (mode === 'repair' && (!paths.length || dirty)));

	function clear() {
		reply = null;
		error = '';
	}

	async function run(request: LocalRookRequest) {
		if (busy || folder !== workspace.activeFolderPath) {
			return;
		}
		busy = true;
		error = '';
		if (request.action !== 'apply') {
			reply = null;
		}
		try {
			reply = await ipc.coder.localRook(folder, request);
		} catch (e) {
			error = typeof e === 'object' && e && 'message' in e ? String(e.message) : String(e);
		} finally {
			busy = false;
		}
	}

	function submit() {
		if (blocked) {
			return;
		}
		void run(mode === 'repair' ? { action: mode, query, tests: paths } : { action: mode, query });
	}
</script>

<button
	class="launcher"
	title="Local Rook"
	aria-label="Local Rook"
	aria-haspopup="dialog"
	onclick={() => {
		dialog.showModal();
		input.focus();
	}}
>
	<svg
		width="16"
		height="16"
		viewBox="0 0 24 24"
		fill="none"
		stroke="currentColor"
		stroke-width="1.8"
		stroke-linejoin="round"
		aria-hidden="true"
	>
		<path d="M5 3h3v4h3V3h2v4h3V3h3v7l-3 2 1 6H7l1-6-3-2zM5 21h14M8 12h8" />
	</svg>
</button>

<dialog bind:this={dialog} aria-label="Local Rook">
	<header>
		<strong>Local Rook</strong>
		<span title={folder}>{folder}</span>
		<button type="button" onclick={() => dialog.close()}>Close</button>
	</header>
	<div class="modes">
		{#each choices as key (key)}
			<button
				aria-pressed={mode === key}
				disabled={busy}
				onclick={() => {
					mode = key;
					clear();
					input.focus();
				}}>{modes[key][0]}</button
			>
		{/each}
	</div>
	<form
		onsubmit={(e) => {
			e.preventDefault();
			submit();
		}}
	>
		<textarea
			bind:this={input}
			bind:value={query}
			disabled={busy}
			oninput={clear}
			aria-label={modes[mode][1]}
			placeholder={modes[mode][1]}
			rows="3"
			onkeydown={(e) => {
				if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
					e.preventDefault();
					submit();
				}
			}}
		></textarea>
		{#if mode === 'repair'}
			<label
				>Python unittest or Node test files, one relative path per line
				<textarea rows="2" placeholder="tests/test_cart.py" bind:value={tests} oninput={clear} disabled={busy}
				></textarea>
			</label>
		{/if}
		<div class="row">
			<span role="status">
				{#if busy}Working locally. The first index can take several minutes.
				{:else if mode === 'repair' && dirty}Save your open files before repairing or applying.
				{:else if mode === 'repair'}Up to three attempts. Review changes before applying.
				{:else if mode === 'ask'}Dory · One question at a time · Saved files only
				{:else}Tracked files · Local search{/if}
			</span>
			<button type="submit" class="primary" disabled={blocked}>{modes[mode][0]}</button>
		</div>
	</form>
	{#if error}<p role="alert">{error}</p>{/if}
	{#if reply}
		<section aria-label="Result">
			<pre>{reply.text}</pre>
			{#if reply.diff}
				<pre class="patch">{#each reply.diff.split('\n') as line, i (i)}<span
							class:add={line.startsWith('+')}
							class:remove={line.startsWith('-')}>{line}{'\n'}</span
						>{/each}</pre>
			{/if}
		</section>
		{#if reply.ticket && reply.diff}
			<div class="row review">
				<button disabled={busy} onclick={clear}>Discard</button>
				<button
					class="primary"
					disabled={busy || dirty}
					onclick={() => {
						if (reply?.ticket && !dirty) {
							void run({ action: 'apply', ticket: reply.ticket });
						}
					}}>Apply tested patch</button
				>
			</div>
		{/if}
	{/if}
</dialog>

<style>
	button {
		border: 0;
		color: var(--m-fg-muted);
		background: transparent;
		cursor: pointer;
		border-radius: var(--m-radius-md);
		padding: 5px 10px;
		font: inherit;
	}
	.launcher {
		display: grid;
		place-items: center;
		width: 32px;
		height: 26px;
		padding: 0;
		flex: none;
	}
	button:hover:not(:disabled),
	button[aria-pressed='true'] {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	button.primary {
		background: var(--m-accent);
		color: var(--m-bg);
		font-weight: 600;
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	dialog {
		width: min(720px, 90vw);
		max-height: 86vh;
		padding: 0;
		border: 1px solid var(--m-border);
		background: var(--m-bg);
		color: var(--m-fg);
		font-size: 13px;
		border-radius: 10px;
		box-shadow: 0 18px 60px #0005;
		margin: auto;
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
	}
	dialog::backdrop {
		background: #0006;
	}
	header,
	.row,
	.modes {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	header {
		padding: 10px 16px;
		border-bottom: 1px solid var(--m-border);
	}
	header span,
	.row span,
	label {
		color: var(--m-fg-muted);
		font-size: 12px;
	}
	header span {
		flex: 1;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.modes {
		padding: 12px 16px 0;
		gap: 3px;
	}
	form {
		padding: 12px 16px;
		display: grid;
		gap: 10px;
	}
	label {
		display: grid;
		gap: 6px;
	}
	textarea {
		resize: vertical;
		width: 100%;
		box-sizing: border-box;
		border: 1px solid var(--m-border);
		padding: 10px;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
		color: inherit;
		font: inherit;
		line-height: 1.5;
	}
	textarea:focus,
	button:focus-visible {
		outline: 1px solid var(--m-accent);
	}
	.row {
		justify-content: space-between;
	}
	section {
		overflow: auto;
		padding: 16px;
		border-top: 1px solid var(--m-border);
		user-select: text;
	}
	pre {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		font: 12px/1.6 monospace;
	}
	.patch {
		padding: 12px;
		margin-top: 12px;
		background: var(--m-bg-2);
	}
	.add {
		color: var(--m-success);
	}
	.remove,
	p {
		color: var(--m-danger);
	}
	p {
		margin: 0 16px 12px;
		overflow-wrap: anywhere;
	}
	.review {
		padding: 10px 16px;
		border-top: 1px solid var(--m-border);
	}
</style>
