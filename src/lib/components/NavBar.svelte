<script lang="ts">
	// The thin bar across the top of the window, on every screen: the
	// workspaces, one button per screen, the inbox, which opens a tab, and the
	// settings, all the same size. In the middle, the way into the command
	// palette.
	import type { Component } from 'svelte';
	import { palette } from '../commands.svelte';
	import { coder } from '../coder.svelte';
	import { screen, type ScreenId } from '../screen.svelte';
	import { workspace } from '../state.svelte';
	import CodeIcon from './icons/CodeIcon.svelte';
	import CommentIcon from './icons/CommentIcon.svelte';
	import IssueIcon from './icons/IssueIcon.svelte';
	import NotesIcon from './icons/NotesIcon.svelte';
	import CoordinatorIcon from './icons/CoordinatorIcon.svelte';
	import LocalRook from './LocalRook.svelte';
	import InboxButton from './InboxButton.svelte';
	import SearchIcon from './icons/SearchIcon.svelte';
	import SettingsIcon from './icons/SettingsIcon.svelte';
	import WorkspaceMenu from './WorkspaceMenu.svelte';

	const ITEMS: readonly { id: ScreenId; label: string; Icon: Component<{ size?: number }> }[] = [
		{ id: 'editor', label: 'Editor', Icon: CodeIcon },
		{ id: 'chat', label: 'Chat', Icon: CommentIcon },
		{ id: 'notes', label: 'Notes', Icon: NotesIcon },
		{ id: 'sessions', label: 'Sessions', Icon: CoordinatorIcon },
		{ id: 'issues', label: 'Issues', Icon: IssueIcon },
	];

	// The chats of OpenCode are the chat screen too.
	const current = $derived(screen.isChat ? 'chat' : screen.current);
</script>

<nav aria-label="Navigation">
	<div class="screens">
		<WorkspaceMenu />
		{#each ITEMS as { id, label, Icon } (id)}
			<button
				type="button"
				class:active={current === id}
				title={label}
				aria-label={label}
				aria-current={current === id ? 'page' : undefined}
				onclick={() => screen.show(id)}
			>
				<Icon size={15} />
			</button>
		{/each}
		{#if workspace.workspace}
			<InboxButton />
			{#if workspace.activeFolderPath}
				{#key workspace.activeFolderPath}
					<LocalRook folder={workspace.activeFolderPath} />
				{/key}
			{/if}
		{/if}
		<button
			type="button"
			class:active={coder.settings !== null}
			title="Settings"
			aria-label="Settings"
			aria-haspopup="dialog"
			onclick={() => coder.openSettings(null, 'General')}
		>
			<SettingsIcon size={15} />
		</button>
	</div>
	<button
		type="button"
		class="search"
		aria-label="Search commands and chats"
		aria-haspopup="dialog"
		onclick={() => palette.show('commands')}
	>
		<SearchIcon size={14} />
		<span>Search commands and chats</span>
		<kbd>Ctrl K</kbd>
	</button>
</nav>

<style>
	/* Equal sides keep the search in the middle of the window. */
	nav {
		display: grid;
		grid-template-columns: minmax(max-content, 1fr) minmax(0, 480px) 1fr;
		align-items: center;
		gap: var(--m-space-2);
		box-sizing: border-box;
		height: var(--m-nav-height);
		padding: 0 var(--m-space-2);
		background: var(--m-bg-1);
		border-bottom: 1px solid var(--m-border);
	}
	.screens {
		display: flex;
		gap: 2px;
	}
	.screens > button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: 0 1 32px;
		width: 32px;
		height: 26px;
		padding: 0;
		border: 0;
		border-radius: var(--m-radius-pill);
		background: transparent;
		color: var(--m-fg-muted);
		cursor: pointer;
	}
	.screens > button:hover {
		background: var(--m-wash-hover);
		color: var(--m-fg);
	}
	.screens > button.active {
		background: var(--m-wash-selected);
		color: var(--m-fg);
	}
	.screens > button[aria-current] {
		position: relative;
	}
	.screens > button[aria-current]::before {
		content: '';
		position: absolute;
		left: 3px;
		width: 4px;
		height: 4px;
		border-radius: 50%;
		background: var(--m-current);
	}
	.search {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-width: 0;
		height: 26px;
		padding: 0 var(--m-space-2);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-pill);
		background: var(--m-bg);
		color: var(--m-fg-muted);
		font: inherit;
		font-size: var(--m-text-sm);
		text-align: left;
		cursor: pointer;
	}
	.search:hover {
		background: var(--m-wash-hover);
		color: var(--m-fg);
	}
	.search span {
		flex: 1;
		letter-spacing: -0.024em;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.search kbd {
		flex: none;
		font-family: var(--m-font-mono);
		font-size: var(--m-text-xs);
	}
</style>
