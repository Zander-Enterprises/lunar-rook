<script lang="ts">
	// What each session of the project changed, in the Graph tab (ADR 0196).
	import type { SessionWork } from '../../../crates/moon-protocol/bindings/SessionWork';
	import type { SharedFiles } from '../../../crates/moon-protocol/bindings/SharedFiles';
	import type { WorkMap } from '../../../crates/moon-protocol/bindings/WorkMap';
	import { namesOf } from '../graph/work';
	import { STATE_LABELS } from '../rook-assistant';

	type Props = {
		map: WorkMap | null;
		error: string | null;
		chosen: string | null;
		onchoose: (session: string | null) => void;
		onopen: (session: string) => void;
	};
	let { map, error, chosen, onchoose, onopen }: Props = $props();

	/** Says what the ring and the number show. */
	function spoken({ title, changed, same_files_as: shared }: SessionWork): string {
		const files = `${title}, ${changed.length} changed ${changed.length === 1 ? 'file' : 'files'}`;
		return shared.length > 0 ? `${files}, some also changed by another session` : files;
	}

	const titles = $derived(new Map(map?.sessions.map((work) => [work.session, work.title])));
</script>

{#snippet meeting(label: string, others: SharedFiles[])}
	{#each others as { session, files } (session)}
		<p title={files.join('\n')}>
			{label}
			<button type="button" class="link" onclick={() => onchoose(session)}>{titles.get(session) ?? 'a session'}</button>
			{namesOf(files)}
		</p>
	{/each}
{/snippet}

<section aria-label="Sessions' work">
	<h4>Sessions’ work</h4>
	{#if error !== null}
		<p role="alert">{error}</p>
	{:else if map === null}
		<p>Reading what sessions changed…</p>
	{:else if map.sessions.length === 0}
		<p>No session has changes that aren’t merged.</p>
	{:else}
		{#each map.sessions as work (work.session)}
			{@const isChosen = work.session === chosen}
			<button
				type="button"
				class="row"
				aria-pressed={isChosen}
				title={spoken(work)}
				aria-label={spoken(work)}
				onclick={() => onchoose(isChosen ? null : work.session)}
			>
				<span class="ring" class:shared={work.same_files_as.length > 0}></span>
				<span class="title">{work.title}</span>
				<small>{work.changed.length}</small>
			</button>
			{#if isChosen}
				<div class="about">
					<p>{STATE_LABELS[work.status]}{work.branch === null ? '' : ` · ${work.branch}`}</p>
					<p>
						{work.changed.length} changed · {work.affects.length} affected
						{#if work.not_in_graph > 0}· {work.not_in_graph} not in the graph{/if}
					</p>
					{@render meeting('Same files as', work.same_files_as)}
					{@render meeting('Uses changes of', work.uses_changes_of)}
					<button type="button" onclick={() => onopen(work.session)}>Open session</button>
				</div>
			{/if}
		{/each}
		{#if map.more_sessions > 0}<p>and {map.more_sessions} older</p>{/if}
	{/if}
</section>

<style>
	section {
		flex: none;
		box-sizing: border-box;
		width: 100%;
		/* The column it is in lets clicks through to the graph. */
		pointer-events: auto;
		margin-top: var(--m-space-2);
		padding: 3px 8px;
		border-radius: var(--m-radius-md);
		/* Readable over the dots. */
		background: color-mix(in srgb, var(--m-bg) 75%, transparent);
		text-align: left;
	}
	h4,
	p {
		margin: 0;
	}
	h4 {
		font-weight: 500;
	}
	p,
	small {
		color: var(--m-fg-muted);
	}
	p {
		overflow-wrap: anywhere;
	}
	[role='alert'] {
		color: var(--m-danger);
	}
	button {
		border: 0;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
		color: var(--m-fg);
		font: inherit;
		padding: 4px 8px;
		cursor: pointer;
	}
	button:hover,
	.row[aria-pressed='true'] {
		background: var(--m-bg-3);
	}
	button:focus-visible {
		outline: 1px solid var(--m-accent);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		margin-top: 2px;
		background: transparent;
		text-align: left;
	}
	.title {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* As the files it changed are marked in the graph. */
	.ring {
		flex: none;
		width: 7px;
		height: 7px;
		border: 2px solid var(--m-fg);
		border-radius: 50%;
	}
	.ring.shared {
		border-color: var(--m-danger);
	}
	.about {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 4px;
		padding: 2px 8px 8px 27px;
	}
	.link {
		padding: 0;
		background: none;
		text-align: left;
		text-decoration: underline;
	}
</style>
