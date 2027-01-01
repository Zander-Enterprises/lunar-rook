<script lang="ts">
	// The settings: a list of sections, basic first, and one page at a time.
	import { onMount, tick } from 'svelte';
	import { coder } from '../coder.svelte';
	import type { CoderModelSettings, ProviderKind } from '../protocol';
	import { workspacePicker } from '../workspacePicker.svelte';
	import { formatError } from '../protocol';
	import CloseIcon from './icons/CloseIcon.svelte';
	import AccountsPage from './settings/AccountsPage.svelte';
	import AdvancedPage from './settings/AdvancedPage.svelte';
	import AppearancePage from './settings/AppearancePage.svelte';
	import GeneralPage from './settings/GeneralPage.svelte';
	import InstructionsPage from './settings/InstructionsPage.svelte';
	import JobsPage from './settings/JobsPage.svelte';
	import ModelsPage from './settings/ModelsPage.svelte';
	import MemoryPage from './settings/MemoryPage.svelte';
	import SkillsPage from './settings/SkillsPage.svelte';
	import ToolsPage from './settings/ToolsPage.svelte';
	import { trackUnsaved } from './settings/unsaved';
	import { PAGE_GROUPS, type SettingsPage } from './settings/pages';

	type Props = {
		onClose: () => void;
		/** Open straight on this kind's add form. */
		addKind?: ProviderKind | null;
		initialPage?: SettingsPage;
	};
	let { onClose, addKind = null, initialPage = 'General' }: Props = $props();

	const hasUnsaved = trackUnsaved();

	// svelte-ignore state_referenced_locally
	const firstPage: SettingsPage = addKind === null ? initialPage : 'Accounts';
	let page = $state<SettingsPage>(firstPage);
	// Visited pages stay mounted, so what was typed in one survives a look at another.
	let visited = $state<SettingsPage[]>([firstPage]);
	let adding = $state(false);
	/** What to do once the user agrees to discard unsaved input. */
	let leaving = $state<(() => void) | null>(null);
	let error = $state<string | null>(null);
	let card: HTMLDivElement | undefined = $state();
	let keepButton: HTMLButtonElement | undefined = $state();
	let focusBeforeAsking: Element | null = null;

	onMount(() => {
		const opener = document.activeElement;
		card?.focus();
		void coder.loadModelSettings().then(() => coder.loadCatalogs());
		return () => {
			if (opener instanceof HTMLElement && opener.isConnected) {
				opener.focus();
			}
		};
	});

	function open(next: SettingsPage): void {
		page = next;
		if (!visited.includes(next)) {
			visited.push(next);
		}
		void tick().then(() => keepFocusInside(document.activeElement));
	}

	/** Focus on a hidden or removed control would leave Escape unheard. */
	function keepFocusInside(wanted: Element | null): void {
		const isUsable = wanted instanceof HTMLElement && card?.contains(wanted) && !wanted.closest('[hidden]');
		(isUsable ? wanted : card)?.focus();
	}

	function leave(then: () => void): void {
		if (!hasUnsaved()) {
			then();
			return;
		}
		if (leaving === null) {
			focusBeforeAsking = document.activeElement;
		}
		leaving = then;
		void tick().then(() => keepButton?.focus());
	}

	function keepEditing(): void {
		leaving = null;
		void tick().then(() => keepFocusInside(focusBeforeAsking));
	}

	function close(): void {
		leave(onClose);
	}

	/** Close the dialog for something that takes its place. */
	function closeFor(next: () => void): void {
		leave(() => {
			onClose();
			next();
		});
	}

	function editWorkspace(): void {
		closeFor(() => void workspacePicker.open());
	}

	// One at a time, so a quick second change builds on the first.
	let saving: Promise<void> = Promise.resolve();
	function save(change: (now: CoderModelSettings) => CoderModelSettings): Promise<void> {
		saving = saving.then(async () => {
			if (coder.modelSettings === null) {
				return;
			}
			error = null;
			try {
				await coder.saveModelSettings(change(coder.modelSettings));
			} catch (err) {
				error = formatError(err);
			}
		});
		return saving;
	}

	function onAdded(ready: boolean): void {
		if (ready && addKind !== null) {
			close();
			return;
		}
		open('Models');
		// Its models are on the list by themselves until the user has their own.
		adding = !ready || (coder.modelSettings?.model_list ?? []).length > 0;
	}

	function onKeyDown(event: KeyboardEvent): void {
		if (event.key !== 'Escape') {
			return;
		}
		event.stopPropagation();
		if (leaving !== null) {
			keepEditing();
			return;
		}
		close();
	}

	// With nothing focused, the key never reaches the dialog.
	function onStrayKeyDown(event: KeyboardEvent): void {
		if (event.target === document.body) {
			onKeyDown(event);
		}
	}
</script>

