<script lang="ts">
	// The composer's model switcher: the user's models as one list
	// (ADR 0139), and how hard the model should think.
	import { onMount } from 'svelte';
	import { coder } from '../coder.svelte';
	import type { ListedModel } from '../modelList';
	import { formatError } from '../protocol';
	import { workspace } from '../state.svelte';
	import CheckIcon from './icons/CheckIcon.svelte';

	type Props = {
		/** The button it opens from; the menu hangs over it. */
		anchor: DOMRect;
		onClose: () => void;
		onEditList: () => void;
	};
	let { anchor, onClose, onEditList }: Props = $props();

	const WIDTH = 300;
	const MARGIN = 8;

	let root: HTMLDivElement | undefined = $state();

	const left = $derived(Math.max(MARGIN, Math.min(anchor.right - WIDTH, window.innerWidth - WIDTH - MARGIN)));
	const bottom = $derived(window.innerHeight - anchor.top + 6);
	const maxHeight = $derived(anchor.top - 6 - MARGIN);

	const choices = $derived(coder.reasoningChoices);
	const effort = $derived(coder.sessionReasoningEffort);
	const defaultEffort = $derived(coder.modelSettings?.reasoning_effort ?? choices.defaultLevel);
	// One the model doesn't take stays listed so the menu shows it; the
	// backend leaves it out.
	const levels = $derived(
		effort !== null && !choices.levels.includes(effort) ? [...choices.levels, effort] : choices.levels,
	);

	onMount(() => {
		void coder.loadCatalogs();
		const current = root?.querySelector<HTMLElement>('[aria-checked="true"]') ?? root?.querySelector('button');
		current?.focus({ preventScroll: true });
		current?.scrollIntoView({ block: 'nearest' });
	});

	function choose(model: ListedModel): void {
		onClose();
		coder.chooseModel(model).catch((err: unknown) => {
			workspace.flash(`Couldn't switch model: ${formatError(err)}`);
		});
	}

	function setEffort(level: string | null): void {
		coder.setSessionReasoningEffort(level).catch((err: unknown) => {
			workspace.flash(`Couldn't change the thinking: ${formatError(err)}`);
		});
	}

	function onPointerDown(event: PointerEvent): void {
		if (event.target instanceof Node && !root?.contains(event.target)) {
			onClose();
		}
	}

	function onKeyDown(event: KeyboardEvent): void {
		if (event.key === 'Escape') {
			event.preventDefault();
			event.stopPropagation();
			onClose();
			return;
		}
		if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') {
			return;
		}
		event.preventDefault();
		const items = [...(root?.querySelectorAll<HTMLElement>('.item') ?? [])];
		const from = items.findIndex((item) => item === document.activeElement);
		const step = event.key === 'ArrowDown' ? 1 : -1;
		items[(from + step + items.length) % items.length]?.focus();
	}
</script>

<svelte:window onpointerdown={onPointerDown} onresize={onClose} />

<div
	class="model-menu"
	role="menu"
	aria-label="Model"
	tabindex="-1"
	bind:this={root}
	onkeydown={onKeyDown}
	style:left="{left}px"
	style:bottom="{bottom}px"
	style:width="{WIDTH}px"
	style:max-height="{maxHeight}px"
>
	<div class="list">
		{#each coder.offeredModels as model (`${model.account}/${model.model}`)}
			{@const current = coder.usesModel(model)}
			<button
				type="button"
				class="item"
				role="menuitemradio"
				aria-checked={current}
				title={coder.needsNewChat(model)
					? 'This chat runs in Claude Code and stays there, so this starts a new chat'
					: model.model}
				onclick={() => choose(model)}
			>
				<span class="name">{model.name}</span>
				<span class="account">{model.accountName}{coder.needsNewChat(model) ? ' · new chat' : ''}</span>
				<span class="check"
					>{#if current}<CheckIcon size={13} />{/if}</span
				>
			</button>
		{:else}
			<p>No models yet. Add an account first.</p>
		{/each}
	</div>
	{#if choices.sent && choices.levels.length > 0}
		<div class="rule"></div>
		<div class="thinking" role="group" aria-label="Thinking">
			<span class="label">Thinking</span>
			{#each levels as level (level)}
				{@const active = (effort ?? defaultEffort) === level}
				<button
					type="button"
					class="level"
					class:active
					aria-pressed={active}
					onclick={() => setEffort(effort === level ? null : level)}
				>
					{level}
				</button>
			{/each}
		</div>
	{/if}
	<div class="rule"></div>
	<button
		type="button"
		class="item edit"
		role="menuitem"
		onclick={() => {
			onClose();
			onEditList();
		}}>Edit list…</button
	>
</div>

<style>
	.model-menu {
		position: fixed;
		z-index: 40;
		display: flex;
		flex-direction: column;
		padding: var(--m-space-1);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-lg);
		background: var(--m-bg-2);
		box-shadow: var(--m-shadow-pop);
		font-size: var(--m-text-md);
		outline: none;
	}
	.list {
		min-height: 0;
		overflow-y: auto;
	}
	button {
		border: 0;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.item {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		width: 100%;
		height: 32px;
		padding: 0 var(--m-space-2);
		border-radius: var(--m-radius-md);
		color: var(--m-fg);
		text-align: left;
	}
	.item:hover,
	.item:focus-visible {
		background: var(--m-bg-3);
		outline: none;
	}
	.name {
		flex: 1 0 auto;
		max-width: 70%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.account {
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--m-fg-subtle);
		font-size: var(--m-text-sm);
	}
	.check {
		display: inline-flex;
		flex: none;
		width: 13px;
	}
	.edit {
		flex: none;
		color: var(--m-fg-muted);
	}
	.rule {
		flex: none;
		height: 1px;
		margin: var(--m-space-1) 0;
		background: var(--m-border);
	}
	.thinking {
		display: flex;
		flex: none;
		flex-wrap: wrap;
		align-items: center;
		gap: 2px;
		padding: 2px var(--m-space-2);
		font-size: var(--m-text-sm);
	}
	.label {
		margin-right: auto;
		color: var(--m-fg-muted);
	}
	.level {
		height: 24px;
		padding: 0 7px;
		border-radius: var(--m-radius-sm);
		color: var(--m-fg-muted);
	}
	.level:hover {
		color: var(--m-fg);
	}
	.level.active {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	p {
		margin: 0;
		padding: var(--m-space-2);
		color: var(--m-fg-muted);
	}
</style>
