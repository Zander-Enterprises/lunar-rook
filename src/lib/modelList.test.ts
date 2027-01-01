import { describe, expect, it } from 'vitest';
import {
	asListed,
	defaultIsUsable,
	distinctAccounts,
	hubCatalog,
	isLocalUrl,
	modelName,
	modelsForJob,
	newestOpenCodeChat,
	offeredModels,
	openCodeModel,
	sameModel,
	toPick,
	withDefaultModel,
	withModelsForJob,
} from './modelList';
import type { CoderModelSettings, CoderProviderConfig, CoderSessionSummary, ProviderModelSummary } from './protocol';

function provider(id: string, over: Partial<CoderProviderConfig> = {}): CoderProviderConfig {
	return {
		id,
		label: id,
		kind: 'custom',
		base_url: 'https://example.com/v1',
		standard_model: '',
		cheap_model: '',
		payload_cap_mb: null,
		subagent_model: null,
		has_api_key: true,
		...over,
	};
}

function settings(over: Partial<CoderModelSettings> = {}): CoderModelSettings {
	return {
		standard_model: '',
		cheap_model: '',
		bill_to: '',
		active_provider: null,
		providers: [],
		context_window_overrides: {},
		rotation: [],
		resolved_standard_model: '',
		...over,
	};
}

const rows = (...ids: string[]): ProviderModelSummary[] => ids.map((id) => ({ id, owned_by: null }));
const claude = provider('c1', { kind: 'claude_code', base_url: 'claude', label: 'Claude', has_api_key: false });
const names = (list: { name: string }[]): string[] => list.map((m) => m.name);

describe('models for a job', () => {
	const astra = { account: 'gpt', model: 'astra' };
	const opus = { account: 'c1', model: 'opus' };

	it('keeps their order, and each job its own', () => {
		const first = withModelsForJob(settings(), '3d', [astra, opus]);
		const both = withModelsForJob(first, 'coding', [opus]);
		expect(modelsForJob(both, '3d')).toEqual([astra, opus]);
		expect(modelsForJob(both, 'coding')).toEqual([opus]);
		expect(modelsForJob(both, 'images')).toEqual([]);
	});

	it('follows what ships until the user changes the job, also to nothing', () => {
		const defaults = {
			name: 'Test Defaults',
			model_list: [],
			job_models: [
				{ job: '3d' as const, models: [toPick(astra)] },
				{ job: 'coding' as const, models: [toPick(opus)] },
			],
		};
		const untouched = settings({ defaults });
		expect(modelsForJob(untouched, '3d')).toEqual([astra]);
		const emptied = withModelsForJob(untouched, '3d', []);
		expect(modelsForJob(emptied, '3d')).toEqual([]);
		expect(modelsForJob(emptied, 'coding')).toEqual([opus]);
		expect(modelsForJob({ ...emptied, job_models: [] }, '3d')).toEqual([astra]);
	});
});

describe('offeredModels', () => {
	it('starts with the models that ship, and fills in accounts they leave out', () => {
		const other = provider('o', { standard_model: 'theirs' });
		const defaults = { name: 'D', model_list: [toPick({ account: 'c1', model: 'sonnet' })], job_models: [] };
		const automatic = settings({ providers: [claude, other], defaults });
		const catalog = { c1: rows('opus', 'sonnet') };
		expect(offeredModels(automatic, catalog, false).map((m) => m.model)).toEqual(['sonnet', 'theirs']);
	});

	it('offers single Claude versions only once they are added', () => {
		const catalog = { c1: rows('opus', 'claude-opus-5-6') };
		const automatic = settings({ providers: [claude] });
		expect(offeredModels(automatic, catalog, false).map((m) => m.model)).toEqual(['opus']);
		const added = { ...automatic, model_list: [toPick({ account: 'c1', model: 'claude-opus-5-6' })] };
		expect(offeredModels(added, catalog, false).map((m) => m.model)).toEqual(['claude-opus-5-6']);
	});

	it('names a single version that is on no list, by its account', () => {
		const catalog = { c1: [{ id: 'claude-opus-5-6', owned_by: null, name: 'Claude Opus 5.6' }] };
		const one = settings({ providers: [claude] });
		const found = asListed(one, catalog, { account: 'c1', model: 'claude-opus-5-6' }, false);
		expect(found).toMatchObject({ name: 'Claude Opus 5.6', accountName: 'Claude' });
		expect(asListed(one, catalog, { account: 'gone', model: 'x' }, false)).toBeNull();
		expect(asListed(one, catalog, { account: null, model: 'x' }, false)).toBeNull();
	});

	it('shows a second Claude entry as the same account', () => {
		const twice = settings({
			providers: [claude, { ...claude, id: 'c2', label: 'Claude subscription' }],
			active_provider: 'c2',
			resolved_standard_model: 'opus',
		});
		expect(distinctAccounts(twice).map((p) => p.id)).toEqual(['c2']);
		const offered = offeredModels(twice, { c2: rows('opus', 'sonnet') }, false);
		expect(names(offered)).toEqual(['Claude Opus', 'Claude Sonnet']);
		expect(sameModel(twice, { account: 'c1', model: 'opus' }, { account: 'c2', model: 'opus' })).toBe(true);
	});

	it('offers short catalogs whole, and only the chosen model of long ones', () => {
		const long = Array.from({ length: 40 }, (_, i) => `vendor/m${i}`);
		const list = offeredModels(
			settings({ providers: [claude, provider('gw', { standard_model: 'vendor/m7' })] }),
			{ c1: rows('opus'), gw: rows(...long) },
			false,
		);
		expect(names(list)).toEqual(['Claude Opus', 'm7']);
	});

	it("keeps to the user's own list and its order, with the default on it", () => {
		const own = settings({
			providers: [claude, provider('gw')],
			active_provider: 'c1',
			resolved_standard_model: 'opus',
			model_list: [toPick({ account: 'gw', model: 'b' }), toPick({ account: 'c1', model: 'haiku' })],
		});
		const list = offeredModels(own, { c1: rows('opus', 'sonnet', 'haiku') }, false);
		expect(names(list)).toEqual(['Claude Opus', 'b', 'Claude Haiku']);
	});

	it('leaves out accounts that are signed out or gone', () => {
		const list = offeredModels(
			settings({
				providers: [
					provider('gpt', { kind: 'chat_gpt', has_api_key: false }),
					provider('local', { has_api_key: false, base_url: 'http://localhost:11434/v1' }),
				],
				standard_model: 'org/hub',
				model_list: [
					toPick({ account: 'gpt', model: 'x' }),
					toPick({ account: 'gone', model: 'y' }),
					toPick({ account: null, model: 'org/hub' }),
					toPick({ account: 'local', model: 'gpt-oss:20b' }),
				],
			}),
			{},
			false,
		);
		expect(names(list)).toEqual(['gpt-oss:20b']);
	});
});

