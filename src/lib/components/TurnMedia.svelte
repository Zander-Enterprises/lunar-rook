<script lang="ts">
	// The pictures, videos and sound a turn made, shown under its reply (ADR 0181).
	import { untrack } from 'svelte';
	import { coder } from '../coder.svelte';
	import { openLightbox } from '../imageLightbox.svelte';
	import { workspace } from '../state.svelte';
	import { fileUrl } from '../transport';
	import { fileName, turnMedia, type Turn, type TurnFile } from '../turnMedia';
	import { lookUpMedia } from '../turnMediaLookup';
	import TurnMediaList from './TurnMediaList.svelte';
	import { openToolPath } from './toolBodyHelpers';

	type Props = { turn: Turn; running: boolean };
	let { turn, running }: Props = $props();

	let files = $state<TurnFile[]>([]);

	// Changes only when there is something new to look at, so a live turn
	// does not send every earlier one back to the disk.
	const signature = $derived(
		running
			? ''
			: `${turn.endsAt} ${turn.rows.map((row) => `${row.id}${row.kind === 'tool' ? (row.bgStatus?.state ?? row.hasResult) : ''}`).join()}`,
	);

	$effect(() => {
		if (signature === '') {
			return;
		}
		let stale = false;
		void untrack(() => {
			const root = workspace.activeFolderPath ?? '';
			const base = coder.activeSession?.worktree_root ?? '';
			return turnMedia(turn, root, base, (path) => lookUpMedia(path, root));
		}).then((found) => {
			if (!stale) {
				files = found;
			}
		});
		return () => {
			stale = true;
		};
	});

	// A rewritten file keeps its path, so the time stops a cached copy showing.
	const sourceOf = (file: TurnFile) => `${fileUrl(file.path)}?t=${file.modifiedMs}`;
</script>

{#if files.length > 0}
	<TurnMediaList
		{files}
		{sourceOf}
		onOpen={(file) => void openToolPath(file.path)}
		onZoom={(file) => openLightbox({ src: sourceOf(file), alt: fileName(file.path) })}
	/>
{/if}
