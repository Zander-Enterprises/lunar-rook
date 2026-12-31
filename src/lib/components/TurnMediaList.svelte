<script lang="ts">
	// How a turn's media looks: players, pictures and the notices for what
	// can't be shown. Takes its sources as props, so it draws without a workspace.
	import { fileName, type TurnFile } from '../turnMedia';

	type Props = {
		files: TurnFile[];
		sourceOf: (file: TurnFile) => string;
		onOpen: (file: TurnFile) => void;
		onZoom: (file: TurnFile) => void;
	};
	let { files, sourceOf, onOpen, onZoom }: Props = $props();

	let failed = $state<Record<string, boolean>>({});

	function markFailed(file: TurnFile): void {
		failed[sourceOf(file)] = true;
	}

	function notice(file: TurnFile): string | null {
		if (file.state === 'missing') {
			return `This ${file.kind} is missing.`;
		}
		if (file.state === 'outside') {
			return `This ${file.kind} is outside the project.`;
		}
		return failed[sourceOf(file)] ? `This ${file.kind} can't be played here.` : null;
	}
</script>

<div class="turn-media">
	{#each files as file (file.path)}
		{@const problem = notice(file)}
		<figure class={file.kind}>
			{#if problem !== null}
				<p class="notice">{problem}</p>
			{:else if file.kind === 'video'}
				<!-- svelte-ignore a11y_media_has_caption -->
				<video src={sourceOf(file)} controls playsinline preload="metadata" onerror={() => markFailed(file)}></video>
			{:else if file.kind === 'audio'}
				<audio src={sourceOf(file)} controls preload="metadata" onerror={() => markFailed(file)}></audio>
			{:else}
				<button type="button" class="picture" title="Open image full-size" onclick={() => onZoom(file)}>
					<img src={sourceOf(file)} alt={fileName(file.path)} onerror={() => markFailed(file)} />
				</button>
			{/if}
			<figcaption>
				<button type="button" class="name" title={file.path} onclick={() => onOpen(file)}>
					{fileName(file.path)}
				</button>
			</figcaption>
		</figure>
	{/each}
</div>

<style>
	.turn-media {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--m-space-3);
		margin: var(--m-space-2) 0;
	}
	figure {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--m-space-1);
		min-width: 0;
		max-width: 100%;
		margin: 0;
	}
	figure.audio {
		width: 320px;
	}
	.picture {
		max-width: 100%;
		padding: 0;
		border: none;
		background: none;
		cursor: zoom-in;
	}
	img,
	video {
		display: block;
		max-width: 100%;
		max-height: 320px;
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
	}
	audio {
		width: 100%;
	}
	.name {
		max-width: 100%;
		padding: 0;
		overflow: hidden;
		border: none;
		background: none;
		color: var(--m-fg-muted);
		font-size: var(--m-text-xs);
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.name:hover {
		color: var(--m-fg);
		text-decoration: underline;
	}
	.notice {
		margin: 0;
		padding: var(--m-space-2) var(--m-space-3);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		color: var(--m-fg-muted);
		font-size: var(--m-text-sm);
	}
</style>
