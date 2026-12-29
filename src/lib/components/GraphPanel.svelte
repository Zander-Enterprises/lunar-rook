<script module lang="ts">
	// Rejoin an in-flight build when the user returns from Files or Git.
	const builds = new Map<string, Promise<CodeGraph | null>>();
</script>

<script lang="ts">
	import { onMount } from 'svelte';
	import type { CodeGraph } from '../../../crates/moon-protocol/bindings/CodeGraph';
	import type { CodeGraphUpdate } from '../../../crates/moon-protocol/bindings/CodeGraphUpdate';
	import type { CodeNode } from '../../../crates/moon-protocol/bindings/CodeNode';
	import { neighbors, sourcePosition } from '../codeGraph';
	import { coder } from '../coder.svelte';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';
	import { workspace } from '../state.svelte';
	import { subscribe } from '../transport';

	let { folder }: { folder: string } = $props();
	let graph = $state.raw<CodeGraph | null>(null);
	let selected = $state.raw<CodeNode>();
	let history = $state.raw<CodeNode[]>([]);
	let query = $state('');
	let busy = $state<'loading' | 'building' | null>('loading');
	let error = $state('');
	let saving = $state(false);
	let expanded = $state<'Incoming' | 'Outgoing' | null>(null);
	const server = $derived(coder.mcpServers?.find((row) => row.id === 'graphify'));
	const term = $derived(query.trim().toLowerCase());
	const matches = $derived(
		graph?.nodes.filter(
			(node) => node.label.toLowerCase().includes(term) || node.source_file?.toLowerCase().includes(term),
		) ?? [],
	);
	const edges = $derived(graph && selected ? neighbors(graph, selected.id) : null);
	const source = $derived(selected && sourcePosition(selected, workspace.paths));

	let reload = false;
	onMount(() => {
		void coder.loadMcpServers();
		let mounted = true;
		const stop = subscribe('graph:updated', (update: CodeGraphUpdate) => {
			if (!mounted || update.folder !== folder) {
				return;
			}
			if (update.error) {
				error = update.error;
				return;
			}
			if (busy) {
				reload = true;
				return;
			}
			void load(false);
		});
		void stop.then(
			() => {
				if (mounted) {
					void load(false);
				}
			},
			(err: unknown) => {
				error = formatError(err);
				busy = null;
			},
		);
		return () => {
			mounted = false;
			void stop.then(
				(unsubscribe) => unsubscribe(),
				() => {},
			);
		};
	});

	async function load(build: boolean) {
		const pending = builds.get(folder);
		busy = build || pending ? 'building' : 'loading';
		error = '';
		try {
			const request = pending ?? ipc.fs.codeGraph(folder, build);
			if (build && !pending) {
				builds.set(folder, request);
			}
			graph = await request;
			selected =
				graph?.nodes.find((node) => node.id === selected?.id) ??
				graph?.nodes.find((node) => node.source_file === workspace.activePath) ??
				graph?.nodes[0];
			const nodes = new Map(graph?.nodes.map((node) => [node.id, node]));
			history = history.flatMap((node) => nodes.get(node.id) ?? []);
		} catch (err) {
			error = formatError(err);
		} finally {
			if (build && !pending) {
				builds.delete(folder);
			}
			busy = null;
			if (reload) {
				reload = false;
				void load(false);
			}
		}
	}

	async function toggle(enabled: boolean) {
		saving = true;
		error = '';
		try {
			await coder.setMcpEnabled('graphify', enabled);
		} catch (err) {
			error = formatError(err);
		} finally {
			saving = false;
		}
	}

	function focusNode(node: CodeNode) {
		if (selected && selected.id !== node.id) {
			history = [...history, selected];
		}
		expanded = null;
		selected = node;
		query = '';
	}
</script>

