<script lang="ts">
	// The workspaces button in the nav bar, and the way to the others.
	// Renaming, colours and removing stay in the full switcher.
	import { tick } from 'svelte';
	import type { WorkspaceMeta } from '../protocol';
	import { workspace } from '../state.svelte';
	import { currentWorkspaceId } from '../workspace-id';
	import { workspaceCreate } from '../workspaceCreate.svelte';
	import { defaultWorkspaceColor, workspacePicker } from '../workspacePicker.svelte';
	import CheckIcon from './icons/CheckIcon.svelte';
	import LayersIcon from './icons/LayersIcon.svelte';
	import PlusIcon from './icons/PlusIcon.svelte';

	let root: HTMLDivElement | undefined = $state();
	let trigger: HTMLButtonElement | undefined = $state();
	let menu: HTMLDivElement | undefined = $state();
	// Where the menu hangs, while it is open. Fixed to the window, because
	// the sidebar cuts off what sticks out of it.
	let at = $state<{ left: number; top: number } | null>(null);

	async function open(): Promise<void> {
		if (trigger === undefined) {
			return;
		}
		const box = trigger.getBoundingClientRect();
		at = { left: box.left, top: box.bottom + 4 };
		await workspacePicker.refresh();
		await tick();
		menu?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
	}

	function close(): void {
		at = null;
		workspacePicker.error = null;
	}

	/** Its window opens, or comes forward when it is open already. */
	async function pick(meta: WorkspaceMeta): Promise<void> {
		if (meta.id !== currentWorkspaceId()) {
			await workspacePicker.activate(meta);
		}
		if (workspacePicker.error === null) {
			close();
		}
	}

	function onPointerDown(event: PointerEvent): void {
		if (at !== null && event.target instanceof Node && !root?.contains(event.target)) {
			close();
		}
	}

	function onKeyDown(event: KeyboardEvent): void {
		if (at === null) {
			return;
		}
		if (event.key === 'Escape') {
			event.stopPropagation();
			close();
			trigger?.focus();
			return;
		}
		if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') {
			return;
		}
		event.preventDefault();
		const items = [...(menu?.querySelectorAll<HTMLElement>('button') ?? [])];
		const from = items.findIndex((item) => item === document.activeElement);
		const step = event.key === 'ArrowDown' ? 1 : -1;
		items[(from + step + items.length) % items.length]?.focus();
	}
</script>

<svelte:window onpointerdown={onPointerDown} onresize={close} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="workspace-menu" bind:this={root} onkeydown={onKeyDown}>
	<button
		type="button"
		class="trigger"
		class:open={at !== null}
		title="Workspace: {workspace.workspaceName ?? ''} (Ctrl+Shift+O to switch)"
		aria-label="Workspaces"
		aria-haspopup="menu"
		aria-expanded={at !== null}
		bind:this={trigger}
		onclick={() => (at === null ? void open() : close())}
	>
		<LayersIcon size={15} />
	</button>
	{#if at !== null}
		<div
			class="menu"
			role="menu"
			aria-label="Workspaces"
			bind:this={menu}
			style:left="{at.left}px"
			style:top="{at.top}px"
		>
			<div class="list">
				{#each workspacePicker.entries as meta (meta.id)}
					{@const current = meta.id === currentWorkspaceId()}
					<button
						type="button"
						class="item"
						role="menuitemradio"
						aria-checked={current}
						onclick={() => void pick(meta)}
					>
						<span class="dot" style:background={meta.color ?? defaultWorkspaceColor(meta.id)}></span>
						<span class="name">{meta.name}</span>
						{#if current}
							<CheckIcon size={12} />
						{/if}
					</button>
				{/each}
			</div>
			{#if workspacePicker.error !== null}
				<p class="error" role="alert">{workspacePicker.error}</p>
			{/if}
			<div class="rule"></div>
			<button
				type="button"
				class="item"
				role="menuitem"
				onclick={() => {
					close();
					workspaceCreate.open();
				}}
			>
				<PlusIcon size={12} />
				<span class="name">New workspace…</span>
			</button>
			<button
				type="button"
				class="item"
				role="menuitem"
				onclick={() => {
					close();
					void workspacePicker.open();
				}}
			>
				<span class="blank"></span>
				<span class="name">Rename or remove…</span>
			</button>
		</div>
	{/if}
</div>

<style>
	.workspace-menu {
		display: flex;
		flex: none;
	}
	button {
		border: 0;
		background: transparent;
		font: inherit;
		cursor: pointer;
	}
	.trigger {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 32px;
		height: 26px;
		padding: 0;
		border-radius: var(--m-radius-pill);
		color: var(--m-fg-muted);
	}
	.trigger:hover {
		background: var(--m-wash-hover);
		color: var(--m-fg);
	}
	.trigger.open {
		background: var(--m-wash-selected);
		color: var(--m-fg);
	}
	.trigger :global(svg),
	.item :global(svg) {
		flex: none;
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.menu {
		position: fixed;
		z-index: 40;
		width: 240px;
		padding: var(--m-space-1);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-lg);
		background: var(--m-bg-2);
		box-shadow: var(--m-shadow-pop);
	}
	.list {
		max-height: 50vh;
		overflow-y: auto;
	}
	.item {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		width: 100%;
		height: 30px;
		padding: 0 var(--m-space-2);
		border-radius: var(--m-radius-md);
		color: var(--m-fg);
		font-size: var(--m-text-sm);
		text-align: left;
	}
	.item:hover,
	.item:focus-visible {
		background: var(--m-bg-3);
	}
	.item:focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: -2px;
	}
	.dot {
		flex: none;
		width: 8px;
		height: 8px;
		margin: 0 2px;
		border-radius: 50%;
	}
	.blank {
		flex: none;
		width: 12px;
	}
	.rule {
		height: 1px;
		margin: var(--m-space-1) 0;
		background: var(--m-border);
	}
	.error {
		margin: 0;
		padding: var(--m-space-1) var(--m-space-2);
		color: var(--m-danger);
		font-size: var(--m-text-sm);
	}
</style>
