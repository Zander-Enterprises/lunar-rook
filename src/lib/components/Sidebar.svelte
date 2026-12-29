<script lang="ts">
	// The left panel: the screen buttons and the projects, then the active
	// project's files or git, or on the Chat screen its sessions.
	import FilesPanel from './FilesPanel.svelte';
	import FolderBars from './FolderBars.svelte';
	import GraphPanel from './GraphPanel.svelte';
	import NavBar from './NavBar.svelte';
	import ScmPanel from './ScmPanel.svelte';
	import SessionList from './SessionList.svelte';
	import { screen } from '../screen.svelte';
	import { workspace } from '../state.svelte';

	type Props = {
		onPickFolder: () => void | Promise<void>;
	};
	let { onPickFolder }: Props = $props();

	let projectsPane: HTMLDivElement | undefined = $state();
	const onChat = $derived(screen.isChat);
	const changeCount = $derived(workspace.scmFilterPaths.length);

	// Keep the active project in view when it changes from elsewhere
	// (palette, a session opening another folder).
	$effect(() => {
		void workspace.activeFolderPath;
		queueMicrotask(() => {
			projectsPane?.querySelector('.bar.active')?.scrollIntoView({ block: 'nearest' });
		});
	});

	// Asked for focus with no folder open: the one thing to do here is
	// add one. With a folder, the file tree takes the focus itself.
	$effect(() => {
		if (workspace.sidebarFocusTick === 0) {
			return;
		}
		queueMicrotask(() => {
			projectsPane?.querySelector<HTMLElement>('[data-folder-add-button]')?.focus();
		});
	});

	// Esc inside the sidebar yanks focus back to the active editor —
	// VSCode's behavior. Skipped while the user is typing in an
	// input/textarea so Esc still serves its native "clear/close"
	// role there.
	function onKeyDown(event: KeyboardEvent) {
		if (event.key !== 'Escape') {
			return;
		}
		const ae = document.activeElement;
		if (ae instanceof HTMLInputElement || ae instanceof HTMLTextAreaElement) {
			return;
		}
		event.preventDefault();
		workspace.requestEditorFocus();
	}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="sidebar" data-region="files" tabindex="-1" onkeydown={onKeyDown}>
	<NavBar />
	{#if !onChat}
		<div class="tabs" role="tablist" aria-label="Sidebar">
			<button
				type="button"
				class="tab"
				class:active={workspace.sidebarTab === 'files'}
				role="tab"
				aria-selected={workspace.sidebarTab === 'files'}
				onclick={() => workspace.setSidebarTab('files')}
			>
				Files
			</button>
			<button
				type="button"
				class="tab"
				class:active={workspace.scmFilterOn}
				role="tab"
				aria-selected={workspace.scmFilterOn}
				onclick={() => workspace.setSidebarTab('git')}
			>
				Git
				{#if changeCount > 0}
					<span class="count" title="{changeCount} changed file{changeCount === 1 ? '' : 's'}">{changeCount}</span>
				{/if}
			</button>
			<button
				type="button"
				class="tab"
				class:active={workspace.sidebarTab === 'graph'}
				role="tab"
				aria-selected={workspace.sidebarTab === 'graph'}
				onclick={() => workspace.setSidebarTab('graph')}>Graph</button
			>
		</div>
	{/if}
	<div class="projects-pane" class:lead={onChat} bind:this={projectsPane}>
		<FolderBars {onPickFolder} />
	</div>
	{#if workspace.activeFolder}
		<div class="stack">
			<!-- Unseen on the Chat screen but still laid out: open folders,
			     scroll position and a half-made commit survive the trip. -->
			<div class="layer" class:hidden={onChat || workspace.sidebarTab === 'graph'}>
				<!-- Re-mounted per folder so the draft and the branch label
				     can't leak across folder switches. -->
				<div class="git" class:hidden={!workspace.scmFilterOn}>
					{#key workspace.activeFolderPath}
						<ScmPanel />
					{/key}
				</div>
				<div class="files" class:hidden={workspace.scmFilterOn && workspace.canSelectChanges}>
					<FilesPanel />
				</div>
			</div>
			{#if workspace.sidebarTab === 'graph' && workspace.activeFolderPath}
				<div class="layer" class:hidden={onChat}>
					{#key workspace.activeFolderPath}
						<GraphPanel folder={workspace.activeFolderPath} />
					{/key}
				</div>
			{/if}
			{#if onChat}
				<div class="layer">
					<SessionList />
				</div>
			{/if}
		</div>
	{/if}
</div>

<style>
	.sidebar {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-width: 0;
		outline: none;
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
		border-radius: var(--m-radius-md);
		background: transparent;
		color: var(--m-fg-muted);
		font-size: var(--m-text-md);
		font-weight: 500;
		cursor: pointer;
	}
	.tab:hover {
		color: var(--m-fg);
	}
	.tab.active {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.count {
		color: var(--m-fg-muted);
		font-size: var(--m-text-xs);
		font-variant-numeric: tabular-nums;
	}
	/* However many projects are open, the files keep most of the room. */
	.projects-pane {
		flex: 0 0 auto;
		max-height: 35%;
		overflow-y: auto;
		scrollbar-width: thin;
	}
	/* Nothing above it but the nav bar. */
	.projects-pane.lead {
		padding-top: var(--m-space-2);
	}
	.stack {
		position: relative;
		flex: 1;
		min-height: 0;
	}
	.layer {
		position: absolute;
		inset: 0;
		display: flex;
		flex-direction: column;
	}
	.layer.hidden {
		visibility: hidden;
		pointer-events: none;
	}
	.git {
		flex: 0 1 auto;
		max-height: 60%;
		overflow-y: auto;
		scrollbar-width: thin;
	}
	.git:has(:global(.checklist)) {
		flex: 1;
		max-height: none;
		min-height: 0;
	}
	.files {
		display: flex;
		flex: 1;
		min-height: 0;
		flex-direction: column;
	}
	.files.hidden,
	.git.hidden {
		display: none;
	}
</style>
