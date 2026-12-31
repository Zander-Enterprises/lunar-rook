<script lang="ts">
	// The Sessions screen (ADR 0187): what needs the owner, every session of the
	// open workspaces, the log, and Canopy's chat beside them.
	import { happenings, type Machine } from '../rook-assistant';
	import CanopyChat from './CanopyChat.svelte';
	import CanopyPermissions from './CanopyPermissions.svelte';
	import RookAssistant from './RookAssistant.svelte';

	let machines = $state.raw<Machine[]>([]);
	const log = $derived(happenings(machines));
</script>

<main class="screen">
	<div class="work">
		<CanopyPermissions onNotices />
		<RookAssistant page onload={(loaded) => (machines = loaded)} />
		<section class="log" aria-label="What happened">
			<h2>What happened</h2>
			<ul>
				{#each log as line (line.key)}
					<li class:failed={line.kind === 'failure'}>
						<time datetime={new Date(line.at_ms).toISOString()}>{new Date(line.at_ms).toLocaleString()}</time>
						<span class="who">{line.workspace} / {line.title}</span>
						<span>{line.text}</span>
					</li>
				{:else}
					<li>Nothing yet.</li>
				{/each}
			</ul>
		</section>
	</div>
	<CanopyChat />
</main>

<style>
	/* Over the other screens, like Notes. */
	.screen {
		position: fixed;
		inset: var(--m-nav-height) 0 24px;
		z-index: 20;
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(260px, 420px);
		grid-template-rows: minmax(0, 1fr);
		background: var(--m-bg);
		font-size: var(--m-text-md);
	}
	.work {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		min-height: 0;
		padding: var(--m-space-3);
	}
	.log {
		display: flex;
		flex-direction: column;
		max-height: 30%;
		min-height: 80px;
		border-top: 1px solid var(--m-border);
	}
	h2 {
		margin: var(--m-space-2) 0;
		font-size: var(--m-text-md);
	}
	ul {
		margin: 0;
		padding: 0;
		overflow: auto;
		list-style: none;
	}
	li {
		display: flex;
		gap: var(--m-space-2);
		padding: 2px 0;
		color: var(--m-fg-muted);
		overflow-wrap: anywhere;
	}
	time,
	.who {
		flex: none;
	}
	.who {
		max-width: 30%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--m-fg);
	}
	.failed {
		color: var(--m-danger);
	}
</style>