<svelte:window onkeydown={onStrayKeyDown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
	class="overlay"
	role="presentation"
	onclick={(event) => {
		if (event.target === event.currentTarget) {
			close();
		}
	}}
>
	<div
		class="card"
		role="dialog"
		aria-modal="true"
		aria-label="Settings"
		tabindex="-1"
		bind:this={card}
		onkeydown={onKeyDown}
	>
		<header>
			<h2>Settings</h2>
			<button type="button" class="close" title="Close (Esc)" aria-label="Close" onclick={close}>
				<CloseIcon size={16} />
			</button>
		</header>
		{#if leaving !== null}
			<div class="discard" role="alertdialog" aria-label="Discard unsaved changes?">
				<span>Some of what you typed is not saved.</span>
				<button type="button" bind:this={keepButton} onclick={keepEditing}>Keep editing</button>
				<button type="button" class="danger" onclick={() => leaving?.()}>Discard</button>
			</div>
		{/if}
		<div class="body">
			<nav aria-label="Settings sections">
				{#each PAGE_GROUPS as group (group[0])}
					<div class="group">
						{#each group as name (name)}
							<button
								type="button"
								class:active={page === name}
								aria-current={page === name ? 'page' : undefined}
								onclick={() => open(name)}>{name}</button
							>
						{/each}
					</div>
				{/each}
			</nav>
			{#each visited as name (name)}
				<div class="settings-page" hidden={page !== name}>
					{#if error !== null}
						<p class="error" role="alert">Not saved: {error}</p>
					{/if}
					{#if name === 'General'}
						<GeneralPage onOpen={open} onEditWorkspace={editWorkspace} />
					{:else if name === 'Appearance & editor'}
						<AppearancePage />
					{:else if name === 'Models'}
						<ModelsPage bind:adding {save} onAddAccount={() => open('Accounts')} />
					{:else if name === 'Jobs'}
						<JobsPage {save} />
					{:else if name === 'Accounts'}
						<AccountsPage {addKind} {onAdded} {closeFor} />
					{:else if name === 'Instructions'}
						<InstructionsPage />
					{:else if name === 'Memory'}
						<MemoryPage />
					{:else if name === 'Skills'}
						<SkillsPage />
					{:else if name === 'Tools'}
						<ToolsPage />
					{:else}
						<AdvancedPage {save} />
					{/if}
				</div>
			{/each}
		</div>
	</div>
</div>

<style>
	.overlay {
		position: fixed;
		inset: 0;
		z-index: 50;
		display: flex;
		align-items: center;
		justify-content: center;
		background: rgba(0, 0, 0, 0.6);
	}
	.card {
		display: flex;
		flex-direction: column;
		width: min(960px, calc(100% - 32px));
		height: min(720px, calc(100% - 32px));
		overflow: hidden;
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		background: var(--m-bg);
		box-shadow: var(--m-shadow-pop);
		font-size: var(--m-text-md);
		outline: none;
	}
	header {
		display: flex;
		flex: 0 0 56px;
		align-items: center;
		justify-content: space-between;
		padding: 0 var(--m-space-3) 0 var(--m-space-4);
		border-bottom: 1px solid var(--m-border);
	}
	h2 {
		margin: 0;
		font-size: 18px;
		font-weight: 600;
		line-height: 26px;
	}
	.discard {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		padding: var(--m-space-2) var(--m-space-4);
		border-bottom: 1px solid var(--m-border);
		color: var(--m-warning);
	}
	.discard span {
		flex: 1;
	}
	.body {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	nav {
		display: flex;
		flex: 0 0 208px;
		flex-direction: column;
		gap: var(--m-space-3);
		overflow-y: auto;
		padding: var(--m-space-3) var(--m-space-2);
		background: var(--m-bg-1);
		border-right: 1px solid var(--m-border);
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	nav button,
	.close,
	.discard button {
		height: 36px;
		padding: 0 var(--m-space-3);
		border: 0;
		border-left: 2px solid transparent;
		border-radius: var(--m-radius-sm);
		background: transparent;
		color: var(--m-fg-muted);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	nav button:hover,
	.close:hover {
		color: var(--m-fg);
	}
	nav button.active {
		border-left-color: var(--m-current);
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.close {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 32px;
		height: 32px;
		padding: 0;
		border: 0;
	}
	.discard button {
		height: 32px;
		border: 1px solid var(--m-border-strong);
		color: var(--m-fg);
	}
	.discard button.danger {
		color: var(--m-danger);
	}
	button:focus-visible {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
	@media (max-width: 760px) {
		nav {
			flex-basis: 176px;
		}
		.settings-page {
			padding: 20px;
		}
	}

	/* The look the pages share. */
	.settings-page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--m-space-4);
		min-width: 0;
		padding: 32px;
		overflow-y: auto;
	}
	.settings-page[hidden] {
		display: none;
	}
	.settings-page :global {
		h3,
		h4,
		p {
			margin: 0;
		}
		h3 {
			font-size: var(--m-text-lg);
			font-weight: 600;
		}
		h4 {
			font-size: var(--m-text-md);
			font-weight: 600;
		}
		section {
			display: flex;
			flex-direction: column;
			gap: var(--m-space-2);
		}
		form {
			display: flex;
			flex-direction: column;
			gap: var(--m-space-4);
		}
		form.inline {
			flex-direction: row;
			gap: var(--m-space-2);
		}
		.page-head {
			display: flex;
			align-items: flex-start;
			justify-content: space-between;
			gap: var(--m-space-3);
		}
		.hint {
			color: var(--m-fg-muted);
			font-size: var(--m-text-md);
			line-height: 1.5;
		}
		.error {
			color: var(--m-danger);
		}
		.ok {
			color: var(--m-success);
		}
		.warn {
			color: var(--m-warning);
		}
		.row {
			display: flex;
			flex: none;
			align-items: center;
			gap: var(--m-space-2);
			width: 100%;
			min-height: 36px;
			padding: 0 var(--m-space-2);
			border-radius: var(--m-radius-md);
			background: transparent;
			text-align: left;
		}
		.row:hover {
			background: var(--m-bg-2);
		}
		.name {
			flex: 1 1 auto;
			min-width: 0;
			overflow: hidden;
			text-overflow: ellipsis;
			white-space: nowrap;
		}
		.detail {
			flex: 0 1 auto;
			min-width: 0;
			overflow: hidden;
			color: var(--m-fg-subtle);
			font-size: var(--m-text-md);
			text-overflow: ellipsis;
			white-space: nowrap;
		}
		.detail.warn {
			color: var(--m-warning);
		}
		.default {
			padding: 0 var(--m-space-2);
			font-size: var(--m-text-md);
		}
		button {
			flex: none;
			height: 32px;
			padding: 0 var(--m-space-3);
			border: 0;
			border-radius: var(--m-radius-md);
			background: var(--m-bg-3);
			color: var(--m-fg);
			font: inherit;
			cursor: pointer;
		}
		button:hover:not(:disabled) {
			filter: brightness(1.2);
		}
		button:disabled {
			opacity: 0.45;
			cursor: default;
		}
		button.primary {
			background: var(--m-accent);
			color: var(--m-bg);
			font-weight: 500;
		}
		button.quiet {
			height: 26px;
			padding: 0 var(--m-space-2);
			background: transparent;
			color: var(--m-fg-muted);
			font-size: var(--m-text-md);
		}
		button.quiet:hover:not(:disabled) {
			background: var(--m-bg-3);
			color: var(--m-fg);
		}
		button.icon {
			display: inline-flex;
			align-items: center;
			padding: 0 6px;
		}
		button.danger {
			background: transparent;
			color: var(--m-danger);
		}
		.chips {
			display: flex;
			flex-wrap: wrap;
			gap: 6px;
		}
		.chips button.active {
			background: var(--m-accent);
			color: var(--m-bg);
		}
		.field {
			display: flex;
			flex-direction: column;
			gap: 6px;
		}
		.field .check {
			display: flex;
			align-items: center;
			gap: var(--m-space-2);
		}
		input:not([type='checkbox']),
		select,
		textarea {
			box-sizing: border-box;
			flex: none;
			width: 100%;
			height: 32px;
			padding: 0 var(--m-space-3);
			border: 1px solid transparent;
			border-radius: var(--m-radius-md);
			background-color: var(--m-bg-2);
			color: var(--m-fg);
			font: inherit;
		}
		form.inline input {
			flex: 1;
			width: auto;
			min-width: 0;
		}
		.web-key-row input {
			flex: 1;
		}
		input[type='checkbox'] {
			accent-color: var(--m-accent);
		}
		select {
			padding-right: 32px;
			appearance: none;
			background-image: url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 12 12'><path fill='none' stroke='%23888' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round' d='M3 4.5l3 3 3-3'/></svg>");
			background-position: right 10px center;
			background-repeat: no-repeat;
			background-size: 12px;
		}
		textarea {
			height: auto;
			padding: var(--m-space-3);
			line-height: 1.5;
			resize: vertical;
		}
		input:not([type='checkbox']):focus,
		select:focus,
		textarea:focus {
			border-color: var(--m-border-strong);
			outline: none;
		}
		input.number {
			flex: none;
			width: 100px;
			height: 28px;
		}
		.actions {
			display: flex;
			align-items: center;
			gap: var(--m-space-2);
		}
		.gap {
			flex: 1;
		}
		.code {
			font-family: var(--m-font-mono, monospace);
			font-size: var(--m-text-lg);
			letter-spacing: 1px;
		}
		code {
			font-size: 0.95em;
		}
		a {
			color: inherit;
		}
	}
</style>
