<script lang="ts">
	// Which models do which kind of work (ADR 0150). The manager is the model
	// chats start with; the rest is what it hands off.
	import { coder } from '../../coder.svelte';
	import {
		asListed,
		defaultModel,
		modelsForJob,
		sameModel,
		withDefaultModel,
		withModelsForJob,
		type ListedModel,
		type ModelRef,
	} from '../../modelList';
	import type { CoderModelSettings, ModelJob } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';

	type Props = { save: (change: (now: CoderModelSettings) => CoderModelSettings) => Promise<void> };
	let { save }: Props = $props();

	const JOBS: readonly { job: ModelJob; name: string; hint: string }[] = [
		{ job: 'coding', name: 'Coding', hint: 'Changes to code.' },
		{ job: 'research', name: 'Research', hint: 'Reading and finding things out.' },
		{ job: '3d', name: '3D modeling', hint: 'Objects and scenes.' },
		{ job: 'images', name: 'Images', hint: 'Pictures, icons and textures.' },
		{ job: 'visuals', name: 'Visuals', hint: 'How a screen, page or chart looks.' },
		{ job: 'review', name: 'Review', hint: 'Checking a pull request before you merge it.' },
	];

	const settings = $derived(coder.modelSettings);
	const listed = $derived(coder.offeredModels);
	/** What the models that ship are called, for the jobs left to them. */
	const defaultsName = $derived(settings?.defaults?.name ?? '');
	const own = $derived((settings?.job_models ?? []).map((chosen) => chosen.job));

	const keyOf = (ref: ModelRef): string => JSON.stringify([ref.account, ref.model]);
	const refOf = (key: string): ModelRef => {
		const [account, model] = JSON.parse(key) as [string | null, string];
		return { account, model };
	};

	const manager = $derived(
		settings === null ? undefined : listed.find((model) => sameModel(settings, model, defaultModel(settings))),
	);

	function known(now: CoderModelSettings, ref: ModelRef): ListedModel | undefined {
		const inList = listed.find((model) => sameModel(now, model, ref));
		return inList ?? asListed(now, coder.providerModels, ref, coder.identity !== null) ?? undefined;
	}

	function isClaude(ref: ModelRef): boolean {
		return settings?.providers.find((p) => p.id === ref.account)?.kind === 'claude_code';
	}

	function setManager(key: string): Promise<void> {
		return save((now) => withDefaultModel(now, refOf(key)));
	}

	function add(job: ModelJob, key: string): Promise<void> {
		return save((now) => withModelsForJob(now, job, [...modelsForJob(now, job), refOf(key)]));
	}

	function remove(job: ModelJob, ref: ModelRef): Promise<void> {
		return save((now) => {
			const kept = modelsForJob(now, job).filter((other) => !sameModel(now, other, ref));
			return withModelsForJob(now, job, kept);
		});
	}

	function prefer(job: ModelJob, ref: ModelRef): Promise<void> {
		return save((now) => {
			const others = modelsForJob(now, job).filter((other) => !sameModel(now, other, ref));
			return withModelsForJob(now, job, [ref, ...others]);
		});
	}
</script>

<div class="page-head">
	<div>
		<h3>Jobs</h3>
		<p class="hint">
			Who does what. A job goes to its first model that is signed in; the others stand in for it. Missing a model here?
			Add it under Models.
		</p>
	</div>
	{#if own.length > 0 && defaultsName !== ''}
		<button type="button" onclick={() => void save((now) => ({ ...now, job_models: [] }))}>Use {defaultsName}</button>
	{/if}
</div>

{#if settings !== null}
	<label class="field">
		<span>Manager</span>
		<select
			value={manager === undefined ? '' : keyOf(manager)}
			onchange={(event) => void setManager(event.currentTarget.value)}
		>
			{#if manager === undefined}
				<option value="" disabled>Choose a model</option>
			{/if}
			{#each listed as model (keyOf(model))}
				<option value={keyOf(model)}>{model.name} · {model.accountName}</option>
			{/each}
		</select>
		<span class="hint">New chats start with it. It hands work to the models below.</span>
	</label>

	{#each JOBS as { job, name, hint } (job)}
		{@const chosen = modelsForJob(settings, job)}
		{@const others = listed.filter((model) => !chosen.some((ref) => sameModel(settings, ref, model)))}
		<section aria-label={name}>
			<h4>{name}</h4>
			<p class="hint">{hint}{own.includes(job) || chosen.length === 0 ? '' : ` From ${defaultsName}.`}</p>
			<div class="rows">
				{#each chosen as ref, place (keyOf(ref))}
					{@const model = known(settings, ref)}
					<div class="row" title={ref.model}>
						<span class="name">{model?.name ?? ref.model}</span>
						<span class="detail">{model?.accountName ?? 'Not signed in'}{isClaude(ref) ? ' · as a worker' : ''}</span>
						{#if place === 0}
							<span class="default">Preferred</span>
						{:else}
							<button type="button" class="quiet" onclick={() => void prefer(job, ref)}>Prefer</button>
						{/if}
						<button
							type="button"
							class="quiet icon"
							title="Remove"
							aria-label="Remove {model?.name ?? ref.model} from {name}"
							onclick={() => void remove(job, ref)}
						>
							<CloseIcon size={13} />
						</button>
					</div>
				{/each}
			</div>
			{#if others.length > 0}
				<select
					aria-label="Add a model for {name}"
					value=""
					onchange={(event) => {
						const key = event.currentTarget.value;
						event.currentTarget.value = '';
						void add(job, key);
					}}
				>
					<option value="" disabled>{chosen.length === 0 ? 'Automatic. Choose a model…' : 'Add another…'}</option>
					{#each others as model (keyOf(model))}
						<option value={keyOf(model)}>{model.name} · {model.accountName}</option>
					{/each}
				</select>
			{/if}
		</section>
	{/each}
{/if}
