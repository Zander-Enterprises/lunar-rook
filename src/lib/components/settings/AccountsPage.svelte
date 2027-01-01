<script lang="ts">
	// The subscriptions, API keys and local servers models come from.
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { confirm } from '@tauri-apps/plugin-dialog';
	import { onMount } from 'svelte';
	import { coder } from '../../coder.svelte';
	import { distinctAccounts, isLocalUrl, isReady } from '../../modelList';
	import { formatError } from '../../protocol';
	import type { ChatGptAccount, ChatGptDeviceCode, CoderProviderConfig, ProviderKind } from '../../protocol';

	import CloudWorkspaces from './CloudWorkspaces.svelte';
	import { reportUnsaved } from './unsaved';

	type Props = {
		/** Open straight on this kind's form. */
		addKind: ProviderKind | null;
		/** An account was added. `ready`: it can answer without choosing a model first. */
		onAdded: (ready: boolean) => void;
		/** Close the dialog, if the user agrees, and then do `next`. */
		closeFor: (next: () => void) => void;
	};
	let { addKind, onAdded, closeFor }: Props = $props();

	type Preset = {
		kind: ProviderKind;
		label: string;
		base_url: string;
		/** `null` for the plans that sign in instead. */
		key: { placeholder: string; url: string } | null;
	};
	const PRESETS: readonly Preset[] = [
		// Turns run in the user's own `claude` (ADR 0135), so its address is the command.
		{ kind: 'claude_code', label: 'Claude', base_url: 'claude', key: null },
		// A model server like Ollama's, with OpenCode doing the work (ADR 0156).
		{ kind: 'open_code', label: 'OpenCode', base_url: 'http://localhost:11434/v1', key: null },
		{ kind: 'chat_gpt', label: 'ChatGPT', base_url: 'https://chatgpt.com/backend-api/codex', key: null },
		{
			kind: 'open_router',
			label: 'OpenRouter',
			base_url: 'https://openrouter.ai/api/v1',
			key: { placeholder: 'sk-or-...', url: 'https://openrouter.ai/settings/keys' },
		},
		{
			kind: 'anthropic',
			label: 'Anthropic API',
			base_url: 'https://api.anthropic.com',
			key: { placeholder: 'sk-ant-...', url: 'https://console.anthropic.com/settings/keys' },
		},
		{
			kind: 'gemini',
			label: 'Gemini',
			base_url: 'https://generativelanguage.googleapis.com/v1beta/openai',
			key: { placeholder: 'AIza...', url: 'https://aistudio.google.com/apikey' },
		},
	];
	// Free-form accounts with the address filled in. It stays editable.
	const OLLAMA = { label: 'Ollama', base_url: 'http://localhost:11434/v1' };
	const VERCEL = { label: 'Vercel AI Gateway', base_url: 'https://ai-gateway.vercel.sh/v1' };

	type Draft = {
		id: string;
		label: string;
		kind: ProviderKind;
		base_url: string;
		/** Never read back from the keyring. */
		api_key: string;
		/** MB; empty = no limit. */
		payload_cap: string;
		is_new: boolean;
	};
	let draft = $state<Draft | null>(null);
	/** The form as it was opened, to tell whether anything was typed. */
	let openedDraft = '';
	reportUnsaved(() => draft !== null && JSON.stringify(draft) !== openedDraft);
	let busy = $state(false);
	let message = $state<string | null>(null);
	let error = $state<string | null>(null);
	let code = $state<ChatGptDeviceCode | null>(null);
	let whoIs = $state<Record<string, ChatGptAccount | null>>({});

	const accounts = $derived(coder.modelSettings === null ? [] : distinctAccounts(coder.modelSettings));
	const hasClaude = $derived(accounts.some((p) => p.kind === 'claude_code'));
	const hasOllama = $derived(accounts.some((p) => p.kind === 'custom' && p.base_url === OLLAMA.base_url));

	onMount(() => {
		if (addKind !== null) {
			void openAdd(PRESETS.find((p) => p.kind === addKind) ?? { kind: 'custom', label: '', base_url: '' });
		}
	});

	// Who each ChatGPT account is, and what an OpenRouter key has left.
	$effect(() => {
		for (const account of accounts) {
			if (account.kind === 'chat_gpt' && account.has_api_key && whoIs[account.id] === undefined) {
				void coder.chatgptAccount(account.id).then((who) => {
					whoIs[account.id] = who;
				});
			}
			if (account.kind === 'open_router' && account.has_api_key && coder.providerCredits[account.id] === undefined) {
				void coder.loadProviderCredits(account.id);
			}
		}
	});

	function status(account: CoderProviderConfig): string {
		if (account.kind === 'claude_code') {
			return 'Your Claude plan, through Claude Code';
		}
		if (account.kind === 'open_code') {
			return `OpenCode with ${account.base_url}`;
		}
		if (account.kind === 'chat_gpt') {
			const who = whoIs[account.id];
			const plan = who?.plan_type ? ` · ${who.plan_type} plan` : '';
			return account.has_api_key ? `${who?.email ?? 'Signed in'}${plan}` : 'Signed out';
		}
		if (account.kind === 'open_router' && account.has_api_key) {
			const credits = coder.providerCredits[account.id];
			return credits ? `$${(credits.total_credits - credits.total_usage).toFixed(2)} left` : 'API key saved';
		}
		if (account.has_api_key) {
			return 'API key saved';
		}
		return isLocalUrl(account.base_url) ? `On this computer · ${account.base_url}` : 'No API key';
	}

	async function openAdd(preset: { kind: ProviderKind; label: string; base_url: string }): Promise<void> {
		reset();
		// Signing in again beats a second, equally signed-out entry.
		const signedOut = accounts.find((p) => p.kind === 'chat_gpt' && !p.has_api_key);
		if (preset.kind === 'chat_gpt' && signedOut !== undefined) {
			openEdit(signedOut);
			return;
		}
		const id = await coder.newProviderId();
		draft = { ...preset, id, api_key: '', payload_cap: '', is_new: true };
		openedDraft = JSON.stringify(draft);
	}

	function openEdit(account: CoderProviderConfig): void {
		reset();
		draft = {
			id: account.id,
			label: account.label,
			kind: account.kind,
			base_url: account.base_url,
			api_key: '',
			payload_cap: account.payload_cap_mb ? String(account.payload_cap_mb) : '',
			is_new: false,
		};
		openedDraft = JSON.stringify(draft);
	}

	function reset(): void {
		draft = null;
		message = null;
		error = null;
	}

	/** Runs one action of the form at a time and shows what went wrong. */
	async function run(action: (draft: Draft) => Promise<void>): Promise<void> {
		if (draft === null || busy) {
			return;
		}
		busy = true;
		error = null;
		message = null;
		try {
			await action(draft);
		} catch (err) {
			error = formatError(err);
		} finally {
			busy = false;
		}
	}

	function configOf(from: Draft): CoderProviderConfig {
		const existing = coder.modelSettings?.providers.find((p) => p.id === from.id);
		const cap = Number.parseInt(from.payload_cap, 10);
		return {
			id: from.id,
			label: from.label.trim(),
			kind: from.kind,
			base_url: from.base_url.trim(),
			standard_model: existing?.standard_model ?? '',
			cheap_model: existing?.cheap_model ?? '',
			payload_cap_mb: cap > 0 ? cap : null,
			subagent_model: existing?.subagent_model ?? null,
			has_api_key: existing?.has_api_key ?? false,
		};
	}

	async function check(from: Draft): Promise<void> {
		const result = await coder.probeProvider(from.base_url.trim(), from.api_key.trim(), from.kind);
		const count = result.model_count;
		message = count > 0 ? `It works: ${count} model${count === 1 ? '' : 's'}.` : 'It answers, but lists no models.';
	}

	async function submit(from: Draft): Promise<void> {
		if (from.label.trim() === '' || from.base_url.trim() === '') {
			throw new Error('It needs a name and an address.');
		}
		if (from.kind === 'claude_code' && from.is_new) {
			await coder.connectClaudePlan();
			finish(true);
			return;
		}
		// The key first, so the account never shows without it.
		if (from.api_key.trim() !== '') {
			await coder.setProviderApiKey(from.id, from.api_key.trim());
		}
		await coder.saveProvider(configOf(from));
		coder.forgetProviderModels(from.id);
		if (from.is_new) {
			finish(false);
		} else {
			reset();
		}
	}

	/** Signs in through the browser. A first account becomes the default. */
	async function signIn(from: Draft): Promise<void> {
		await coder.saveProvider(configOf(from));
		try {
			code = await coder.chatgptStartLogin();
			openUrl(code.verification_uri).catch(() => {
				// The link stays visible in the form.
			});
			const who = await coder.chatgptFinishLogin(from.id, code);
			whoIs[from.id] = who;
		} finally {
			code = null;
		}
		coder.forgetProviderModels(from.id);
		if (!coder.hasUsableDefault || addKind !== null) {
			await coder.activateProvider(from.id);
		}
		// They may have moved on while the browser was open.
		if (draft?.id === from.id) {
			finish(true);
		}
	}

	function finish(ready: boolean): void {
		reset();
		onAdded(ready);
	}

	async function clearKey(from: Draft): Promise<void> {
		await coder.clearProviderApiKey(from.id);
		whoIs[from.id] = null;
		message = from.kind === 'chat_gpt' ? 'Signed out.' : 'Key removed.';
	}

	async function remove(from: Draft): Promise<void> {
		const ok = await confirm(`Remove ${from.label}? Its models leave your list.`, {
			title: 'Remove account',
			kind: 'warning',
		});
		if (!ok) {
			return;
		}
		// Every Claude entry is the one shown (see `distinctAccounts`).
		const all = coder.modelSettings?.providers ?? [];
		const gone =
			from.kind === 'claude_code' ? all.filter((p) => p.kind === 'claude_code') : all.filter((p) => p.id === from.id);
		for (const account of gone) {
			await coder.deleteProvider(account.id);
		}
		reset();
	}

	async function signOutHub(): Promise<void> {
		if (await confirm('Sign out of Hugging Face?', { title: 'Sign out', kind: 'warning' })) {
			await coder.signOut();
		}
	}
