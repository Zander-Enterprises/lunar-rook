// The models the user chooses from, as one list across their accounts
// (ADR 0139). The switcher and the model settings read the same one.

import type {
	CoderModelSettings,
	CoderProviderConfig,
	CoderProviderLock,
	CoderSessionSummary,
	ModelJob,
	ProviderModelSummary,
	RouterModel,
	SubagentModelPick,
} from './protocol';

/** `account` is a provider's id; `null` is Hugging Face. */
export type ModelRef = { account: string | null; model: string };

export type ListedModel = ModelRef & { name: string; accountName: string };

export type CatalogModel = { model: string; name: string; detail: string };

export type Catalogs = Record<string, ProviderModelSummary[] | null>;

/** An account listing more models than this isn't offered whole. */
const SHORT_CATALOG = 12;

/** Whether this address is a computer of the user's own: this one, one at
 *  home, or one in their Tailscale network. A server there needs no key.
 *  Mirrors the runner's `is_local_base_url`. */
export function isLocalUrl(url: string): boolean {
	let host: string;
	try {
		host = new URL(url.includes('://') ? url : `http://${url}`).hostname;
	} catch {
		return false;
	}
	if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) {
		const [first = 0, second = 0] = host.split('.').map(Number);
		const isPrivate =
			first === 10 || (first === 172 && second >= 16 && second < 32) || (first === 192 && second === 168);
		return first === 127 || isPrivate || (first === 100 && second >= 64 && second < 128);
	}
	if (host.startsWith('[')) {
		return host === '[::1]' || /^\[f[cd]/.test(host);
	}
	return host === 'localhost' || ['.localhost', '.local', '.ts.net'].some((end) => host.endsWith(end));
}

/** Whether a chat could use this account now, as far as we can tell. */
export function isReady(provider: CoderProviderConfig): boolean {
	return provider.kind === 'claude_code' || provider.has_api_key || isLocalUrl(provider.base_url);
}

/** The accounts to show. There is one Claude sign-in on a computer, so
 *  a second Claude entry is the same account: the one in use stands for
 *  both. */
export function distinctAccounts(settings: CoderModelSettings): CoderProviderConfig[] {
	const claude = settings.providers.filter((p) => p.kind === 'claude_code');
	const shown = claude.find((p) => p.id === settings.active_provider) ?? claude[0];
	return settings.providers.filter((p) => p.kind !== 'claude_code' || p === shown);
}

/** The id [`distinctAccounts`] shows this account under. */
export function shownAccount(settings: CoderModelSettings, id: string | null): string | null {
	const provider = settings.providers.find((p) => p.id === id);
	if (provider?.kind !== 'claude_code') {
		return id;
	}
	return distinctAccounts(settings).find((p) => p.kind === 'claude_code')?.id ?? id;
}

export function sameModel(settings: CoderModelSettings, a: ModelRef, b: ModelRef): boolean {
	return a.model === b.model && shownAccount(settings, a.account) === shownAccount(settings, b.account);
}

/** What to call a model: the catalog's name, else the slug without its
 *  owner and, on Hugging Face, without the route after the colon. */
export function modelName(account: CoderProviderConfig | null, slug: string, catalogName?: string | null): string {
	if (catalogName) {
		return catalogName;
	}
	if (account?.kind === 'claude_code' && /^[a-z]+$/.test(slug)) {
		return `Claude ${slug.charAt(0).toUpperCase()}${slug.slice(1)}`;
	}
	const bare = account === null ? (slug.split(':')[0] ?? slug) : slug;
	return bare.split('/').at(-1) || slug;
}

/** What new chats start with. */
export function defaultModel(settings: CoderModelSettings): ModelRef {
	return { account: settings.active_provider, model: settings.resolved_standard_model };
}

/** Whether the default points at an account that can answer. */
export function defaultIsUsable(settings: CoderModelSettings, hfSignedIn: boolean): boolean {
	if (settings.active_provider === null) {
		return hfSignedIn;
	}
	const provider = settings.providers.find((p) => p.id === settings.active_provider);
	return provider !== undefined && isReady(provider) && settings.resolved_standard_model !== '';
}