describe('withDefaultModel', () => {
	it("sets the account's model and moves a pinned workspace along", () => {
		const next = withDefaultModel(
			settings({ providers: [provider('a'), provider('b')], provider_lock: { kind: 'hf' } }),
			{
				account: 'b',
				model: 'm',
			},
		);
		expect(next.active_provider).toBe('b');
		expect(next.providers.map((p) => p.standard_model)).toEqual(['', 'm']);
		expect(next.provider_lock).toEqual({ kind: 'user', id: 'b' });
	});

	it('leaves an unpinned workspace unpinned', () => {
		const next = withDefaultModel(settings(), { account: null, model: 'org/hub' });
		expect(next.standard_model).toBe('org/hub');
		expect(next.provider_lock).toBeNull();
	});
});

it('knows when the default cannot answer', () => {
	expect(defaultIsUsable(settings(), false)).toBe(false);
	expect(defaultIsUsable(settings(), true)).toBe(true);
	const signedOut = provider('gpt', { kind: 'chat_gpt', has_api_key: false });
	const on = settings({ providers: [signedOut], active_provider: 'gpt', resolved_standard_model: 'x' });
	expect(defaultIsUsable(on, false)).toBe(false);
});

it('names models without their owner, and keeps a local tag', () => {
	expect(modelName(null, 'Qwen/Qwen3:scaleway')).toBe('Qwen3');
	expect(modelName(provider('local'), 'gpt-oss:20b')).toBe('gpt-oss:20b');
	expect(modelName(claude, 'claude-opus-5')).toBe('claude-opus-5');
});

it('lists a Hugging Face model once per host that can call tools', () => {
	const host = { context_length: 200_000, pricing: null, first_token_latency_ms: null, throughput: null };
	const catalog = hubCatalog([
		{
			id: 'org/m',
			owned_by: 'org',
			supports_tools_anywhere: true,
			providers: [
				{ ...host, provider: 'fast', supports_tools: true },
				{ ...host, provider: 'plain', supports_tools: false },
			],
		},
	]);
	expect(catalog).toEqual([{ model: 'org/m:fast', name: 'm on fast', detail: '200k context' }]);
});

describe('OpenCode', () => {
	const ollama = 'http://localhost:11434/v1';
	const openCode = provider('oc', { kind: 'open_code', base_url: ollama, has_api_key: false });

	it('starts chats on its account’s model, else on the first of its models listed', () => {
		expect(openCodeModel(settings())).toBeNull();
		expect(openCodeModel(settings({ providers: [provider('p', { standard_model: 'm' })] }))).toBeNull();
		expect(openCodeModel(settings({ providers: [openCode] }))).toBeNull();
		const listed = [toPick({ account: 'p', model: 'other' }), toPick({ account: 'oc', model: 'qwen' })];
		expect(openCodeModel(settings({ providers: [openCode], model_list: listed }))).toEqual({
			account: 'oc',
			model: 'qwen',
		});
		const chosen = { ...openCode, standard_model: 'gemma' };
		expect(openCodeModel(settings({ providers: [chosen], model_list: listed }))?.model).toBe('gemma');
	});

	it('goes back to its newest chat, and to no other', () => {
		const chat = (id: string, at: number, over: Partial<CoderSessionSummary> = {}): CoderSessionSummary => ({
			id,
			title: id,
			created_at_ms: at,
			updated_at_ms: at,
			...over,
		});
		expect(newestOpenCodeChat([chat('plain', 9)])).toBeNull();
		const chats = [
			chat('old', 1, { open_code: true }),
			chat('new', 5, { open_code: true }),
			chat('archived', 7, { open_code: true, archived: true }),
			chat('plain', 9),
		];
		expect(newestOpenCodeChat(chats)).toBe('new');
	});
});

describe('isLocalUrl', () => {
	it('knows the user’s own computers', () => {
		for (const url of [
			'http://localhost:11434/v1',
			'localhost:8080/v1',
			'http://127.0.0.1',
			'http://[::1]:8080',
			'http://192.168.1.20:11434',
			'http://100.64.0.1',
			'http://mini.example.ts.net/v1',
			'http://mini.local',
		]) {
			expect(isLocalUrl(url), url).toBe(true);
		}
		for (const url of [
			'https://openrouter.ai/api/v1',
			'http://localhost:x@example.com',
			'http://localhost.example.com',
			'http://100.128.0.1',
			'http://172.32.0.1',
			'claude',
			'',
		]) {
			expect(isLocalUrl(url), url).toBe(false);
		}
	});
});
