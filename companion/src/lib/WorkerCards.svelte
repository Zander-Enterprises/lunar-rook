<!-- Permission cards this chat's workers wait on, above the message box. -->
<script lang="ts">
	import { app } from './app.svelte';
	import type { WorkerCard, WorkerChoice } from './workerPermissions';

	// An answered card lets the next slide under the finger, where a double tap would approve it unread.
	const ARM_DELAY_MS = 500;

	let armed = $state(false);
	let sending = $state<string | null>(null);
	let typed = $state<Record<string, string>>({});
	const cardIds = $derived(app.workerCards.map((card) => card.callId).join(' '));

	$effect(() => {
		if (cardIds === '') {
			return;
		}
		armed = false;
		const timer = window.setTimeout(() => (armed = true), ARM_DELAY_MS);
		return () => window.clearTimeout(timer);
	});

	async function answer(card: WorkerCard, choice: WorkerChoice): Promise<void> {
		if (!armed || sending !== null) {
			return;
		}
		sending = card.callId;
		await app.answerWorkerCard(card, choice);
		sending = null;
	}
</script>

{#if app.workerCards.length > 0}
	<div class="cards">
		{#each app.workerCards as card (card.callId)}
			{@const text = typed[card.callId]?.trim() ?? ''}
			<div class="card">
				<strong>{card.title || 'Worker'}</strong>
				<p>{card.question}</p>
				{#each card.options as option (option.id)}
					<button
						type="button"
						disabled={!armed || sending !== null}
						onclick={() => void answer(card, { option: option.id })}>{option.label}</button
					>
				{/each}
				<input type="text" placeholder="Other…" bind:value={typed[card.callId]} />
				{#if text}
					<button type="button" disabled={!armed || sending !== null} onclick={() => void answer(card, { text })}
						>Send</button
					>
				{/if}
			</div>
		{/each}
	</div>
{/if}

<style>
	.cards {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
		margin: 0.3rem 0.75rem;
		max-height: 40vh;
		overflow-y: auto;
		flex-shrink: 0;
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
		padding: 0.6rem;
		background: var(--bg-elev);
		border: 1px solid var(--accent);
		border-radius: var(--radius);
	}
	p {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	button {
		text-align: left;
		font-size: 0.85rem;
	}
	input {
		/* Below 16px iOS zooms the page on focus. */
		font-size: 16px;
	}
</style>