<section aria-label="Code graph">
	<header>
		<span aria-live="polite"
			>{busy === 'loading'
				? 'Loading…'
				: busy === 'building'
					? 'Indexing…'
					: graph
						? `${graph.nodes.length.toLocaleString()} nodes`
						: 'Code graph'}</span
		>
		<button disabled={busy !== null} onclick={() => void load(true)}>{graph ? 'Rebuild' : 'Build graph'}</button>
	</header>
	{#if server}
		<label
			><input
				type="checkbox"
				checked={server.enabled}
				disabled={saving}
				onchange={(e) => void toggle(e.currentTarget.checked)}
			/>Auto-update and use in agents</label
		>
	{/if}
	{#if error}
		<p role="alert">{error}</p>
	{/if}
	{#if !graph && busy !== 'loading'}
		<p>
			Map symbols and dependencies in this project. Graphify runs locally with uvx and writes to graphify-out/. The
			first build downloads the tool.
		</p>
	{:else if graph}
		<input type="search" placeholder="Find a symbol or file" aria-label="Find a symbol or file" bind:value={query} />
		{#if term}
			<div class="scroll">
				<p>{matches.length > 100 ? 'First 100 of ' : ''}{matches.length} results</p>
				{#each matches.slice(0, 100) as node}
					<button class="row" onclick={() => focusNode(node)}
						><span>{node.label}</span><small>{node.source_file}</small></button
					>
				{/each}
			</div>
		{:else if selected && edges}
			{#key selected.id}
				<div class="scroll">
					{#if history.length}
						<button
							onclick={() => {
								expanded = null;
								selected = history.at(-1);
								history = history.slice(0, -1);
							}}>← Back</button
						>
					{/if}
					{#snippet branch(items: NonNullable<typeof edges>['incoming'], title: 'Incoming' | 'Outgoing')}
						{#if items.length}
							{@const shown = expanded === title ? items : items.slice(0, 3)}
							<div class="branch" class:outgoing={title === 'Outgoing'}>
								<h4>
									{title} · {items.length}
									{#if items.length > 3}
										<button onclick={() => (expanded = expanded === title ? null : title)}
											>{expanded === title ? 'Show less' : 'Show all'}</button
										>
									{/if}
								</h4>
								<div class="links">
									<svg aria-hidden="true" viewBox="0 0 32 100" preserveAspectRatio="none">
										{#each shown as _, i}
											{@const y = ((i + 0.5) * 100) / shown.length}
											<path d={`M 0 100 C 0 ${y}, 10 ${y}, 32 ${y}`} vector-effect="non-scaling-stroke" />
										{/each}
									</svg>
									{#each shown as item}
										<button
											class="row"
											title={item.node.source_file ?? item.node.label}
											onclick={() => focusNode(item.node)}
										>
											<span>{item.node.label}</span><small>{item.relation}</small>
										</button>
									{/each}
								</div>
							</div>
						{/if}
					{/snippet}
					{@render branch(edges.incoming, 'Incoming')}
					<div class="center">
						<strong>{selected.label}</strong>
						{#if source}
							{@const target = source}
							<button onclick={() => void workspace.jumpTo(target.path, { line: target.line, character: 0 })}
								>{target.path}:{target.line + 1}</button
							>
						{:else}
							<small>{selected.source_file}</small>
						{/if}
					</div>
					{@render branch(edges.outgoing, 'Outgoing')}
					{#if !edges.incoming.length && !edges.outgoing.length}
						<p>No connections found.</p>
					{/if}
				</div>
			{/key}
		{:else}
			<p>No symbols found.</p>
		{/if}
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		gap: var(--m-space-2);
		padding: var(--m-space-3);
		font-size: var(--m-text-sm);
		color: var(--m-fg-muted);
	}
	header,
	label {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
	}
	header {
		justify-content: space-between;
	}
	input {
		accent-color: var(--m-accent);
	}
	button,
	input[type='search'] {
		border: 0;
		background: var(--m-bg-2);
		color: var(--m-fg);
		padding: 6px var(--m-space-2);
		border-radius: var(--m-radius-md);
		font: inherit;
		min-width: 0;
	}
	input[type='search'] {
		appearance: none;
		box-sizing: border-box;
		min-height: var(--m-control-h);
		border: 1px solid var(--m-border);
		font-family: var(--m-font-mono);
	}
	input[type='search']::placeholder {
		color: var(--m-fg-muted);
	}
	button {
		cursor: pointer;
	}
	button:hover {
		background: var(--m-bg-3);
	}
	button:disabled {
		opacity: 0.6;
		cursor: wait;
	}
	button:focus-visible,
	input:focus-visible {
		outline: 1px solid var(--m-accent);
	}
	.scroll {
		overflow: auto;
		scrollbar-width: thin;
		padding: 2px;
	}
	p,
	.center {
		overflow-wrap: anywhere;
		line-height: 1.5;
	}
	[role='alert'] {
		color: var(--m-danger);
	}
	.center strong,
	.row span {
		font-family: var(--m-font-mono);
	}
	.center {
		padding: var(--m-space-3);
		background: var(--m-accent-tint);
		border: 1px solid var(--m-accent);
		border-radius: var(--m-radius-md);
		color: var(--m-fg);
	}
	.center button {
		color: var(--m-fg);
		background: transparent;
		text-decoration: underline;
		text-decoration-color: var(--m-accent);
		text-underline-offset: 2px;
		padding: 0;
		text-align: left;
		overflow-wrap: anywhere;
	}
	.center button:hover {
		color: var(--m-accent-strong);
	}
	strong,
	small {
		display: block;
	}
	h4 {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 6px 0;
		font-weight: 500;
	}
	h4 button {
		padding: 3px 6px;
	}
	.branch {
		display: flex;
		flex-direction: column;
	}
	.outgoing {
		flex-direction: column-reverse;
	}
	.links {
		position: relative;
		padding-left: 44px;
	}
	svg {
		position: absolute;
		left: 12px;
		width: 32px;
		height: 100%;
		top: 0;
		fill: none;
		stroke: color-mix(in srgb, var(--m-accent) 48%, var(--m-border-strong));
	}
	.outgoing svg {
		transform: scaleY(-1);
	}
	.row {
		position: relative;
		text-align: left;
		width: 100%;
		background: transparent;
	}
	.row:hover,
	.row:focus-visible {
		background: var(--m-accent-tint);
	}
	.branch .row::after {
		content: '';
		position: absolute;
		top: calc(50% - 3px);
		left: -3px;
		width: 6px;
		height: 6px;
		background: var(--m-accent);
		border-radius: 50%;
	}
	.row span,
	.row small {
		display: block;
		white-space: nowrap;
		text-overflow: ellipsis;
		overflow: hidden;
	}
	small {
		font-size: var(--m-text-xs);
		color: var(--m-fg-muted);
	}
</style>
