<script lang="ts">
	// The left panel: the projects, then the active one's files or its git.
	import FilesPanel from './FilesPanel.svelte';
	import FolderBars from './FolderBars.svelte';
	import InboxButton from './InboxButton.svelte';
	import ScmPanel from './ScmPanel.svelte';
	import { workspace } from '../state.svelte';

	type Props = {
		onPickFolder: () => void | Promise<void>;
	};
	let { onPickFolder }: Props = $props();

	let projectsPane: HTMLDivElement | undefined = $state();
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
	<div class="top">
		<div class="tabs" role="tablist" aria-label="Sidebar">
			<button
				type="button"
				class="tab"
				class:active={!workspace.scmFilterOn}
				role="tab"
				aria-selected={!workspace.scmFilterOn}
				onclick={() => workspace.setScmFilter(false)}
			>
				Files
			</button>
			<button
				type="button"
				class="tab"
				class:active={workspace.scmFilterOn}
				role="tab"
				aria-selected={workspace.scmFilterOn}
				onclick={() => workspace.setScmFilter(true)}
			>
				Git
				{#if changeCount > 0}
					<span class="count" title="{changeCount} changed file{changeCount === 1 ? '' : 's'}">{changeCount}</span>
				{/if}
			</button>
		</div>
		{#if workspace.workspace}
			<InboxButton />
		{/if}
	</div>
	<div class="projects-pane" bind:this={projectsPane}>
		<FolderBars {onPickFolder} />
	</div>
	{#if workspace.activeFolder}
		<!-- Hidden rather than unmounted, so a half-made commit survives a
		     look at the files. Re-mounted per folder so the draft and the
		     branch label can't leak across folder switches. -->
		<div class="git" class:hidden={!workspace.scmFilterOn}>
			{#key workspace.activeFolderPath}
				<ScmPanel />
			{/key}
		</div>
		<FilesPanel />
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
	.top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 40px;
		flex: none;
		padding: 0 var(--m-space-2);
	}
	.tabs {
		display: flex;
		gap: 2px;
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
	.git {
		flex: 0 1 auto;
		max-height: 60%;
		overflow-y: auto;
		scrollbar-width: thin;
	}
	.git.hidden {
		display: none;
	}
</style>