/** Claude lists each model by a name that follows its newest version, and
 *  then single versions, which only the user adds. */
function currentModels(provider: CoderProviderConfig, rows: readonly ProviderModelSummary[]): string[] {
	const slugs = rows.map((row) => row.id);
	return provider.kind === 'claude_code' ? slugs.filter((slug) => /^[a-z]+$/.test(slug)) : slugs;
}

/** The models for a kind of work, the preferred one first: the user's own,
 *  or while they left it alone the ones that ship. */
export function modelsForJob(settings: CoderModelSettings, job: ModelJob): ModelRef[] {
	const listed = [...(settings.job_models ?? []), ...(settings.defaults?.job_models ?? [])];
	return (listed.find((other) => other.job === job)?.models ?? []).map(fromPick);
}

/** `settings` with these models for a kind of work, or with none for it. */
export function withModelsForJob(
	settings: CoderModelSettings,
	job: ModelJob,
	refs: readonly ModelRef[],
): CoderModelSettings {
	const others = (settings.job_models ?? []).filter((other) => other.job !== job);
	return { ...settings, job_models: [...others, { job, models: refs.map(toPick) }] };
}

/** The list to choose from: the user's own, or while they have none, the
 *  models that ship for their accounts. For an account without any: all
 *  it has if it lists only a few, else its chosen one. The default is
 *  always on it. */
export function offeredModels(settings: CoderModelSettings, catalogs: Catalogs, hfSignedIn: boolean): ListedModel[] {
	const chosen = (settings.model_list ?? []).map(fromPick);
	const refs = chosen.length > 0 ? chosen : automaticModels(settings, catalogs, hfSignedIn);
	const all = defaultIsUsable(settings, hfSignedIn) ? withDefault(settings, refs) : refs;

	const listed: ListedModel[] = [];
	for (const ref of all) {
		const model = asListed(settings, catalogs, ref, hfSignedIn);
		if (model !== null && !listed.some((other) => sameModel(settings, other, ref))) {
			listed.push(model);
		}
	}
	return listed;
}

/** A model with what to call it and its account, or null where that account
 *  cannot answer. Also for one that is on no list, like a single version. */
export function asListed(
	settings: CoderModelSettings,
	catalogs: Catalogs,
	ref: ModelRef,
	hfSignedIn: boolean,
): ListedModel | null {
	const provider = settings.providers.find((p) => p.id === ref.account) ?? null;
	const usable = ref.account === null ? hfSignedIn : provider !== null && isReady(provider);
	if (!usable) {
		return null;
	}
	const account = shownAccount(settings, ref.account);
	const row = account === null ? null : catalogs[account]?.find((r) => r.id === ref.model);
	return {
		account,
		model: ref.model,
		name: modelName(provider, ref.model, row?.name),
		accountName: provider === null ? 'Hugging Face' : provider.label || provider.id,
	};
}

function withDefault(settings: CoderModelSettings, refs: ModelRef[]): ModelRef[] {
	const byDefault = defaultModel(settings);
	return refs.some((ref) => sameModel(settings, ref, byDefault)) ? refs : [byDefault, ...refs];
}

function automaticModels(settings: CoderModelSettings, catalogs: Catalogs, hfSignedIn: boolean): ModelRef[] {
	const refs = (settings.defaults?.model_list ?? []).map(fromPick);
	const covered = new Set(refs.map((ref) => shownAccount(settings, ref.account)));
	for (const provider of distinctAccounts(settings)) {
		if (covered.has(provider.id)) {
			continue;
		}
		const rows = catalogs[provider.id] ?? [];
		const slugs =
			rows.length > 0 && rows.length <= SHORT_CATALOG ? currentModels(provider, rows) : [provider.standard_model];
		refs.push(...slugs.filter((slug) => slug !== '').map((model) => ({ account: provider.id, model })));
	}
	if (hfSignedIn && settings.standard_model !== '') {
		refs.push({ account: null, model: settings.standard_model });
	}
	return refs;
}

