<script lang="ts">
	// The chat's goal above the composer (ADR 0178): what the agent is kept
	// on, or why it rests. The button takes the goal away; the agent's
	// running turn is not stopped by it.
	import { coder } from '../coder.svelte';
	import { goalLine } from '../goal';
	import CloseIcon from './icons/CloseIcon.svelte';
	import Pill from './Pill.svelte';

	const goal = $derived(coder.goal);
	const line = $derived(goal === null ? null : goalLine(goal));
</script>

{#if goal !== null && line !== null}
	<div class="goal-strip">
		<Pill tone={line.tone} title={goal.text}>{line.label}</Pill>
		<span class="detail" title={line.detail}>{line.detail}</span>
		<button
			type="button"
			class="remove"
			title="Remove the goal (same as /goal stop)"
			aria-label="Remove the goal"
			onclick={() => void coder.removeGoal()}
		>
			<CloseIcon size={12} />
		</button>
	</div>
{/if}

<style>
	.goal-strip {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-width: 0;
		min-height: 22px;
		padding: 0 var(--m-space-1);
	}
	.detail {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		font-size: var(--m-text-sm);
		color: var(--m-fg-muted);
	}
	.remove {
		flex: none;
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: var(--m-radius-md);
		background: none;
		color: var(--m-fg-subtle);
		cursor: pointer;
	}
	.remove:hover {
		color: var(--m-fg);
		background: var(--m-bg-2);
	}
</style>
