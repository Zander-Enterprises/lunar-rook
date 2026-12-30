<script lang="ts">
	// How agents used this project's graph, in the Graph tab (ADR 0173).
	import { onMount } from 'svelte';
	import type { GraphUsage } from '../../../crates/moon-protocol/bindings/GraphUsage';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';

	let { folder }: { folder: string } = $props();

	/** Counts change while the tab is open. */
	const EVERY_MS = 3000;

	let usage = $state.raw<GraphUsage | null>(null);
	let error = $state<string | null>(null);

	const isUnused = $derived(usage !== null && Object.values(usage).every((count) => count === 0));
	const rows = $derived<[string, number][]>(
		usage === null
			? []
			: [
					['Lookups answered', usage.answered],
					['…with no “used by”', usage.without_used_by],
					['Lookups with no match', usage.empty],
					['Lookups failed', usage.failed],
					['Answer tokens (estimate)', usage.answer_tokens],
					['Named files then opened', usage.followed],
					['Searches', usage.searches],
					['File reads', usage.reads],
				],
	);

	async function load(): Promise<void> {
		try {
			usage = await ipc.graph.usage(folder);
			error = null;
		} catch (err) {
			error = formatError(err);
		}
	}

	onMount(() => {
		void load();
		const timer = setInterval(() => void load(), EVERY_MS);
		return () => clearInterval(timer);
	});
</script>

<section aria-label="Agent use">
	<h4>Agent use</h4>
	{#if error !== null}
		<p role="alert">{error}</p>
	{:else if isUnused}
		<p>Nothing counted yet.</p>
	{:else}
		<dl>
			{#each rows as [label, count] (label)}
				<dt>{label}</dt>
				<dd>{count.toLocaleString()}</dd>
			{/each}
		</dl>
	{/if}
	<p class="limit">Searches and file reads made with shell commands are not counted.</p>
</section>

<style>
	section {
		box-sizing: border-box;
		width: 100%;
		margin-top: var(--m-space-2);
		padding: 3px 8px;
		border-radius: var(--m-radius-md);
		/* Readable over the dots. */
		background: color-mix(in srgb, var(--m-bg) 75%, transparent);
		text-align: left;
	}
	h4,
	p,
	dl,
	dd {
		margin: 0;
	}
	h4 {
		font-weight: 500;
	}
	p,
	dt {
		color: var(--m-fg-muted);
	}
	.limit {
		margin-top: var(--m-space-2);
	}
	[role='alert'] {
		color: var(--m-danger);
		overflow-wrap: anywhere;
	}
	dl {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: 1px var(--m-space-2);
	}
	dd {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
</style>
