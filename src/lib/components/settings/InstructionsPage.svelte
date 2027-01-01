<script lang="ts">
	// What every chat is told before the user asks anything: the instructions for
	// all projects (ADR 0162), and more of the user's own for this workspace.
	import { onMount } from 'svelte';
	import { coder } from '../../coder.svelte';
	import { ipc } from '../../ipc';
	import { formatError, type BaseInstructions } from '../../protocol';
	import { workspace } from '../../state.svelte';
	import { reportUnsaved } from './unsaved';

	let base = $state.raw<BaseInstructions | null>(null);
	let baseText = $state('');
	let workspaceText = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const saved = $derived(coder.workspaceInstructions);
	const isBaseChanged = $derived(base !== null && baseText.trim() !== base.text.trim());
	const isWorkspaceChanged = $derived(saved !== null && workspaceText.trim() !== saved);
	const isChanged = $derived(isBaseChanged || isWorkspaceChanged);
	reportUnsaved(() => isChanged);

	onMount(() => {
		void run(async () => {
			await coder.loadWorkspaceInstructions();
			workspaceText = coder.workspaceInstructions ?? '';
			showBase(await ipc.coder.getBaseInstructions());
		});
	});

	function showBase(now: BaseInstructions): void {
		base = now;
		baseText = now.text;
	}

	async function run(work: () => Promise<void>): Promise<void> {
		busy = true;
		error = null;
		try {
			await work();
		} catch (err) {
			error = formatError(err);
		} finally {
			busy = false;
		}
	}

	function save(): Promise<void> {
		return run(async () => {
			if (isWorkspaceChanged) {
				await coder.saveWorkspaceInstructions(workspaceText);
			}
			if (isBaseChanged) {
				showBase(await ipc.coder.setBaseInstructions(baseText));
			}
		});
	}
</script>

<div class="page-head">
	<div>
		<h3>Instructions</h3>
		<p class="hint">What every chat follows. A project's own <code>AGENTS.md</code> comes before the base.</p>
	</div>
	<button type="button" class="primary" disabled={busy || !isChanged} onclick={() => void save()}>
		{isChanged ? 'Save' : 'Saved'}
	</button>
</div>
{#if error !== null}
	<p class="error" role="alert">{error}</p>
{/if}
<section aria-label="Base">
	<div class="page-head">
		<div>
			<h4>Base, for every project</h4>
			<p class="hint">
				{base?.is_shipped === false
					? 'Your own version.'
					: 'The Agent Bible, which comes with Rook. Change what you like.'}
			</p>
		</div>
		{#if base?.is_shipped === false}
			<button
				type="button"
				disabled={busy}
				onclick={() => void run(async () => showBase(await ipc.coder.setBaseInstructions(null)))}>Back to Rook's</button
			>
		{/if}
	</div>
	<textarea bind:value={baseText} rows="12" aria-label="Base instructions" spellcheck="false" disabled={base === null}
	></textarea>
</section>
<section aria-label="Added for this workspace">
	<h4>Added for {workspace.workspaceName ?? 'this workspace'}</h4>
	<textarea
		bind:value={workspaceText}
		rows="6"
		placeholder="Keep PR descriptions short."
		aria-label="Instructions for this workspace"
		spellcheck="false"
		disabled={saved === null}
	></textarea>
</section>
