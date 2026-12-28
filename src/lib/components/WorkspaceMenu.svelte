<script lang="ts">
	// The current workspace's name in the nav bar, and the way to the others.
	// Renaming, colours and removing stay in the full switcher.
	import { tick } from 'svelte';
	import type { WorkspaceMeta } from '../protocol';
	import { workspace } from '../state.svelte';
	import { currentWorkspaceId } from '../workspace-id';
	import { workspaceCreate } from '../workspaceCreate.svelte';
	import { defaultWorkspaceColor, workspacePicker } from '../workspacePicker.svelte';
	import CheckIcon from './icons/CheckIcon.svelte';
	import ChevronDownIcon from './icons/ChevronDownIcon.svelte';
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
		aria-haspopup="menu"
		aria-expanded={at !== null}
		bind:this={trigger}
		onclick={() => (at === null ? void open() : close())}
	>
		<span class="name">{workspace.workspaceName ?? 'Workspace'}</span>
		<ChevronDownIcon size={12} />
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
		min-width: 0;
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
		gap: 4px;
		min-width: 0;
		height: 26px;
		padding: 0 var(--m-space-2);
		border-radius: var(--m-radius-md);
		color: var(--m-fg-muted);
		font-size: var(--m-text-sm);
		font-weight: 500;
	}
	.trigger:hover,
	.trigger.open {
		background: var(--m-bg-3);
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
		outline: none;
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
