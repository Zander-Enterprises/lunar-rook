<script lang="ts">
	import { normalizeBrowserUrl, openInIdeBrowser } from '../browserOpen';
	import { palette } from '../commands.svelte';
	import { formatError } from '../protocol';
	import { workspace } from '../state.svelte';
	import { workspacePicker } from '../workspacePicker.svelte';
	import { workspaceCreate } from '../workspaceCreate.svelte';

	type Props = {
		onPickFolder: () => void | Promise<void>;
	};
	let { onPickFolder }: Props = $props();

	// Shortcut hints adapt to the platform — `⌘` on macOS,
	// `Ctrl` everywhere else. Plain string compare against the
	// UA is the cheapest reliable signal in a webview.
	const isMac =
		typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/.test(navigator.platform || navigator.userAgent);
	const mod = isMac ? '⌘' : 'Ctrl';

	// With folders bound this is just the "no file open" pane.
	const hasFolders = $derived((workspace.workspace?.folders.length ?? 0) > 0);

	let browserUrl = $state('');

	function openBrowserTab(event: SubmitEvent): void {
		event.preventDefault();
		const url = normalizeBrowserUrl(browserUrl);
		if (url === null) {
			workspace.flash('Enter an http(s) address, e.g. localhost:5173');
			return;
		}
		openInIdeBrowser(url).then(
			() => {
				browserUrl = '';
			},
			(err: unknown) => workspace.flash(`Couldn't open the tab: ${formatError(err)}`),
		);
	}
</script>

<div class="welcome">
	<div class="card">
		<div class="rook-mark" aria-hidden="true"></div>
		<h1>{workspace.workspaceName ?? 'Rook IDE'}</h1>
		{#if hasFolders}
			<p class="subtitle">No file open.</p>
			<form class="browser-open" onsubmit={openBrowserTab}>
				<input
					type="text"
					placeholder="localhost:5173 or any URL"
					aria-label="Address to open in a browser tab"
					spellcheck="false"
					bind:value={browserUrl}
				/>
				<button type="submit" class="primary">Open in browser tab</button>
			</form>
		{:else}
			<p class="subtitle">This workspace is empty. Open a folder to begin.</p>
			<div class="actions">
				<button class="primary" onclick={() => void onPickFolder()}>Add folder…</button>
			</div>
		{/if}
		<div class="shortcuts" aria-label="Workspace shortcuts">
			{#if hasFolders}
				<div class="shortcut">
					<kbd>{mod}+P</kbd>
					<button type="button" class="link" onclick={() => palette.show('files')}>Go to file</button>
				</div>
			{/if}
			<div class="shortcut">
				<kbd>{mod}+Shift+O</kbd>
				<button type="button" class="link" onclick={() => void workspacePicker.open()}>Switch workspace</button>
			</div>
			<div class="shortcut">
				<kbd>{mod}+Shift+N</kbd>
				<button type="button" class="link" onclick={() => workspaceCreate.open()}>New workspace</button>
			</div>
			<div class="shortcut">
				<kbd>{mod}+Shift+A</kbd>
				<span class="link-static">Add folder to this workspace</span>
			</div>
		</div>
	</div>
</div>

<style>
	.welcome {
		container-type: inline-size;
		flex: 1;
		display: flex;
		min-width: 0;
		min-height: 0;
		overflow: auto;
		padding: 24px 12px;
	}
	.card {
		text-align: center;
		margin: auto;
		width: min(400px, 100%);
		min-width: 0;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--m-space-3);
	}
	.rook-mark {
		max-width: 100%;
	}
	h1 {
		margin: 0;
		font-size: 30px;
		font-weight: 530;
		line-height: 1.08;
		letter-spacing: -0.05em;
		overflow-wrap: anywhere;
	}
	.subtitle {
		margin: 0;
		color: var(--m-fg-muted);
		font-size: var(--m-text-prose);
		letter-spacing: -0.024em;
		line-height: 1.5;
	}
	.actions {
		display: flex;
		gap: var(--m-space-2);
		margin-top: var(--m-space-2);
	}
	.browser-open {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--m-space-2);
		width: 100%;
		margin-top: var(--m-space-2);
	}
	.browser-open input {
		flex: 1 1 150px;
		min-width: 0;
		font: inherit;
		font-size: var(--m-text-md);
		color: var(--m-fg);
		background: var(--m-bg-2);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-pill);
		padding: 0 var(--m-space-3);
		height: 36px;
	}
	.browser-open input:focus {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
	.primary {
		background: var(--m-accent);
		color: var(--m-bg);
		font-weight: 560;
		letter-spacing: -0.02em;
		border-radius: var(--m-radius-pill);
		padding: 0 var(--m-space-4);
		border: 0;
		font-family: inherit;
		cursor: pointer;
		height: 36px;
		font-size: var(--m-text-md);
	}
	.primary:hover {
		background: var(--m-accent-strong);
	}
	.shortcuts {
		display: flex;
		flex-direction: column;
		align-items: stretch;
		gap: 1px;
		font-size: var(--m-text-sm);
		color: var(--m-fg-muted);
		margin-top: var(--m-space-4);
		width: min(316px, 100%);
		border-top: 1px solid var(--m-border);
		padding-top: var(--m-space-3);
	}
	.shortcut {
		display: flex;
		align-items: center;
		gap: var(--m-space-3);
		padding: 0 var(--m-space-2);
		border-radius: var(--m-radius-md);
		min-height: 32px;
	}
	.shortcut:has(button:hover) {
		background: var(--m-wash-hover);
	}
	kbd {
		font-family: var(--m-font-mono);
		font-size: var(--m-text-xs);
		background: var(--m-bg-1);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-sm);
		padding: 2px 6px;
		color: var(--m-fg-muted);
		white-space: nowrap;
		text-align: right;
		order: 1;
	}
	.link,
	.link-static {
		letter-spacing: -0.016em;
		overflow-wrap: anywhere;
	}
	.link {
		flex: 1;
		text-align: left;
		background: transparent;
		border: 0;
		color: var(--m-fg-muted);
		font-family: inherit;
		font-size: var(--m-text-sm);
		cursor: pointer;
		padding: 0;
	}
	.link:hover {
		background: transparent;
		color: var(--m-accent);
	}
	.link-static {
		flex: 1;
		text-align: left;
		color: var(--m-fg-muted);
	}
	@container (max-width: 320px) {
		.card {
			gap: var(--m-space-2);
		}
		.rook-mark {
			width: 120px;
		}
		h1 {
			font-size: 24px;
		}
		.shortcuts {
			margin-top: var(--m-space-2);
			padding-top: var(--m-space-2);
		}
		.shortcut {
			min-height: var(--m-row-h);
		}
	}
	@container (max-width: 245px) {
		.shortcut {
			flex-direction: column;
			gap: var(--m-space-1);
			padding: var(--m-space-1) 0;
		}
		.link,
		.link-static {
			text-align: center;
		}
	}
</style>
