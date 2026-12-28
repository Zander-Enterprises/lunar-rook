<script lang="ts">
	// The line under a chat that shows it is at work, also when only
	// something in the background is.
	import { describeActivity, runningTime } from '../activity';
	import { coder } from '../coder.svelte';
	import SpinnerIcon from './icons/SpinnerIcon.svelte';

	const activity = $derived(
		describeActivity({
			rows: coder.rows,
			busy: coder.busy,
			awaitingInput: coder.awaitingInput,
			agents: coder.backgroundSubagents.map((agent) => ({
				toolCallId: agent.toolCallId,
				folder: agent.targetFolder.split('/').at(-1) ?? '',
				rows: coder.subagentTranscripts.get(agent.id)?.rows ?? [],
			})),
			sessions: coder.runningWorkers.map((worker) => ({
				toolCallId: worker.toolCallId,
				name: coder.sessionTitle(worker.id) ?? 'session',
				waiting: coder.isSessionAwaitingInputAnywhere(worker.id),
			})),
			commands: coder.activeProcesses.map((process) => process.cmd),
		}),
	);
	const isTimed = $derived(activity !== null && activity.since !== null);

	let now = $state(Date.now());
	$effect(() => {
		if (!isTimed) {
			return;
		}
		now = Date.now();
		const timer = window.setInterval(() => (now = Date.now()), 1000);
		return () => window.clearInterval(timer);
	});
</script>

{#if activity !== null}
	<div class="activity" class:waiting={activity.waiting}>
		{#if activity.waiting}
			<span class="dot" aria-hidden="true"></span>
		{:else}
			<SpinnerIcon size={13} />
		{/if}
		<span class="text" role="status">{activity.text}</span>
		{#if activity.detail !== ''}
			<span class="detail" title={activity.detail}>{activity.detail}</span>
		{/if}
		{#if activity.since !== null}
			<span class="time">{runningTime(activity.since, now)}</span>
		{/if}
	</div>
{/if}

<style>
	.activity {
		display: flex;
		flex: none;
		align-items: center;
		gap: var(--m-space-2);
		height: 28px;
		padding: 0 var(--m-space-2);
		color: var(--m-fg-muted);
		font-size: var(--m-text-sm);
	}
	.text {
		flex: none;
		color: var(--m-fg);
	}
	.detail {
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		font-family: var(--m-font-mono, monospace);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.time {
		flex: none;
		color: var(--m-fg-subtle);
		font-variant-numeric: tabular-nums;
	}
	.waiting .text {
		color: var(--m-warning);
	}
	.dot {
		flex: none;
		width: 7px;
		height: 7px;
		margin: 0 3px;
		border-radius: 50%;
		background: var(--m-warning);
	}
</style>
