<script lang="ts">
	// These cards belong to the IDE. Never copy them into the assistant's transcript.
	import { onMount } from 'svelte';
	import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';
	import { workspace } from '../state.svelte';

	let cards = $state.raw<CanopyCard[]>([]);
	let selected = $state('');
	let busy = $state(false);
	let settled = $state('');
	let problem = $state('');
	let revision = 0;
	let disposed = false;
	let polling = false;

	function identity(card: CanopyCard) {
		return JSON.stringify([card.workspace, card.session, card.call_id]);
	}
	const index = $derived(
		Math.max(
			0,
			cards.findIndex((card) => identity(card) === selected),
		),
	);
	const current = $derived(cards[index]);
	const key = $derived(current ? identity(current) : '');

	// Never let a second click answer a different card that moved under the pointer.
	$effect(() => {
		const shown = key;
		settled = '';
		const timer = window.setTimeout(() => (settled = shown), 550);
		return () => window.clearTimeout(timer);
	});

	async function refresh() {
		if (disposed || busy || polling) {
			return;
		}
		const generation = revision;
		polling = true;
		try {
			const pending = await ipc.assistant.permissions({ kind: 'list' });
			if (generation === revision) {
				cards = pending;
				problem = '';
			}
		} catch (err) {
			if (generation === revision) {
				cards = [];
				problem = formatError(err);
			}
		} finally {
			polling = false;
		}
	}

	async function decide(card: CanopyCard, allow: boolean, event: MouseEvent) {
		if (busy || disposed || identity(card) !== key || settled !== key || event.detail > 1) {
			return;
		}
		busy = true;
		revision++;
		const { workspace: id, session, call_id } = card;
		try {
			await ipc.assistant.permissions({ kind: 'decide', workspace: id, session, call_id, allow });
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			cards = cards.filter((item) => identity(item) !== identity(card));
			busy = false;
			void refresh();
		}
	}

	onMount(() => {
		void refresh();
		const timer = window.setInterval(refresh, 2000);
		return () => {
			disposed = true;
			revision++;
			window.clearInterval(timer);
		};
	});
</script>

{#if problem}
	<div class="problem" role="alert">Couldn’t check local permissions. {problem}</div>
{:else if current}
	{@const card = current}
	{#key key}
		<section aria-label="IDE permission request">
			<header>
				<span class="dot"></span>
				<strong>This PC</strong>
				<span class="workspace" title={card.workspace}>{card.workspace_name}</span>
				{#if cards.length > 1}
					<button
						aria-label="Previous request"
						disabled={busy || index === 0}
						onclick={() => (selected = identity(cards[index - 1]!))}>‹</button
					>
					<span class="count">{index + 1} / {cards.length}</span>
					<button
						aria-label="Next request"
						disabled={busy || index === cards.length - 1}
						onclick={() => (selected = identity(cards[index + 1]!))}>›</button
					>
				{/if}
			</header>
			<div class="details">
				<div class="title" title={card.session}>{card.title || card.session}</div>
				<pre>{card.action}</pre>
			</div>
			<footer>
				<button disabled={busy || settled !== key} onclick={(event) => void decide(card, false, event)}>Deny</button>
				<button class="allow" disabled={busy || settled !== key} onclick={(event) => void decide(card, true, event)}
					>Allow once</button
				>
			</footer>
		</section>
	{/key}
{/if}

<style>
	section,
	.problem {
		border-radius: 20px;
		border: 1px solid #41434b;
		background: #08090d;
		padding: 12px 16px;
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: 8px;
		max-height: 236px;
		min-height: 144px;
	}
	.problem {
		max-height: 72px;
		overflow: auto;
		color: var(--m-danger);
	}
	header,
	footer {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.dot {
		flex: none;
		height: 6px;
		width: 6px;
		background: #ffd494;
		border-radius: 50%;
	}
	strong {
		font-weight: 530;
		white-space: nowrap;
	}
	.workspace {
		flex: 1;
		color: var(--m-fg-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.details {
		overflow: auto;
		scrollbar-width: thin;
	}
	.title {
		font-size: 16px;
		font-weight: 530;
	}
	pre,
	.count {
		font:
			12px/1.5 RookMono,
			monospace;
		letter-spacing: normal;
		color: #cbd3e1;
	}
	pre {
		margin: 6px 0 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	footer {
		justify-content: flex-end;
	}
	button {
		color: var(--m-fg);
		background: transparent;
		font: inherit;
		padding: 5px 15px;
		border-radius: 999px;
		border: 1px solid #484b53;
		cursor: pointer;
	}
	header button {
		padding: 0;
		height: 25px;
		width: 25px;
		font-size: 18px;
		line-height: 1;
	}
	.allow {
		background: var(--m-fg);
		color: #040405;
		font-weight: 560;
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	button:hover:enabled {
		border-color: var(--m-accent);
		background: #22252c;
	}
	.allow:hover:enabled {
		background: var(--m-accent);
	}
	button:focus-visible {
		outline: 2px solid var(--m-accent);
		outline-offset: 2px;
	}
</style>
