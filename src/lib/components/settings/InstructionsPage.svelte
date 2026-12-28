<script lang="ts">
	// The user's own lines in the system prompt of every chat in this workspace.
	import { onMount } from 'svelte';
	import { coder } from '../../coder.svelte';
	import { formatError } from '../../protocol';
	import { workspace } from '../../state.svelte';

	let text = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const saved = $derived(coder.workspaceInstructions);
	const isChanged = $derived(saved !== null && text.trim() !== saved);

	onMount(async () => {
		await coder.loadWorkspaceInstructions();
		text = coder.workspaceInstructions ?? '';
	});

	async function save(): Promise<void> {
		busy = true;
		error = null;
		try {
			await coder.saveWorkspaceInstructions(text);
		} catch (err) {
			error = formatError(err);
		} finally {
			busy = false;
		}
	}
</script>

<div class="page-head">
	<div>
		<h3>Instructions</h3>
		<p class="hint">
			Every chat in {workspace.workspaceName ?? 'this workspace'} follows these, after the project's own
			<code>AGENTS.md</code>.
		</p>
	</div>
	<button type="button" class="primary" disabled={busy || !isChanged} onclick={() => void save()}>
		{isChanged ? 'Save' : 'Saved'}
	</button>
</div>
<textarea
	bind:value={text}
	rows="16"
	placeholder="Keep PR descriptions short."
	aria-label="Instructions"
	spellcheck="false"
	disabled={saved === null}
></textarea>
{#if error !== null}
	<p class="error" role="alert">{error}</p>
{/if}
