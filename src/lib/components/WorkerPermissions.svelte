<script lang="ts">
	// Permission cards of this chat's workers, so the user can answer them
	// without opening each worker (ADR 0163).
	import { coder } from '../coder.svelte';
	import ToolBodyAskUser from './ToolBodyAskUser.svelte';

	const SETTLE_MS = 500;

	const cardIds = $derived(coder.workerPermissions.map((request) => request.card.id).join(' '));
	let settledIds = $state('');

	// An answered card lets the next one slide under the pointer. Clicks wait
	// a moment, so a double click can't approve what the user hasn't read.
	$effect(() => {
		const ids = cardIds;
		const timer = window.setTimeout(() => (settledIds = ids), SETTLE_MS);
		return () => window.clearTimeout(timer);
	});
</script>

{#if coder.workerPermissions.length > 0}
	<div
		class="worker-permissions"
		role="group"
		aria-label="Permission requests from workers"
		inert={settledIds !== cardIds}
	>
		{#each coder.workerPermissions as { worker, card } (card.id)}
			<div class="request">
				<div class="header">
					<span class="dot" aria-hidden="true"></span>
					<span class="kind">Permission request from</span>
					<button
						type="button"
						class="worker"
						title="Open this worker's session"
						onclick={() => void coder.openSessionInFolder(worker.folder, worker.id)}
					>
						{coder.sessionTitle(worker.id) ?? 'a worker'}
					</button>
				</div>
				<ToolBodyAskUser args={card.args} result={card.result} hasResult={card.hasResult} callId={card.id} fromWorker />
			</div>
		{/each}
	</div>
{/if}

<style>
	/* Many workers can ask at once; the composer must stay in view. */
	.worker-permissions {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		max-height: 45vh;
		overflow-y: auto;
		margin-bottom: var(--m-space-2);
	}
	.request {
		flex: none;
		padding: var(--m-space-1) var(--m-space-3) var(--m-space-3);
		background: var(--m-bg-2);
		border-radius: var(--m-radius-lg);
		font-size: var(--m-text-sm);
	}
	.header {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-height: 26px;
		color: var(--m-fg-muted);
	}
	.dot {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--m-warning);
	}
	.kind {
		flex: none;
	}
	.worker {
		min-width: 0;
		padding: 0;
		overflow: hidden;
		border: none;
		background: none;
		color: var(--m-fg);
		font: inherit;
		font-weight: 500;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.worker:hover {
		text-decoration: underline;
	}
</style>
