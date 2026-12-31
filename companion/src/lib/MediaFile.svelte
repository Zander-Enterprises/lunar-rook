<script lang="ts">
	// One picture, video or sound file, or why the phone can't show it (ADR 0185).
	import { untrack } from 'svelte';
	import { app } from './app.svelte';
	import type { MediaSource } from './mediaLoad';
	import { fileName, type TurnFile } from './turnMedia';

	type Props = { file: TurnFile; onZoom: (url: string) => void };
	let { file, onZoom }: Props = $props();

	let source = $state<MediaSource | null>(untrack(() => app.peekMedia(file)));
	let loadError = $state<string | null>(null);
	let unplayable = $state(false);

	const notice = $derived(noticeFor(file, source));

	function noticeFor(shown: TurnFile, loaded: MediaSource | null): string | null {
		if (shown.state === 'missing') {
			return `This ${shown.kind} is missing.`;
		}
		if (shown.state === 'outside') {
			return `This ${shown.kind} is outside the project.`;
		}
		if (loaded?.kind === 'too_large') {
			return `This ${shown.kind} is ${Math.ceil(loaded.size / 1_000_000)} MB, too large to send to the phone.`;
		}
		return unplayable ? `This ${shown.kind} can't be played here.` : null;
	}

	async function load(): Promise<void> {
		loadError = null;
		try {
			source = await app.loadMedia(file);
		} catch (error) {
			loadError = error instanceof Error ? error.message : String(error);
		}
	}

	// Files are fetched as they come near the screen, to spare mobile data.
	function loadWhenSeen(node: Element): (() => void) | undefined {
		if (file.state !== 'ready' || untrack(() => source) !== null) {
			return undefined;
		}
		const observer = new IntersectionObserver(
			(entries) => {
				if (entries.some((entry) => entry.isIntersecting)) {
					observer.disconnect();
					void load();
				}
			},
			{ rootMargin: '300px' },
		);
		observer.observe(node);
		return () => observer.disconnect();
	}
</script>

<figure class={file.kind} {@attach loadWhenSeen}>
	{#if notice !== null}
		<p class="notice">{notice}</p>
	{:else if loadError !== null}
		<p class="notice">
			Couldn't load this {file.kind}: {loadError}
			<button type="button" class="ghost" onclick={() => void load()}>Retry</button>
		</p>
	{:else if source?.kind !== 'ready'}
		<p class="notice">Loading {file.kind}…</p>
	{:else if file.kind === 'video'}
		<!-- svelte-ignore a11y_media_has_caption -->
		<video src={source.url} controls playsinline preload="metadata" onerror={() => (unplayable = true)}></video>
	{:else if file.kind === 'audio'}
		<audio src={source.url} controls preload="metadata" onerror={() => (unplayable = true)}></audio>
	{:else}
		{@const url = source.url}
		<button type="button" class="picture" title="Open image full-size" onclick={() => onZoom(url)}>
			<img src={url} alt={fileName(file.path)} onerror={() => (unplayable = true)} />
		</button>
	{/if}
	<figcaption>{fileName(file.path)}</figcaption>
</figure>

<style>
	figure {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.2rem;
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
		border: 1px solid var(--border);
		border-radius: var(--radius);
	}
	audio {
		width: 100%;
	}
	figcaption {
		max-width: 100%;
		overflow: hidden;
		color: var(--fg-muted);
		font-size: 0.7rem;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.notice {
		margin: 0;
		padding: 0.4rem 0.6rem;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		color: var(--fg-muted);
		font-size: 0.8rem;
	}
</style>
