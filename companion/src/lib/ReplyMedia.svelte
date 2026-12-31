<script lang="ts">
	// A file a reply embeds with `![](path)`, drawn where the reply put it (ADR 0185).
	import { app } from './app.svelte';
	import MediaFile from './MediaFile.svelte';
	import { findReplyMedia } from './replyMedia';
	import type { TurnFile } from './turnMedia';

	type Props = { path: string; onZoom: (url: string) => void };
	let { path, onZoom }: Props = $props();

	let file = $state<TurnFile | null>(null);
	let failed = $state(false);

	async function find(): Promise<void> {
		failed = false;
		try {
			file = await findReplyMedia(path, app.mediaBase, (candidate) => app.lookUpMedia(candidate));
		} catch {
			failed = true;
		}
	}

	$effect(() => {
		void find();
	});
</script>

{#if failed}
	<span>
		Couldn't check {path}.
		<button type="button" class="ghost" onclick={() => void find()}>Retry</button>
	</span>
{:else if file !== null}
	{#key `${file.path} ${file.modifiedMs} ${file.state}`}
		<MediaFile {file} {onZoom} />
	{/key}
{/if}
