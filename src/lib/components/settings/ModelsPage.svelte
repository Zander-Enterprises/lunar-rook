<script lang="ts">
	// The models to choose from, which one new chats start with, and
	// adding more from the accounts (ADR 0139). Every change is saved at once.
	import { coder, FIXED_REASONING_EFFORTS } from '../../coder.svelte';
	import {
		accountCatalog,
		defaultModel,
		distinctAccounts,
		hubCatalog,
		isReady,
		sameModel,
		toPick,
		withDefaultModel,
		type CatalogModel,
		type ListedModel,
		type ModelRef,
	} from '../../modelList';
	import type { CoderModelSettings } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';
	import PlusIcon from '../icons/PlusIcon.svelte';

	type Props = {
		/** Whether to open on the accounts' models rather than the list. */
		adding: boolean;
		save: (change: (now: CoderModelSettings) => CoderModelSettings) => Promise<void>;
		onAddAccount: () => void;
	};
	let { adding = $bindable(), save, onAddAccount }: Props = $props();

	/** Rows drawn per account; a gateway lists hundreds. */
	const MAX_ROWS = 60;

	let search = $state('');

	const settings = $derived(coder.modelSettings);
	const listed = $derived(coder.offeredModels);
	const isAutomatic = $derived((settings?.model_list ?? []).length === 0);
	const loading = $derived(coder.catalogsLoading.length > 0 || coder.modelsLoading);

	type Account = { id: string | null; name: string; rows: CatalogModel[]; loading: boolean };
	const accounts = $derived.by((): Account[] => {
		if (settings === null) {
			return [];
		}
		const own = distinctAccounts(settings)
			.filter(isReady)
			.map((p) => ({
				id: p.id as string | null,
				name: p.label || p.id,
				rows: accountCatalog(p, coder.providerModels[p.id] ?? []),
				loading: coder.catalogsLoading.includes(p.id),
			}));
		if (coder.identity === null) {
			return own;
		}
		const hub = {
			id: null,
			name: 'Hugging Face',
			rows: hubCatalog(coder.routerModels ?? []),
			loading: coder.modelsLoading,
		};
		return [...own, hub];
	});

	const needle = $derived(search.trim().toLowerCase());

	function matching(rows: CatalogModel[]): CatalogModel[] {
		return rows.filter((row) => `${row.name} ${row.model}`.toLowerCase().includes(needle));
	}

	$effect(() => {
		void coder.loadCatalogs();
		if (adding && coder.identity !== null && coder.routerModels === null && coder.modelsError === null) {
			void coder.loadModels();
		}
	});

	const isListed = (ref: ModelRef): boolean =>
		settings !== null && listed.some((other) => sameModel(settings, other, ref));
	const isDefault = (ref: ModelRef): boolean =>
		settings !== null && coder.hasUsableDefault && sameModel(settings, defaultModel(settings), ref);

	// The automatic list becomes the user's own with their first change.
	function add(ref: ModelRef): Promise<void> {
		return save((now) => {
			// The first model there is, is the one to start chats with.
			const base = coder.hasUsableDefault ? now : withDefaultModel(now, ref);
			return { ...base, model_list: [...coder.offeredModels, ref].map(toPick) };
		});
	}

	function remove(ref: ModelRef): Promise<void> {
		return save((now) => ({
			...now,
			model_list: coder.offeredModels.filter((other) => !sameModel(now, other, ref)).map(toPick),
		}));
	}

	function makeDefault(model: ListedModel): Promise<void> {
		return save((now) => withDefaultModel(now, model));
	}

	const effort = $derived(settings?.reasoning_effort ?? null);

	function setEffort(level: string | null): Promise<void> {
		return save((now) => ({ ...now, reasoning_effort: level }));
	}
</script>

