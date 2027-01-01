<script lang="ts">
	// Settings most people never touch: helper models, context limits, the
	// workspace pin, and Hugging Face billing and fallbacks.
	import { coder } from '../../coder.svelte';
	import { defaultModel, fromPick, shownAccount, toLock, toPick, type ModelRef } from '../../modelList';
	import type { CoderModelSettings, SubagentModelPick } from '../../protocol';
	import { workspace } from '../../state.svelte';
	import { reportUnsaved } from './unsaved';

	type Props = { save: (change: (now: CoderModelSettings) => CoderModelSettings) => Promise<void> };
	let { save }: Props = $props();

	const settings = $derived(coder.modelSettings);
	const base = $derived(settings === null ? null : defaultModel(settings));
	const provider = $derived(settings?.providers.find((p) => p.id === base?.account) ?? null);
	const listed = $derived(coder.offeredModels);

	const keyOf = (ref: ModelRef): string => JSON.stringify([ref.account, ref.model]);

	/** The options, with the saved one even if it left the list. */
	function options(models: readonly ModelRef[], saved: ModelRef | null): { key: string; label: string }[] {
		const names = models.map((ref) => {
			const known = listed.find((m) => keyOf(m) === keyOf(ref));
			return { key: keyOf(ref), label: known === undefined ? ref.model : `${known.name} · ${known.accountName}` };
		});
		if (saved !== null && !names.some((option) => option.key === keyOf(saved))) {
			names.push({ key: keyOf(saved), label: saved.model || 'Its account’s model' });
		}
		return names;
	}

	// Small jobs run on the default model's account, so only its models fit.
	const sameAccount = $derived(
		listed.filter((m) => settings !== null && m.account === shownAccount(settings, base?.account ?? null)),
	);
	const cheapSlug = $derived((provider === null ? settings?.cheap_model : provider.cheap_model) ?? '');
	const cheap = $derived(cheapSlug === '' ? null : { account: sameAccount[0]?.account ?? null, model: cheapSlug });

	function setCheap(key: string): Promise<void> {
		const cheap_model = key === '' ? '' : (JSON.parse(key) as [string | null, string])[1];
		const id = provider?.id;
		return save((now) =>
			id === undefined
				? { ...now, cheap_model }
				: { ...now, providers: now.providers.map((p) => (p.id === id ? Object.assign({}, p, { cheap_model }) : p)) },
		);
	}

	// Claude Code brings its own sub-agents, and can't be one.
	const subagentModels = $derived(
		listed.filter((m) => settings?.providers.find((p) => p.id === m.account)?.kind !== 'claude_code'),
	);
	const subagentPick = $derived((provider === null ? settings?.subagent_model : provider.subagent_model) ?? null);
	const subagent = $derived(subagentPick === null ? null : fromPick(subagentPick));

	// The backend keeps one per account; here it is one choice for all.
	function setSubagent(key: string): Promise<void> {
		let pick: SubagentModelPick | null = null;
		if (key !== '') {
			const [account, model] = JSON.parse(key) as [string | null, string];
			pick = toPick({ account, model });
		}
		return save((now) => ({
			...now,
			subagent_model: pick,
			providers: now.providers.map((p) => Object.assign({}, p, { subagent_model: pick })),
		}));
	}

	/** Thousands of tokens; empty = the model's own window. */
	const capOf = (model: string): string => {
		const cap = settings?.context_window_overrides[model] ?? 0;
		return cap === 0 ? '' : String(Math.round(cap / 1000));
	};

	function setCap(model: string, typed: string): Promise<void> {
		// 0 is dropped on save.
		const cap = Number(typed.replace(/\D+/g, '')) * 1000;
		return save((now) => ({
			...now,
			context_window_overrides: { ...now.context_window_overrides, [model]: cap },
		}));
	}

	const isPinned = $derived((settings?.provider_lock ?? null) !== null);

	function setPinned(pinned: boolean): Promise<void> {
		return save((now) => ({ ...now, provider_lock: pinned ? toLock(now.active_provider) : null }));
	}

	// Organisations that may pay, of those the user allowed at sign-in.
	const payers = $derived((coder.identity?.orgs ?? []).filter((org) => org.role_in_org !== null && org.can_pay));
	let fallback = $state('');
	reportUnsaved(() => fallback.trim() !== '');

	function setPayer(bill_to: string): void {
		void save((now) => ({ ...now, bill_to }));
	}

	function setFallbacks(rotation: string[]): Promise<void> {
		return save((now) => ({ ...now, rotation }));
	}
