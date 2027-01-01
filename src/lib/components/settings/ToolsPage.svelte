<script lang="ts">
	// What agents can use besides the project: web search, Slack and MCP
	// servers. Each change is saved at once.
	import { onMount } from 'svelte';
	import { copyText } from '../../copyText';
	import { coder } from '../../coder.svelte';
	import { formatError } from '../../protocol';
	import { workspace } from '../../state.svelte';
	import { reportUnsaved } from './unsaved';

	onMount(() => {
		void coder.loadWebSearchConfigured();
		void coder.loadSlack();
		void coder.loadMcpServers();
	});

	// Web-search section state. The Tavily key itself is held
	// only in the keyring; here we just track whether one is set
	// (loaded asynchronously on mount) and a draft string the user
	// is typing in. The draft is discarded the moment the modal
	// closes — keys never round-trip back through `coder_get_*`.
	let webKeyDraft = $state('');
	let webKeySaving = $state(false);
	let webKeyError = $state<string | null>(null);
	// When a key is already configured, the section shows as a
	// compact one-liner; the input only mounts when the user
	// clicks `Replace`. Avoids the password-shaped input
	// competing with the catalog-search input visually — users
	// were clicking the wrong one when filtering models.
	let webKeyEditing = $state(false);
	async function onSaveWebKey(): Promise<void> {
		const trimmed = webKeyDraft.trim();
		if (trimmed.length === 0) {
			webKeyError = 'Paste a Tavily API key first.';
			return;
		}
		webKeySaving = true;
		webKeyError = null;
		try {
			await coder.saveWebSearchKey(trimmed);
			webKeyDraft = '';
		} catch (err) {
			webKeyError = formatError(err);
		} finally {
			webKeySaving = false;
		}
	}

	async function onClearWebKey(): Promise<void> {
		webKeySaving = true;
		webKeyError = null;
		try {
			await coder.clearWebSearchKey();
			webKeyDraft = '';
		} catch (err) {
			webKeyError = formatError(err);
		} finally {
			webKeySaving = false;
		}
	}

	// Slack section state (ADR 0122). The token goes straight to the
	// keyring through `connectSlack`; only the draft lives here.
	let slackDraft = $state('');
	let slackBusy = $state(false);
	let slackFormError = $state<string | null>(null);
	let slackManifestCopied = $state(false);
	// Not connected, the section is one line until asked for.
	let slackSetupOpen = $state(false);
	const slackExpanded = $derived(slackSetupOpen || coder.slackError !== null);
	const slackConnection = $derived(coder.slack?.connection ?? null);
	// Pasted into "Create an app → From a manifest", this sets every
	// scope in one go.
	const slackManifest = $derived(
		[
			'display_information:',
			'  name: Rook IDE (read-only)',
			'oauth_config:',
			'  scopes:',
			'    user:',
			...(coder.slack?.scopes ?? []).map((scope) => `      - ${scope}`),
			'',
		].join('\n'),
	);

	async function onConnectSlack(): Promise<void> {
		slackBusy = true;
		slackFormError = null;
		try {
			await coder.connectSlack(slackDraft.trim());
			slackDraft = '';
			slackSetupOpen = false;
		} catch (err) {
			slackFormError = formatError(err);
		} finally {
			slackBusy = false;
		}
	}

	async function onDisconnectSlack(): Promise<void> {
		slackBusy = true;
		slackFormError = null;
		try {
			await coder.disconnectSlack();
		} catch (err) {
			slackFormError = formatError(err);
		} finally {
			slackBusy = false;
		}
	}

	async function copySlackManifest(): Promise<void> {
		try {
			await copyText(slackManifest);
		} catch (err) {
			slackFormError = `Could not copy the manifest: ${formatError(err)}`;
			return;
		}
		slackFormError = null;
		slackManifestCopied = true;
		window.setTimeout(() => {
			slackManifestCopied = false;
		}, 1500);
	}

	// MCP servers section state. The rows themselves live on
	// `coder.mcpServers` (loaded on mount); enable toggles are
	// per workspace.
	// The add-custom form parses one command line by whitespace:
	// first token = executable, rest = args. Quoting is not
	// supported; nobody's MCP launch command needs it yet.
	type McpDraft = {
		label: string;
		commandLine: string;
		envLines: string;
		description: string;
	};
	let mcpDraft = $state<McpDraft | null>(null);
	let mcpBusy = $state(false);
	let mcpError = $state<string | null>(null);

	reportUnsaved(
		() =>
			webKeyDraft.trim() !== '' ||
			slackDraft.trim() !== '' ||
			(mcpDraft !== null && Object.values(mcpDraft).some((field) => field.trim() !== '')),
	);

	// One `KEY=VALUE` per line; blank lines ignored. Anything
	// without an `=` is a user error worth surfacing — silently
	// dropping it would misconfigure the server.
	function parseEnvLines(raw: string): Record<string, string> {
		const env: Record<string, string> = {};
		for (const line of raw.split('\n')) {
			const trimmed = line.trim();
			if (trimmed.length === 0) {
				continue;
			}
			const eq = trimmed.indexOf('=');
			if (eq <= 0) {
				throw new Error(`env line "${trimmed}" is not KEY=VALUE`);
			}
			env[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1).trim();
		}
		return env;
	}

	async function onToggleMcp(id: string, enabled: boolean): Promise<void> {
		mcpError = null;
		try {
			await coder.setMcpEnabled(id, enabled);
		} catch (err) {
			mcpError = formatError(err);
		}
	}

	async function onAddMcpServer(): Promise<void> {
		if (mcpDraft === null) {
			return;
		}
		const tokens = mcpDraft.commandLine.trim().split(/\s+/).filter(Boolean);
		const command = tokens[0];
		if (mcpDraft.label.trim().length === 0 || command === undefined) {
			mcpError = 'Label and command are required.';
			return;
		}
		mcpBusy = true;
		mcpError = null;
		try {
			await coder.addMcpServer({
				label: mcpDraft.label.trim(),
				command,
				args: tokens.slice(1),
				env: parseEnvLines(mcpDraft.envLines),
				description: mcpDraft.description.trim(),
			});
			mcpDraft = null;
		} catch (err) {
			mcpError = formatError(err);
		} finally {
			mcpBusy = false;
		}
	}

	async function onRemoveMcpServer(id: string): Promise<void> {
		mcpBusy = true;
		mcpError = null;
		try {
			await coder.removeMcpServer(id);
		} catch (err) {
			mcpError = formatError(err);
		} finally {
			mcpBusy = false;
		}
	}