{#if adding}
	<div class="page-head">
		<div>
			<h3>Add models</h3>
			<p class="hint">Tick the ones you want in the list.</p>
		</div>
		<button type="button" class="primary" onclick={() => (adding = false)}>Done</button>
	</div>
	<!-- svelte-ignore a11y_autofocus -->
	<input
		type="search"
		bind:value={search}
		placeholder="Search models"
		spellcheck="false"
		autocomplete="off"
		autofocus
	/>
	{#each accounts as account (account.id)}
		{@const rows = matching(account.rows)}
		<section aria-label={account.name}>
			<h4>{account.name}</h4>
			{#if account.loading}
				<p class="hint">Loading models…</p>
			{:else if account.rows.length === 0}
				<p class="hint">
					This account didn't list its models{coder.modelsError === null ? '' : `: ${coder.modelsError}`}. Type a
					model's exact name in the search box to add it.
				</p>
				{#if needle !== ''}
					<button type="button" class="row" onclick={() => void add({ account: account.id, model: search.trim() })}>
						<PlusIcon size={13} /><span class="name">{search.trim()}</span>
					</button>
				{/if}
			{:else}
				<div class="rows">
					{#each rows.slice(0, MAX_ROWS) as row (row.model)}
						{@const ref = { account: account.id, model: row.model }}
						{@const checked = isListed(ref)}
						<label class="row" title={row.model}>
							<input
								type="checkbox"
								{checked}
								disabled={isDefault(ref)}
								onchange={() => void (checked ? remove(ref) : add(ref))}
							/>
							<span class="name">{row.name}</span>
							<span class="detail">{isDefault(ref) ? 'Default' : row.detail}</span>
						</label>
					{:else}
						<p class="hint">Nothing here matches.</p>
					{/each}
				</div>
				{#if rows.length > MAX_ROWS}
					<p class="hint">{rows.length - MAX_ROWS} more. Search to narrow them down.</p>
				{/if}
			{/if}
		</section>
	{:else}
		<p class="hint">Add an account first.</p>
	{/each}
{:else}
	<div class="page-head">
		<div>
			<h3>Your models</h3>
			<p class="hint">
				{isAutomatic
					? 'Chosen from your accounts for now. Add or remove one to make the list yours.'
					: 'These are the models you can switch to in a chat.'}
			</p>
		</div>
		<button type="button" class="primary" disabled={accounts.length === 0} onclick={() => (adding = true)}>
			Add models
		</button>
	</div>
	<div class="rows">
		{#each listed as model (`${model.account}/${model.model}`)}
			<div class="row" title={model.model}>
				<span class="name">{model.name}</span>
				<span class="detail">{model.accountName}</span>
				{#if isDefault(model)}
					<span class="default" title="New chats start with this model">Default</span>
				{:else}
					<button type="button" class="quiet" onclick={() => void makeDefault(model)}>Make default</button>
				{/if}
				<button
					type="button"
					class="quiet icon"
					title={isDefault(model) ? 'Make another model the default first' : `Remove ${model.name}`}
					aria-label="Remove {model.name}"
					disabled={isDefault(model) || (isAutomatic && loading)}
					onclick={() => void remove(model)}
				>
					<CloseIcon size={13} />
				</button>
			</div>
		{:else}
			<div class="row">
				<span class="name hint">{loading ? 'Loading your models…' : 'No models yet.'}</span>
				{#if !loading}
					<button type="button" class="quiet" onclick={onAddAccount}>Add an account</button>
				{/if}
			</div>
		{/each}
	</div>

	<section aria-label="Thinking">
		<h4>Thinking</h4>
		<p class="hint">How long models think before they answer. You can change it per chat in the model menu.</p>
		<div class="chips">
			<button type="button" class:active={effort === null} onclick={() => void setEffort(null)}>Model's own</button>
			{#each FIXED_REASONING_EFFORTS as level (level)}
				<button type="button" class:active={effort === level} onclick={() => void setEffort(level)}>{level}</button>
			{/each}
		</div>
	</section>
{/if}
