<script lang="ts">
	// The thin bar at the top of the sidebar: the workspace, then one
	// button per screen, with room for more. The inbox sits apart, at the
	// far end: it opens a tab.
	import type { Component } from 'svelte';
	import { screen, type ScreenId } from '../screen.svelte';
	import { workspace } from '../state.svelte';
	import CodeIcon from './icons/CodeIcon.svelte';
	import CommentIcon from './icons/CommentIcon.svelte';
	import NotesIcon from './icons/NotesIcon.svelte';
	import InboxButton from './InboxButton.svelte';
	import WorkspaceMenu from './WorkspaceMenu.svelte';

	const ITEMS: readonly { id: ScreenId; label: string; Icon: Component<{ size?: number }> }[] = [
		{ id: 'editor', label: 'Editor', Icon: CodeIcon },
		{ id: 'chat', label: 'Chat', Icon: CommentIcon },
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
			onclick={() => screen.show(id)}
		>
			<Icon size={15} />
		</button>
	{/each}
	<span class="room"></span>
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
	.room {
		flex: 1;
	}
</style>
