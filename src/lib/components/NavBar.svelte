<script lang="ts">
	// The thin bar at the top left: the workspaces, one button per screen,
	// then the inbox, which opens a tab. All the same size and packed to the
	// left, so none moves when the screen changes the bar's width.
	import type { Component } from 'svelte';
	import { showOpenCode } from '../openCode.svelte';
	import { screen, type ScreenId } from '../screen.svelte';
	import { workspace } from '../state.svelte';
	import CodeIcon from './icons/CodeIcon.svelte';
	import CommentIcon from './icons/CommentIcon.svelte';
	import NotesIcon from './icons/NotesIcon.svelte';
	import OpenCodeIcon from './icons/OpenCodeIcon.svelte';
	import InboxButton from './InboxButton.svelte';
	import WorkspaceMenu from './WorkspaceMenu.svelte';

	const ITEMS: readonly { id: ScreenId; label: string; Icon: Component<{ size?: number }> }[] = [
		{ id: 'editor', label: 'Editor', Icon: CodeIcon },
		{ id: 'chat', label: 'Chat', Icon: CommentIcon },
		{ id: 'opencode', label: 'OpenCode', Icon: OpenCodeIcon },
		{ id: 'notes', label: 'Notes', Icon: NotesIcon },
	];
</script>

<nav aria-label="Navigation">
	<WorkspaceMenu />
	{#each ITEMS as { id, label, Icon } (id)}
		<button
			type="button"
			class:active={screen.current === id}
			title={label}
			aria-label={label}
			aria-current={screen.current === id ? 'page' : undefined}
			onclick={() => (id === 'opencode' ? void showOpenCode() : screen.show(id))}
		>
			<Icon size={15} />
		</button>
	{/each}
	{#if workspace.workspace}
		<InboxButton />
	{/if}
</nav>

<style>
	nav {
		display: flex;
		align-items: center;
		gap: 2px;
		flex: none;
		height: 36px;
		padding: 0 var(--m-space-2);
		border-bottom: 1px solid var(--m-border);
	}
	nav > button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 32px;
		height: 26px;
		padding: 0;
		border: 0;
		border-radius: var(--m-radius-md);
		background: transparent;
		color: var(--m-fg-muted);
		cursor: pointer;
	}
	nav > button:hover {
		color: var(--m-fg);
	}
	nav > button.active {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
</style>