</script>

<div class="page-head">
	<div>
		<h3>Advanced</h3>
		<p class="hint">The defaults are fine for most.</p>
	</div>
</div>

{#if settings !== null}
	<label class="field">
		<span>Small jobs</span>
		<select value={cheap === null ? '' : keyOf(cheap)} onchange={(e) => void setCheap(e.currentTarget.value)}>
			<option value="">Automatic</option>
			{#each options(sameAccount, cheap) as option (option.key)}
				<option value={option.key}>{option.label}</option>
			{/each}
		</select>
		<span class="hint">Writes commit messages, branch names, chat titles and summaries.</span>
	</label>

	<label class="field">
		<span>Sub-agents</span>
		<select value={subagent === null ? '' : keyOf(subagent)} onchange={(e) => void setSubagent(e.currentTarget.value)}>
			<option value="">Same as the chat</option>
			{#each options(subagentModels, subagent) as option (option.key)}
				<option value={option.key}>{option.label}</option>
			{/each}
		</select>
		<span class="hint">What an agent hands parts of its work to. Claude chats use Claude's own.</span>
	</label>

	{#if workspace.workspaceName !== null}
		<label class="field">
			<span class="check">
				<input type="checkbox" checked={isPinned} onchange={(e) => void setPinned(e.currentTarget.checked)} />
				Keep {workspace.workspaceName} on its own account
			</span>
			<span class="hint">Then changing the default in another workspace doesn't change it here.</span>
		</label>
	{/if}

	<section aria-label="Context limits">
		<h4>Context limits</h4>
		<p class="hint">In thousands of tokens. A lower limit makes long chats summarize themselves sooner.</p>
		<div class="rows">
			{#each listed as model (keyOf(model))}
				<label class="row">
					<span class="name">{model.name}</span>
					<input
						type="text"
						class="number"
						inputmode="numeric"
						value={capOf(model.model)}
						placeholder="No limit"
						autocomplete="off"
						onchange={(e) => void setCap(model.model, e.currentTarget.value)}
					/>
				</label>
			{/each}
		</div>
	</section>

	{#if coder.identity !== null}
		<section aria-label="Hugging Face">
			<h4>Hugging Face</h4>
			<label class="field">
				<span>Bill to</span>
				<select value={settings.bill_to} onchange={(e) => setPayer(e.currentTarget.value)}>
					<option value="">{coder.identity.username}</option>
					{#each payers as org (org.slug ?? org.name)}
						<option value={org.slug ?? org.name}>{org.name}</option>
					{/each}
				</select>
				<span class="hint">Missing an organisation? Sign out and in again, and tick it there.</span>
			</label>
			<div class="field">
				<span>When a model is overloaded, try</span>
				{#each settings.rotation as slug, i (slug + i)}
					<div class="row">
						<span class="name">{slug}</span>
						<button type="button" class="quiet" onclick={() => void setFallbacks(settings.rotation.toSpliced(i, 1))}>
							Remove
						</button>
					</div>
				{/each}
				<form
					class="inline"
					onsubmit={(event) => {
						event.preventDefault();
						const slug = fallback.trim();
						fallback = '';
						if (slug !== '') {
							void setFallbacks([...settings.rotation, slug]);
						}
					}}
				>
					<input type="text" bind:value={fallback} placeholder="owner/model" spellcheck="false" autocomplete="off" />
					<button type="submit" disabled={fallback.trim() === ''}>Add</button>
				</form>
				<span class="hint">Tried in order, for the rest of that answer only.</span>
			</div>
		</section>
	{/if}
{/if}
