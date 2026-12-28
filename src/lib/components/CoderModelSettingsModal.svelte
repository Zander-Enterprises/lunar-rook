<script lang="ts">
	// The model settings: a page each for the models, the accounts they come
	// from, instructions, tools, and the rest. Changes save as they are made.
	import { onMount } from 'svelte';
	import { coder } from '../coder.svelte';
	import type { CoderModelSettings, ProviderKind } from '../protocol';
	import { formatError } from '../protocol';
	import CloseIcon from './icons/CloseIcon.svelte';
	import AccountsPage from './settings/AccountsPage.svelte';
	import AdvancedPage from './settings/AdvancedPage.svelte';
	import InstructionsPage from './settings/InstructionsPage.svelte';
	import JobsPage from './settings/JobsPage.svelte';
	import ModelsPage from './settings/ModelsPage.svelte';
	import MemoryPage from './settings/MemoryPage.svelte';
	import SkillsPage from './settings/SkillsPage.svelte';
	import ToolsPage from './settings/ToolsPage.svelte';

	type Props = {
		onClose: () => void;
		/** Open straight on this kind's add form. */
		addKind?: ProviderKind | null;
	};
	let { onClose, addKind = null }: Props = $props();

	const PAGES = ['Models', 'Jobs', 'Accounts', 'Instructions', 'Memory', 'Skills', 'Tools', 'Advanced'] as const;

	// svelte-ignore state_referenced_locally
	let page = $state<(typeof PAGES)[number]>(addKind === null ? 'Models' : 'Accounts');
	let adding = $state(false);
	let error = $state<string | null>(null);
	let card: HTMLDivElement | undefined = $state();

	onMount(() => {
		card?.focus();
		void coder.loadModelSettings().then(() => coder.loadCatalogs());
	});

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
			onClose();
			return;
		}
		page = 'Models';
		// Its models are on the list by themselves until the user has their own.
		adding = !ready || (coder.modelSettings?.model_list ?? []).length > 0;
	}

	function onKeyDown(event: KeyboardEvent): void {
		if (event.key === 'Escape') {
			event.stopPropagation();
			onClose();
		}
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
	class="overlay"
	role="presentation"
	onclick={(event) => {
		if (event.target === event.currentTarget) {
			onClose();
		}
	}}
>
	<div
		class="card"
		role="dialog"
		aria-modal="true"
		aria-label="Model settings"
		tabindex="-1"
		bind:this={card}
		onkeydown={onKeyDown}
	>
		<nav aria-label="Settings">
			{#each PAGES as name (name)}
				<button
					type="button"
					class:active={page === name}
					aria-current={page === name ? 'page' : undefined}
					onclick={() => {
						page = name;
						adding = false;
					}}>{name}</button
				>
			{/each}
		</nav>
		<div class="settings-page">
			{#if error !== null}
				<p class="error" role="alert">Not saved: {error}</p>
			{/if}
			{#if page === 'Models'}
				<ModelsPage bind:adding {save} onAddAccount={() => (page = 'Accounts')} />
			{:else if page === 'Jobs'}
				<JobsPage {save} />
			{:else if page === 'Accounts'}
				<AccountsPage {addKind} {onAdded} {onClose} />
			{:else if page === 'Instructions'}
				<InstructionsPage />
			{:else if page === 'Memory'}
				<MemoryPage />
			{:else if page === 'Skills'}
				<SkillsPage />
			{:else if page === 'Tools'}
				<ToolsPage />
			{:else}
				<AdvancedPage {save} />
			{/if}
		</div>
		<button type="button" class="close" title="Close (Esc)" aria-label="Close" onclick={onClose}>
			<CloseIcon size={15} />
		</button>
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
		position: relative;
		display: flex;
		width: min(780px, calc(100% - 32px));
		height: min(600px, calc(100% - 32px));
		overflow: hidden;
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-lg);
		background: var(--m-bg);
		box-shadow: var(--m-shadow-pop);
		font-size: var(--m-text-md);
		outline: none;
	}
	nav {
		display: flex;
		flex: 0 0 150px;
		flex-direction: column;
		gap: 2px;
		padding: var(--m-space-3) var(--m-space-2);
		border-right: 1px solid var(--m-border);
	}
	nav button,
	.close {
		height: 30px;
		padding: 0 var(--m-space-3);
		border: 0;
		border-radius: var(--m-radius-md);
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
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.close {
		position: absolute;
		top: var(--m-space-3);
		right: var(--m-space-3);
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 30px;
		padding: 0;
	}

	/* The look the pages share. */
	.settings-page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--m-space-4);
		min-width: 0;
		padding: var(--m-space-4) 56px var(--m-space-4) var(--m-space-4);
		overflow-y: auto;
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
			font-size: var(--m-text-sm);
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
			font-size: var(--m-text-sm);
			text-overflow: ellipsis;
			white-space: nowrap;
		}
		.detail.warn {
			color: var(--m-warning);
		}
		.default {
			padding: 0 var(--m-space-2);
			font-size: var(--m-text-sm);
		}
		button {
			flex: none;
			height: 30px;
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
			font-size: var(--m-text-sm);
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
			height: 34px;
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
