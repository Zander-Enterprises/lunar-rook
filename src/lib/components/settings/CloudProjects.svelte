<script lang="ts">
	// The projects whose text may go to cloud models, and taking that back
	// (ADR 0154). A yes itself is only given on the card in a chat.
	import { onMount } from 'svelte';
	import { ipc } from '../../ipc';
	import { formatError } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';

	let projects = $state<string[]>([]);
	let error = $state<string | null>(null);

	onMount(() => void load(ipc.coder.cloudProjects()));

	async function load(answer: Promise<string[]>): Promise<void> {
		error = null;
		try {
			projects = await answer;
		} catch (err) {
			error = formatError(err);
		}
	}

	const nameOf = (project: string): string => project.split(/[/\\]/).findLast((part) => part !== '') ?? project;
</script>

{#if projects.length > 0 || error !== null}
	<section aria-label="Projects allowed for cloud models">
		<h4>Projects allowed for cloud models</h4>
		{#if error !== null}
			<p class="error" role="alert">{error}</p>
		{/if}
		<div class="rows">
			{#each projects as project (project)}
				<div class="row" title={project}>
					<span class="name">{nameOf(project)}</span>
					<span class="detail">{project}</span>
					<button
						type="button"
						class="quiet icon"
						title="Ask again for {nameOf(project)}"
						aria-label="Ask again for {nameOf(project)}"
						onclick={() => void load(ipc.coder.forgetCloudProject(project))}
					>
						<CloseIcon size={13} />
					</button>
				</div>
			{/each}
		</div>
	</section>
{/if}
