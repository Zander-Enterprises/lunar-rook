<script lang="ts">
	// What the next commit holds, above the chat, and attaching it to a message.
	import { screen } from '../screen.svelte';
	import { workspace } from '../state.svelte';
	import { coder } from '../coder.svelte';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';

	const paths = $derived(workspace.scmFilterPaths);
	const selection = $derived(workspace.gitSelection);
	const included = $derived(paths.filter((p) => selection.get(p) !== null));
	let loading = $state(false);
	async function attach() {
		const folder = workspace.activeFolderPath;
		if (!folder || loading) {
			return;
		}
		const session = coder.currentSession;
		loading = true;
		try {
			const text = await ipc.fs.gitSelectedPatch(folder, selection.picks(paths));
			if (session !== coder.currentSession || folder !== workspace.activeFolderPath) {
				return;
			}
			if (!text) {
				workspace.flash('No selected changes.');
				return;
			}
			coder.addAttachmentFromTerminal({ label: 'git-diff', text, streamId: null });
		} catch (error) {
			workspace.flash(formatError(error));
		} finally {
			loading = false;
		}
	}
</script>

{#if screen.current === 'editor' && workspace.scmFilterOn && workspace.sidePanelVisible && workspace.canSelectChanges && paths.length}
	<details>
		<summary>Next commit · {included.length} of {paths.length} files</summary>
		<div>
			{#each included as path (path)}
				{@const partial = selection.get(path)}
				<button
					title={path}
					onclick={() => {
						workspace.setDiffMode(path, true);
						void workspace.openFile(path);
					}}
				>
					<span>{path}</span>
					{#if partial}<small>{partial.ids.size}/{partial.review.rows.filter((l) => l.kind !== ' ').length} lines</small
						>{/if}
				</button>
			{/each}
		</div>
		<button
			class="attach"
			title="Attach a snapshot up to 64 kB to your draft"
			disabled={loading || !included.length}
			onclick={attach}>{loading ? 'Preparing diff…' : 'Attach selected diff'}</button
		>
	</details>
{/if}

<style>
	details {
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		margin: 4px 12px;
		font-size: var(--m-text-sm);
	}
	summary {
		padding: 8px 10px;
		cursor: pointer;
	}
	div {
		max-height: 130px;
		overflow: auto;
	}
	button {
		cursor: pointer;
		background: none;
		display: flex;
		gap: 6px;
		width: 100%;
		border: 0;
		border-top: 1px solid var(--m-border);
		font: inherit;
		color: inherit;
		padding: 7px 10px;
	}
	button:hover {
		background: var(--m-bg-2);
	}
	span {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		text-align: left;
	}
	small {
		color: var(--m-fg-muted);
	}
	.attach {
		justify-content: center;
	}
	button:disabled {
		opacity: 0.5;
	}
</style>
