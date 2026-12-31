<script lang="ts">
	// The pictures, videos and sound a turn made, shown under its reply (ADR 0181, ADR 0185).
	// Mirrors desktop `src/lib/components/TurnMedia.svelte`.
	import { untrack } from 'svelte';
	import { app } from './app.svelte';
	import MediaFile from './MediaFile.svelte';
	import { turnMedia, type Turn, type TurnFile } from './turnMedia';

	type Props = { turn: Turn; running: boolean; onZoom: (url: string) => void };
	let { turn, running, onZoom }: Props = $props();

	let files = $state<TurnFile[]>([]);
	let failed = $state(false);
	let attempt = $state(0);

	// Changes when there is something new to look at. `busy` is in it so that an
	// earlier turn drops a file that a later one has just rewritten.
	const signature = $derived(
		running
			? ''
			: `${attempt} ${app.busy} ${app.activeFolder} ${app.mediaBase} ${turn.endsAt} ${turn.rows
					.map((row) => `${row.id}${row.kind === 'tool' ? (row.bgStatus?.state ?? row.status) : ''}`)
					.join()}`,
	);

	$effect(() => {
		if (signature === '') {
			return;
		}
		let stale = false;
		void untrack(() => turnMedia(turn, app.activeFolder ?? '', app.mediaBase, (path) => app.lookUpMedia(path))).then(
			(found) => {
				if (!stale) {
					files = found;
					failed = false;
				}
			},
			() => {
				if (!stale) {
					failed = true;
				}
			},
		);
		return () => {
			stale = true;
		};
	});
</script>

{#if failed}
	<p class="failed">
		Couldn't check this turn's media.
		<button type="button" class="ghost" onclick={() => (attempt += 1)}>Retry</button>
	</p>
{/if}
{#if files.length > 0}
	<div class="turn-media">
		{#each files as file (`${file.path} ${file.modifiedMs} ${file.state}`)}
			<MediaFile {file} {onZoom} />
		{/each}
	</div>
{/if}

<style>
	.turn-media {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: 0.6rem;
		margin: 0.4rem 0;
	}
	.failed {
		margin: 0.4rem 0;
		color: var(--fg-muted);
		font-size: 0.8rem;
	}
</style>