</script>

<div class="page-head">
	<div>
		<h3>Tools</h3>
		<p class="hint">What agents can use besides your project.</p>
	</div>
</div>

<section class="web-key" aria-label="Web search">
	{#if coder.webSearchConfigured === true && !webKeyEditing}
		<div class="web-key-summary">
			<span class="label-name">Web search (Tavily)</span>
			<span class="key-status configured" title="Key stored in OS keyring">key configured</span>
			<span class="flex-spacer"></span>
			<button
				type="button"
				class="secondary"
				onclick={() => {
					webKeyEditing = true;
					webKeyError = null;
				}}
			>
				Replace
			</button>
			<button type="button" class="secondary" onclick={onClearWebKey} disabled={webKeySaving}>Clear</button>
		</div>
	{:else}
		<div class="label-row">
			<span class="label-name">Web search (Tavily)</span>
			{#if coder.webSearchConfigured === true}
				<span class="key-status configured" title="Key stored in OS keyring">key configured</span>
			{:else if coder.webSearchConfigured === false}
				<span class="key-status missing">no key</span>
			{/if}
		</div>
		<div class="web-key-row">
			<input
				type="password"
				bind:value={webKeyDraft}
				placeholder={coder.webSearchConfigured ? 'Paste a new key to replace' : 'tvly-...'}
				spellcheck="false"
				autocomplete="off"
				disabled={webKeySaving}
			/>
			<button
				type="button"
				class="primary"
				onclick={async () => {
					await onSaveWebKey();
					if (webKeyError === null) {
						webKeyEditing = false;
					}
				}}
				disabled={webKeySaving || webKeyDraft.trim().length === 0}
			>
				{coder.webSearchConfigured ? 'Replace' : 'Save'}
			</button>
			{#if coder.webSearchConfigured === true}
				<button
					type="button"
					class="secondary"
					onclick={() => {
						webKeyEditing = false;
						webKeyDraft = '';
						webKeyError = null;
					}}
					disabled={webKeySaving}
				>
					Cancel
				</button>
			{/if}
		</div>
		<span class="hint">
			Lets agents search the web. Get a free key at <code>tavily.com</code>; it stays in this computer's keyring.</span
		>
		{#if webKeyError !== null}
			<span class="error">{webKeyError}</span>
		{/if}
	{/if}
</section>

<!-- Slack, read-only and per workspace (ADR 0122): a user
	 token in the OS keyring gives the agent `slack_search`
	 and `slack_read`. Nothing here can post. -->
<section class="web-key" aria-label="Slack">
	{#if slackConnection !== null}
		<div class="web-key-summary">
			<span class="label-name">Slack (read-only)</span>
			<span class="key-status configured" title="Token stored in OS keyring, for this workspace only">
				{slackConnection.team} as {slackConnection.user}
			</span>
			<span class="flex-spacer"></span>
			<button type="button" class="secondary" onclick={onDisconnectSlack} disabled={slackBusy}> Disconnect </button>
		</div>
	{:else if !slackExpanded}
		<div class="web-key-summary">
			<span class="label-name">Slack (read-only)</span>
			{#if coder.slack !== null}
				<span class="key-status missing">not connected</span>
			{/if}
			<span class="flex-spacer"></span>
			<button type="button" class="secondary" onclick={() => (slackSetupOpen = true)}>Set up</button>
		</div>
	{:else}
		<div class="label-row">
			<span class="label-name">Slack (read-only)</span>
			{#if coder.slackError !== null}
				<span class="key-status missing">token rejected</span>
			{:else if coder.slack !== null}
				<span class="key-status missing">not connected</span>
			{/if}
		</div>
		<div class="web-key-row">
			<input
				type="password"
				bind:value={slackDraft}
				placeholder="xoxp-..."
				spellcheck="false"
				autocomplete="off"
				disabled={slackBusy}
			/>
			<button
				type="button"
				class="primary"
				onclick={onConnectSlack}
				disabled={slackBusy || slackDraft.trim().length === 0}
			>
				{slackBusy ? 'Checking…' : 'Connect'}
			</button>
			{#if coder.slackError !== null}
				<button type="button" class="secondary" onclick={onDisconnectSlack} disabled={slackBusy}> Forget token </button>
			{:else}
				<button
					type="button"
					class="secondary"
					onclick={() => {
						slackSetupOpen = false;
						slackDraft = '';
						slackFormError = null;
					}}
					disabled={slackBusy}
				>
					Cancel
				</button>
			{/if}
		</div>
		<span class="hint">
			Lets agents in this workspace search and read your Slack (<code>slack_search</code>,
			<code>slack_read</code>, <code>slack_file</code> for attachments): everything you can see, DMs included. They
			cannot post; the token has no write scope. At <code>api.slack.com/apps</code>, create an app
			<em>from a manifest</em>
			(<button type="button" class="link" onclick={copySlackManifest}
				>{slackManifestCopied ? 'copied' : 'copy the manifest'}</button
			>), install it to your workspace, and paste its <em>User OAuth Token</em> here. Stored in your OS keyring for this workspace
			only.
		</span>
		{#if slackFormError !== null}
			<span class="error">{slackFormError}</span>
		{:else if coder.slackError !== null}
			<span class="error">{coder.slackError}</span>
		{/if}
	{/if}
</section>

<section class="mcp" aria-label="MCP servers">
	<div class="label-row">
		<span class="label-name">MCP servers</span>
		{#if workspace.workspaceName !== null}
			<span class="mcp-workspace">enabled for this workspace ({workspace.workspaceName})</span>
		{/if}
		<span class="flex-spacer"></span>
		{#if mcpDraft === null}
			<button
				type="button"
				class="secondary"
				disabled={workspace.workspaceName === null || mcpBusy}
				onclick={() => {
					mcpDraft = { label: '', commandLine: '', envLines: '', description: '' };
					mcpError = null;
				}}
			>
				+ Add server
			</button>
		{/if}
	</div>
	{#each coder.mcpServers ?? [] as row (row.id)}
		<div class="mcp-row">
			<label class="mcp-toggle">
				<input
					type="checkbox"
					checked={row.enabled}
					disabled={workspace.workspaceName === null || mcpBusy}
					onchange={(e) => void onToggleMcp(row.id, e.currentTarget.checked)}
				/>
				<span class="mcp-label">{row.label}</span>
			</label>
			<code class="mcp-cmd" title={row.description}>{row.command} {row.args.join(' ')}</code>
			{#if !row.preset}
				<button type="button" class="secondary" disabled={mcpBusy} onclick={() => void onRemoveMcpServer(row.id)}>
					Remove
				</button>
			{/if}
		</div>
	{/each}
	{#if mcpDraft !== null}
		<div class="mcp-draft">
			<input type="text" bind:value={mcpDraft.label} placeholder="Label" spellcheck="false" disabled={mcpBusy} />
			<input
				type="text"
				bind:value={mcpDraft.commandLine}
				placeholder="Command, e.g. npx -y @some/mcp-server"
				spellcheck="false"
				disabled={mcpBusy}
			/>
			<input
				type="text"
				bind:value={mcpDraft.description}
				placeholder="One sentence for the model: what is this server good for?"
				spellcheck="false"
				disabled={mcpBusy}
			/>
			<input
				type="text"
				bind:value={mcpDraft.envLines}
				placeholder="Extra env (optional), KEY=VALUE"
				spellcheck="false"
				disabled={mcpBusy}
			/>
			<div class="mcp-draft-actions">
				<span class="flex-spacer"></span>
				<button type="button" class="secondary" disabled={mcpBusy} onclick={() => (mcpDraft = null)}> Cancel </button>
				<button type="button" class="primary" disabled={mcpBusy} onclick={() => void onAddMcpServer()}> Add </button>
			</div>
		</div>
	{/if}
	<span class="hint">
		Agents look up a server's tools when they need them. Servers run where the workspace runs: in its container when
		that is up, else on this computer.</span
	>
	{#if mcpError !== null}
		<span class="error">{mcpError}</span>
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		padding-bottom: var(--m-space-4);
		border-bottom: 1px solid var(--m-border);
	}
	section:last-of-type {
		border-bottom: 0;
	}
	.label-row,
	.web-key-summary,
	.web-key-row,
	.mcp-row,
	.mcp-toggle,
	.mcp-draft-actions {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
	}
	.label-name {
		font-weight: 600;
	}
	.key-status,
	.mcp-workspace {
		color: var(--m-fg-subtle);
		font-size: var(--m-text-sm);
	}
	.key-status.configured {
		color: var(--m-success);
	}
	.flex-spacer {
		flex: 1;
	}
	.web-key-row input {
		flex: 1;
		min-width: 0;
	}
	.mcp-row {
		min-height: 32px;
	}
	.mcp-toggle {
		flex: none;
		cursor: pointer;
	}
	.mcp-cmd {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mcp-draft {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
	}
	.link {
		height: auto;
		padding: 0;
		background: none;
		color: inherit;
		text-decoration: underline;
	}
</style>
