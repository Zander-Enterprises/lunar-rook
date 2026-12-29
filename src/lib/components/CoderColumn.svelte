<script lang="ts">
	// The agent's side of the window: the open chat, or the list of them.
	// On the Chat screen it is the middle, and the sidebar has the list.
	import { coder } from '../coder.svelte';
	import { screen } from '../screen.svelte';
	import CoderPanel from './CoderPanel.svelte';
	import SessionList from './SessionList.svelte';

	const waiting = $derived((coder.sessions ?? []).filter((s) => coder.current.isSessionAwaitingInput(s.id)).length);
	const alone = $derived(screen.isChat);
	const showChat = $derived(alone || coder.sideTab === 'chat');
</script>

<div class="column">
	{#if !alone}
		<div class="tabs" role="tablist" aria-label="Coder">
			{#each [['chat', 'Chat'], ['sessions', 'Sessions']] as const as [id, label] (id)}
				<button
					type="button"
					class="tab"
					class:active={coder.sideTab === id}
					role="tab"
					aria-selected={coder.sideTab === id}
					onclick={() => (coder.sideTab = id)}
				>
					{label}
					{#if id === 'sessions' && waiting > 0}
						<span class="count" title="{waiting} waiting for you">{waiting}</span>
					{/if}
				</button>
			{/each}
		</div>
	{/if}
	<!-- Both stay mounted, laid out but unseen, so the chat keeps its
	     scroll position while the list is open. -->
	<div class="stack">
		<div class="view" class:hidden={!showChat}><CoderPanel /></div>
		{#if !alone}
			<div class="view" class:hidden={showChat}><SessionList /></div>
		{/if}
	</div>
</div>

<style>
	.column {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-width: 0;
	}
	.tabs {
		display: flex;
		align-items: center;
		gap: 2px;
		height: 40px;
		flex: none;
		padding: 0 var(--m-space-2);
	}
	.tab {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		padding: 0 var(--m-space-3);
		border: 0;
		border-radius: var(--m-radius-pill);
		background: transparent;
		color: var(--m-fg-muted);
		font-size: var(--m-text-md);
		font-weight: 530;
		letter-spacing: -0.024em;
		cursor: pointer;
	}
	.tab:hover {
		background: var(--m-wash-hover);
		color: var(--m-fg);
	}
	.tab.active {
		background: var(--m-wash-selected);
		box-shadow: inset 0 0 0 1px var(--m-border-strong);
		color: var(--m-fg);
	}
	.count {
		font-family: var(--m-font-mono);
		letter-spacing: normal;
		min-width: 16px;
		padding: 0 5px;
		border-radius: var(--m-radius-pill);
		background: var(--m-warning);
		color: var(--m-bg);
		font-size: var(--m-text-xs);
		line-height: 16px;
	}
	.stack {
		position: relative;
		flex: 1;
		min-height: 0;
	}
	.view {
		position: absolute;
		inset: 0;
		display: flex;
		flex-direction: column;
	}
	.view.hidden {
		visibility: hidden;
		pointer-events: none;
	}
</style>