export function toLock(account: string | null): CoderProviderLock {
	return account === null ? { kind: 'hf' } : { kind: 'user', id: account };
}

export function toPick(ref: ModelRef): SubagentModelPick {
	return { provider: toLock(ref.account), model: ref.model };
}

export function fromPick(pick: SubagentModelPick): ModelRef {
	return { account: pick.provider.kind === 'hf' ? null : pick.provider.id, model: pick.model };
}

/** `settings` with this model as the one new chats start with. A
 *  workspace pinned to an account stays pinned, to this one. */
export function withDefaultModel(settings: CoderModelSettings, ref: ModelRef): CoderModelSettings {
	const next = {
		...settings,
		active_provider: ref.account,
		provider_lock: settings.provider_lock ? toLock(ref.account) : null,
	};
	if (ref.account === null) {
		return { ...next, standard_model: ref.model };
	}
	const providers = settings.providers.map((p) =>
		p.id === ref.account ? Object.assign({}, p, { standard_model: ref.model }) : p,
	);
	return { ...next, providers };
}

export function accountCatalog(account: CoderProviderConfig, rows: readonly ProviderModelSummary[]): CatalogModel[] {
	return rows.map((row) => ({
		model: row.id,
		name: modelName(account, row.id, row.name),
		detail: details(
			row.context_length,
			row.pricing_in_per_million,
			row.pricing_out_per_million,
			row.supports_image_input,
		),
	}));
}

/** Hugging Face serves a model through several hosts, each its own
 *  price, so each is a row. Only those that can call tools: the agent
 *  can't work without. */
export function hubCatalog(models: readonly RouterModel[]): CatalogModel[] {
	return models.flatMap((model) =>
		model.providers
			.filter((host) => host.supports_tools)
			.map((host) => ({
				model: `${model.id}:${host.provider}`,
				name: `${modelName(null, model.id)} on ${host.provider}`,
				detail: details(host.context_length, host.pricing?.input, host.pricing?.output, model.supports_image_input),
			})),
	);
}

function details(
	context: number | null | undefined,
	priceIn: number | null | undefined,
	priceOut: number | null | undefined,
	images: boolean | null | undefined,
): string {
	const parts: string[] = [];
	if (context) {
		parts.push(`${tokens(context)} context`);
	}
	if (priceIn !== null && priceIn !== undefined) {
		parts.push(`${dollars(priceIn)} in, ${dollars(priceOut ?? priceIn)} out per M`);
	}
	if (images === false) {
		parts.push('no images');
	}
	return parts.join(' · ');
}

function tokens(count: number): string {
	return count >= 1_000_000 ? `${parseFloat((count / 1_000_000).toFixed(1))}M` : `${Math.round(count / 1000)}k`;
}

/** Three decimals at most: catalogs carry float noise. */
function dollars(price: number): string {
	return `$${parseFloat(price.toFixed(3))}`;
}

/** The model new OpenCode chats start with: that of its account, else the
 *  first of its models on the user's list. */
export function openCodeModel(settings: CoderModelSettings): ModelRef | null {
	const accounts = settings.providers.filter((p) => p.kind === 'open_code');
	const own = accounts.find((p) => p.standard_model !== '');
	if (own !== undefined) {
		return { account: own.id, model: own.standard_model };
	}
	const listed = (settings.model_list ?? []).map(fromPick);
	return listed.find((ref) => accounts.some((p) => p.id === ref.account) && ref.model !== '') ?? null;
}

/** The OpenCode chat used last, by its id. */
export function newestOpenCodeChat(sessions: readonly CoderSessionSummary[]): string | null {
	const chats = sessions.filter((session) => session.open_code && !session.archived);
	return chats.toSorted((one, other) => other.updated_at_ms - one.updated_at_ms)[0]?.id ?? null;
}
