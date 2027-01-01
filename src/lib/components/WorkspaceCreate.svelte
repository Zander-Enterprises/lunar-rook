<script lang="ts">
	import { workspaceCreate } from '../workspaceCreate.svelte';
	import WorkspaceColorField from './WorkspaceColorField.svelte';

	// Creating goes on without the dialog, so closing it would only hide that.
	function dismiss() {
		if (!workspaceCreate.busy) {
			workspaceCreate.close();
		}
	}

	function onKeydown(event: KeyboardEvent) {
		if (event.key === 'Escape') {
			event.preventDefault();
			dismiss();
			return;
		}
		// Enter on the colour controls is theirs.
		const isInName = event.target instanceof HTMLInputElement && event.target.type === 'text';
		if (event.key === 'Enter' && !event.shiftKey && !event.ctrlKey && isInName) {
			event.preventDefault();
			void workspaceCreate.submit();
		}
	}

	function focusOnMount(node: HTMLInputElement) {
		queueMicrotask(() => node.focus());
	}
</script>

{#if workspaceCreate.visible}
	<div
		class="backdrop"
		role="presentation"
		onclick={dismiss}
		onkeydown={(e) => {
			if (e.key === 'Escape') {
				dismiss();
			}
		}}
		tabindex="-1"
	>
		<div
			class="modal"
			role="dialog"
			aria-modal="true"
			aria-labelledby="workspace-create-title"
			onclick={(e) => e.stopPropagation()}
			onkeydown={onKeydown}
			tabindex="-1"
		>
			<h2 id="workspace-create-title">New workspace</h2>
			<p class="hint">Each workspace opens in its own window with its own folders.</p>
			<input
				type="text"
				placeholder="e.g. My projects"
				bind:value={workspaceCreate.name}
				disabled={workspaceCreate.busy}
				use:focusOnMount
				autocomplete="off"
				spellcheck="false"
			/>
			<WorkspaceColorField
				value={workspaceCreate.color}
				disabled={workspaceCreate.busy}
				onpick={(color) => (workspaceCreate.color = color)}
			/>
			{#if workspaceCreate.error}
				<p class="error" role="alert">{workspaceCreate.error}</p>
			{/if}
			<div class="actions">
				<button type="button" class="ghost" onclick={dismiss} disabled={workspaceCreate.busy}>Cancel</button>
				<button
					type="button"
					class="primary"
					onclick={() => void workspaceCreate.submit()}
					disabled={workspaceCreate.busy}
				>
					{workspaceCreate.busy ? 'Creating…' : 'Create'}
				</button>
			</div>
		</div>
	</div>
{/if}

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.45);
		display: flex;
		align-items: flex-start;
		justify-content: center;
		padding-top: 12vh;
		z-index: 50;
	}
	.modal {
		background: var(--m-bg-1);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-lg);
		box-shadow: var(--m-shadow-pop);
		padding: 20px 22px;
		width: min(440px, 92vw);
		display: flex;
		flex-direction: column;
		gap: 12px;
		color: var(--m-fg);
	}
	h2 {
		margin: 0;
		font-size: 16px;
		font-weight: 530;
		line-height: 1.08;
		letter-spacing: -0.045em;
	}
	.hint {
		letter-spacing: -0.024em;
		line-height: 1.5;
		margin: 0;
		font-size: 13px;
		color: var(--m-fg-muted);
	}
	input[type='text'] {
		background: var(--m-bg-2);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		padding: 8px 10px;
		font-size: 13px;
		color: var(--m-fg);
		font-family: inherit;
	}
	input[type='text']:focus {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
	.error {
		margin: 0;
		font-size: 13px;
		color: var(--m-danger);
	}
	.actions {
		display: flex;
		gap: 8px;
		justify-content: flex-end;
		margin-top: 4px;
	}
	button {
		font-size: 13px;
		padding: 6px 12px;
		border-radius: var(--m-radius-pill);
		border: 1px solid transparent;
		font-family: inherit;
		cursor: pointer;
	}
	button:disabled {
		opacity: 0.55;
		cursor: progress;
	}
	.ghost {
		background: transparent;
		border-color: var(--m-border);
		color: var(--m-fg-muted);
	}
	.ghost:hover:not(:disabled) {
		background: var(--m-bg-2);
		color: var(--m-fg);
	}
	.primary {
		background: var(--m-accent);
		color: var(--m-bg);
		font-weight: 560;
	}
	.primary:hover:not(:disabled) {
		background: var(--m-accent-strong);
	}
</style>
