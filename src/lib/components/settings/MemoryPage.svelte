<script lang="ts">
	// What the user asked to have remembered, and deleting it (ADR 0155).
	import { onMount } from 'svelte';
	import { ipc } from '../../ipc';
	import { formatError, type MemoryNote } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';

	let notes = $state<MemoryNote[] | null>(null);
	let error = $state<string | null>(null);

	onMount(() => void load(ipc.coder.listNotes()));

	async function load(answer: Promise<MemoryNote[]>): Promise<void> {
		error = null;
		try {
			notes = await answer;
		} catch (err) {
			error = formatError(err);
		}
	}

	const nameOf = (project: string): string => project.split(/[/\\]/).findLast((part) => part !== '') ?? project;
</script>

<div class="page-head">
	<div>
		<h3>Memory</h3>
		<p class="hint">
			Begin a message with “Remember that …” to add a note. Later chats of that project know it. Said in a chat without
			a project, it counts everywhere.
		</p>
	</div>
</div>

{#if error !== null}
	<p class="error" role="alert">{error}</p>
{/if}
<div class="rows">
	{#each notes ?? [] as note (note.id)}
		<div class="row" title={note.text}>
			<span class="name">{note.text}</span>
			<span class="detail" title={note.project ?? undefined}>
				{note.project === null ? 'Everywhere' : nameOf(note.project)}
			</span>
			<button
				type="button"
				class="quiet icon"
				title="Delete this note"
				aria-label="Delete: {note.text}"
				onclick={() => void load(ipc.coder.forgetNote(note.id))}
			>
				<CloseIcon size={13} />
			</button>
		</div>
	{:else}
		{#if notes !== null}
			<div class="row"><span class="name hint">Nothing remembered yet.</span></div>
		{/if}
	{/each}
</div>
