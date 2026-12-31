<script lang="ts">
	// The workspaces whose chats without a project may use cloud models, and
	// taking that back (ADR 0184). A yes itself is only given on the card in a chat.
	import { onMount } from 'svelte';
	import { ipc } from '../../ipc';
	import { formatError } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';

	let workspaces = $state<string[]>([]);
	let error = $state<string | null>(null);

	onMount(() => void load(ipc.coder.cloudWorkspaces()));

	async function load(answer: Promise<string[]>): Promise<void> {
		error = null;
		try {
			workspaces = await answer;
		} catch (err) {
			error = formatError(err);
		}
	}
</script>

{#if workspaces.length > 0 || error !== null}
	<section aria-label="Chats without a project allowed for cloud models">
		<h4>Chats without a project allowed for cloud models</h4>
		{#if error !== null}
			<p class="error" role="alert">{error}</p>
		{/if}
		<div class="rows">
			{#each workspaces as name (name)}
				<div class="row">
					<span class="name">{name}</span>
					<span class="detail">Its chats without a project</span>
					<button
						type="button"
						class="quiet icon"
						title="Ask again for {name}"
						aria-label="Ask again for {name}"
						onclick={() => void load(ipc.coder.forgetCloudWorkspace(name))}
					>
						<CloseIcon size={13} />
					</button>
				</div>
			{/each}
		</div>
	</section>
{/if}