</script>

{#if draft === null}
	<div class="page-head">
		<div>
			<h3>Accounts</h3>
			<p class="hint">Where your models come from. Keys and sign-ins stay in this computer's keyring.</p>
		</div>
	</div>
	<div class="rows">
		{#each accounts as account (account.id)}
			<div class="row">
				<span class="name">{account.label || account.id}</span>
				<span class="detail" class:warn={!isReady(account)}>{status(account)}</span>
				<button type="button" class="quiet" onclick={() => openEdit(account)}>
					{account.kind === 'chat_gpt' && !account.has_api_key ? 'Sign in' : 'Edit'}
				</button>
			</div>
		{/each}
		{#if coder.identity !== null}
			<div class="row">
				<span class="name">Hugging Face</span>
				<span class="detail">{coder.identity.username}</span>
				<button type="button" class="quiet" onclick={() => void signOutHub()}>Sign out</button>
			</div>
		{/if}
	</div>
	<section aria-label="Add an account">
		<h4>Add an account</h4>
		<div class="chips">
			{#each PRESETS as preset (preset.kind)}
				{#if preset.kind !== 'claude_code' || !hasClaude}
					<button type="button" onclick={() => void openAdd(preset)}>{preset.label}</button>
				{/if}
			{/each}
			{#if !hasOllama}
				<button type="button" onclick={() => void openAdd({ kind: 'custom', ...OLLAMA })}>Ollama</button>
			{/if}
			<button type="button" onclick={() => void openAdd({ kind: 'custom', ...VERCEL })}>Vercel AI Gateway</button>
			{#if coder.identity === null}
				<button
					type="button"
					onclick={() => {
						// Its code shows in a dialog of its own.
						closeFor(() => void coder.startDeviceFlow());
					}}>Hugging Face</button
				>
			{/if}
			<button type="button" onclick={() => void openAdd({ kind: 'custom', label: '', base_url: '' })}>
				Another server…
			</button>
		</div>
	</section>
	<CloudWorkspaces />
{:else}
	{@const preset = PRESETS.find((p) => p.kind === draft?.kind)}
	{@const hasKey = accounts.find((p) => p.id === draft?.id)?.has_api_key ?? false}
	<div class="page-head">
		<h3>{draft.is_new ? `Add ${draft.label || 'a server'}` : draft.label}</h3>
	</div>
	<form
		onsubmit={(event) => {
			event.preventDefault();
			void run(draft?.kind === 'chat_gpt' && !hasKey ? signIn : submit);
		}}
	>
		<label class="field">
			<span>Name</span>
			<input type="text" bind:value={draft.label} spellcheck="false" autocomplete="off" />
		</label>
		{#if draft.kind === 'custom' || draft.kind === 'open_code'}
			<label class="field">
				<span>Address</span>
				<input
					type="text"
					bind:value={draft.base_url}
					placeholder="https://example.com/v1"
					spellcheck="false"
					autocomplete="off"
				/>
			</label>
		{/if}
		{#if draft.kind === 'claude_code'}
			<p class="hint">
				Uses your Claude Pro or Max plan through the Claude Code on this computer, with the sign-in it already has. This
				app never sees that sign-in. If it isn't signed in yet, run <code>claude</code> in a terminal first.
			</p>
		{:else if draft.kind === 'open_code'}
			<p class="hint">
				The OpenCode on this computer does the work, in this app's sandbox, with a model of this server. The server has
				to run on a computer of yours and need no key, like Ollama.
			</p>
		{:else if draft.kind === 'chat_gpt'}
			{#if code !== null}
				<p>
					Enter <strong class="code">{code.user_code}</strong> at
					<a href={code.verification_uri} target="_blank" rel="noreferrer noopener">{code.verification_uri}</a>. Waiting
					for you to approve it…
				</p>
			{/if}
			<p class="hint">
				Uses your ChatGPT Plus or Pro plan instead of API billing. If ChatGPT refuses, turn on device code login for
				Codex in its security settings.
			</p>
		{:else}
			<label class="field">
				<span>API key</span>
				<input
					type="password"
					bind:value={draft.api_key}
					placeholder={hasKey
						? 'Saved. Paste a new one to replace it'
						: (preset?.key?.placeholder ?? 'Empty for a local server')}
					spellcheck="false"
					autocomplete="off"
				/>
				{#if preset?.key}
					<a class="hint" href={preset.key.url} target="_blank" rel="noreferrer noopener">Get a key</a>
				{/if}
			</label>
		{/if}
		{#if draft.kind === 'custom'}
			<label class="field">
				<span>Largest request (MB)</span>
				<input
					type="text"
					inputmode="numeric"
					bind:value={draft.payload_cap}
					placeholder="No limit"
					autocomplete="off"
				/>
				<span class="hint">Near this size, the oldest screenshots are left out of what is sent.</span>
			</label>
		{/if}
		{#if error !== null}
			<p class="error" role="alert">{error}</p>
		{:else if message !== null}
			<p class="ok" role="status">{message}</p>
		{/if}
		<div class="actions">
			{#if !draft.is_new}
				<button type="button" class="danger" disabled={busy} onclick={() => void run(remove)}>Remove</button>
				{#if hasKey}
					<button type="button" disabled={busy} onclick={() => void run(clearKey)}>
						{draft.kind === 'chat_gpt' ? 'Sign out' : 'Forget key'}
					</button>
				{/if}
			{/if}
			<span class="gap"></span>
			{#if draft.kind !== 'chat_gpt'}
				<button type="button" disabled={busy} onclick={() => void run(check)}>Test</button>
			{/if}
			<button type="button" onclick={reset}>Cancel</button>
			<button type="submit" class="primary" disabled={busy}>
				{#if draft.kind === 'chat_gpt' && !hasKey}
					{code === null ? 'Sign in' : 'Waiting…'}
				{:else}
					{draft.is_new ? 'Add' : 'Save'}
				{/if}
			</button>
		</div>
	</form>
{/if}
