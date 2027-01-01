<script lang="ts">
	import { onMount } from 'svelte';
	import { confirm } from '@tauri-apps/plugin-dialog';
	import { coder } from '../coder.svelte';
	import { dictation, mergeWords } from '../dictation.svelte';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';
	import { subscribe } from '../transport';
	import { workspace } from '../state.svelte';
	import {
		callLabel,
		duration,
		findSessions,
		hostReloader,
		needsRetry,
		stalledFor,
		stateOf,
		status,
		targetKey,
		type Machine,
		type Target,
		type SessionRequest,
	} from '../rook-assistant';
	import type { RookDigest } from '../../../crates/moon-protocol/bindings/RookDigest';
	import RefreshIcon from './icons/RefreshIcon.svelte';
	import MicIcon from './icons/MicIcon.svelte';

	// Canopy's popup and the Sessions page (ADR 0187) show this one list. `page`
	// lists the open workspaces of this PC only.
	let {
		request = null,
		back,
		page = false,
		onload,
	}: {
		request?: SessionRequest | null;
		back?: () => void;
		page?: boolean;
		onload?: (machines: Machine[]) => void;
	} = $props();

	const RETRY_MS = 5000;

	let machines = $state<Machine[]>([]);
	let refreshing = $state(false);
	let search = $state('');
	let runningOnly = $state(false);
	let selected = $state('');
	let digest = $state<RookDigest | null>(null);
	let digestNote = $state('');
	let detail = $state('');
	let starting = $state(false);
	let startSpace = $state('');
	let startProject = $state('');
	let startText = $state('');
	const local = $derived(machines.find((m) => m.host === null)?.spaces.filter((s) => !s.error) ?? []);
	const startProjects = $derived(local.find((s) => s.id === startSpace)?.projects ?? []);

	async function openDetail(target: Target, item: string) {
		detail = 'Reading…';
		try {
			const result = await ipc.assistant.run(target.host, {
				kind: 'detail',
				workspace: target.space.id,
				id: target.session.id,
				item,
			});
			detail = result[0]?.text ?? '';
		} catch (err) {
			detail = formatError(err);
		}
	}

	async function startSession() {
		busy = true;
		try {
			await ipc.assistant.run(null, {
				kind: 'start',
				workspace: startSpace,
				project: startProject,
				text: startText.trim(),
			});
			startText = '';
			starting = false;
			workspace.flash('Session started');
			await reloader.all();
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			busy = false;
		}
	}

	async function select(target: Target) {
		const key = targetKey(target);
		selected = selected === key ? '' : key;
		digest = null;
		digestNote = '';
		detail = '';
		if (!selected || target.space.error) {
			return;
		}
		try {
			const result = await ipc.assistant.run(target.host, {
				kind: 'inspect',
				workspace: target.space.id,
				id: target.session.id,
			});
			if (selected === key) {
				digest = result[0]?.sessions[0]?.digest ?? null;
				digestNote = digest ? '' : 'Nothing to show yet.';
			}
		} catch (err) {
			if (selected === key) {
				digestNote = formatError(err);
			}
		}
	}
	let drafts = $state<Record<string, string>>({});
	let busy = $state(false);
	const voicePhase = $derived(dictation.phaseFor('sessions'));
	const recording = $derived(voicePhase !== 'idle');
	let disposed = false;
	let retryTimer: number | undefined;
	function isListed(target: Target): boolean {
		return !page || (!target.space.error && !target.session.archived);
	}
	const matches = $derived(findSessions(machines, search, runningOnly).filter(isListed));
	const running = $derived(findSessions(machines, '', true).length);
	$effect(() => onload?.($state.snapshot(machines)));

	// Loads the named hosts, plus any not listed yet.
	async function load(changed: Set<string | null> | null) {
		refreshing = true;
		try {
			const catalog = page ? [] : await ipc.workspaces.catalog();
			const hosts = [...new Set([null, ...catalog.flatMap((m) => (m.remote ? [m.remote.host] : []))])];
			const stale = hosts.filter((host) => !changed || changed.has(host) || !machines.some((m) => m.host === host));
			machines = hosts.map((host) => machines.find((m) => m.host === host) ?? { host, spaces: [] });
			await Promise.all(stale.map((host) => loadHost(host, hosts.indexOf(host))));
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			refreshing = false;
		}
		window.clearTimeout(retryTimer);
		if (!disposed && needsRetry(machines)) {
			retryTimer = window.setTimeout(() => void reloader.changed(null), RETRY_MS);
		}
	}

	async function loadHost(host: string | null, index: number) {
		try {
			const spaces = await ipc.assistant.run(host, { kind: 'list' });
			machines[index] = { host, spaces };
		} catch (err) {
			machines[index] = { host, spaces: [], error: formatError(err) };
		}
	}

	// The list reloads on change notices, and on a timer only while a list is
	// missing. Not while hidden or recording.
	const reloader = hostReloader(load, () => disposed || document.hidden || recording);
	$effect(() => {
		if (!recording) {
			void reloader.flush();
		}
	});

	function route(command: SessionRequest) {
		if (busy || recording) {
			workspace.flash('Finish the current action first.');
			return;
		}
		search = command.query;
		runningOnly = command.running;
		selected = '';
		if (!search) {
			coder.draft = '';
			return;
		}
		const found = findSessions(machines, search, runningOnly);
		const target = found[0];
		if (refreshing || found.length !== 1 || !target || target.space.error) {
			workspace.flash(
				refreshing
					? 'Checking machines. Try again when the list refreshes.'
					: 'Choose one available session or narrow the search.',
			);
			return;
		}
		void select(target);
		if (command.message) {
			const key = targetKey(target);
			if (target.session.archived || drafts[key]?.trim()) {
				workspace.flash('Check the selected session before replacing its draft.');
				return;
			}
			drafts[key] = command.message;
			workspace.flash('Review the follow-up, then press Send.');
		}
		coder.draft = '';
	}

	// Listen first, then subscribe, so no notice is lost. Returns what ends both.
	async function watchSessions() {
		const off = await subscribe('rook-sessions-changed', (host: string | null) => void reloader.changed(host));
		try {
			const view = await ipc.assistant.watch();
			return () => {
				off();
				void ipc.assistant.unwatch(view);
			};
		} catch (err) {
			off();
			workspace.flash(formatError(err));
			return () => {};
		}
	}

	onMount(() => {
		const watching = watchSessions();
		void reloader.all().then(() => {
			if (request && !disposed) {
				route(request);
			}
		});
		const shown = () => void reloader.flush();
		document.addEventListener('visibilitychange', shown);
		return () => {
			disposed = true;
			window.clearTimeout(retryTimer);
			document.removeEventListener('visibilitychange', shown);
			void watching.then((stop) => stop());
			// The drafts go with this view, so nothing could receive the words.
			if (dictation.phaseFor('sessions') !== 'idle') {
				void dictation.cancel();
			}
		};
	});

	function dictate(key: string) {
		if (recording) {
			void dictation.finish();
			return;
		}
		void dictation.start({
			surface: 'sessions',
			chat: key,
			add: (words) => {
				drafts[key] = mergeWords(drafts[key] ?? '', words);
			},
			report: (message) => workspace.flash(message),
		});
	}

	// `goal` is sent as the owner's own `/goal` message (ADR 0178).
	async function manage(target: Target, kind: 'send' | 'stop' | 'goal', goal = '') {
		const { host, space, session } = target;
		const key = targetKey(target);
		const id = session.id;
		const text = kind === 'goal' ? `/goal ${goal}` : (drafts[key]?.trim() ?? '');
		busy = true;
		try {
			if (
				kind === 'stop' &&
				!(await confirm(`Stop “${session.title || id}” in ${space.name} on ${host ?? 'this PC'}?`, {
					title: 'Canopy',
					okLabel: 'Stop turn',
				}))
			) {
				return;
			}
			await ipc.assistant.run(
				host,
				kind === 'stop' ? { kind, workspace: space.id, id } : { kind: 'send', workspace: space.id, id, text },
			);
			if (kind === 'send') {
				drafts[key] = '';
			}
			if (kind === 'goal') {
				drafts[goalKey(target)] = '';
			}
			workspace.flash(kind === 'stop' ? 'Stop requested' : kind === 'goal' ? 'Goal sent' : 'Message sent');
			await reloader.all();
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			busy = false;
		}
	}

	function goalKey(target: Target): string {
		return `goal:${targetKey(target)}`;
	}

	function canStop({ session }: Target): boolean {
		return session.running || session.facts?.goal?.status === 'active';
	}

	function addContext(target: Target) {
		const { session, host, space } = target;
		const line = [
			host ?? 'This PC',
			space.name,
			session.project,
			session.title || session.id,
			space.error ? 'Offline' : status(session),
		].join(' / ');
		coder.draft = [coder.draft, line].filter(Boolean).join('\n');
		back?.();
	}
</script>

<section aria-label="IDE sessions">
	<header>
		<strong>Sessions</strong>
		<button
			type="button"
			title="Refresh sessions"
			aria-label="Refresh sessions"
			disabled={refreshing || recording}
			onclick={() => void reloader.all()}><RefreshIcon /></button
		>
	</header>
	<input
		type="search"
		aria-label="Find sessions"
		placeholder="Find a session or machine"
		bind:value={search}
		disabled={recording}
	/>
	<div class="filters">
		<button type="button" aria-pressed={!runningOnly} disabled={recording} onclick={() => (runningOnly = false)}
			>All sessions</button
		>
		<button type="button" aria-pressed={runningOnly} disabled={recording} onclick={() => (runningOnly = true)}
			>Running {running}</button
		>
	</div>
	{#if local.length}
		<div class="start">
			<button
				type="button"
				aria-expanded={starting}
				onclick={() => {
					starting = !starting;
					startSpace ||= local[0]?.id ?? '';
					startProject ||= local[0]?.projects[0] ?? '';
				}}>New session</button
			>
			{#if starting}
				<select aria-label="Workspace" bind:value={startSpace} onchange={() => (startProject = startProjects[0] ?? '')}>
					{#each local as space (space.id)}<option value={space.id}>{space.name}</option>{/each}
				</select>
				<select aria-label="Project" bind:value={startProject}>
					{#each startProjects as project (project)}<option value={project}>{project}</option>{/each}
				</select>
				<textarea rows="3" aria-label="First message" placeholder="What should it do?" bind:value={startText}
				></textarea>
				<button type="button" class="send" disabled={busy || !startText.trim()} onclick={() => void startSession()}
					>Start</button
				>
			{/if}
		</div>
	{/if}
	<div class="list">
		{#each matches as target (targetKey(target))}
			{@const key = targetKey(target)}
			{@const s = target.session}
			<div class="row" class:chosen={key === selected}>
				<button
					type="button"
					class="pick"
					aria-expanded={key === selected}
					disabled={recording || busy}
					onclick={() => void select(target)}
				>
					<span class="label">{s.title || 'Untitled session'}</span>
					<span class="location">{target.host ?? 'This PC'} · {target.space.name} / {s.project}</span>
					<span
						class="state"
						class:live={s.running}
						class:waiting={stateOf(s) === 'waiting_for_owner'}
						class:failed={stateOf(s) === 'stalled' || (!s.running && s.failed)}
						>{target.space.error ? 'Offline' : status(s)}</span
					>
					{#if s.facts && !target.space.error}
						{@const facts = s.facts}
						{@const stalled = stalledFor(facts, Date.now())}
						{#if facts.goal}
							<span class="location">Goal ({facts.goal.status}): {facts.goal.text}</span>
						{/if}
						{#if facts.changed_at_ms !== null}
							<span class="location">{new Date(facts.changed_at_ms).toLocaleString()}: {facts.change}</span>
						{/if}
						<span class="location">
							Worked {duration(facts.worked_ms)}{stalled ? ` · stalled ${duration(stalled)}` : ''}{facts.commits.length
								? ` · ${facts.commits.length === 1 ? '1 commit' : `${facts.commits.length} commits`}`
								: ''}{facts.pull_request ? ` · PR ${facts.pull_request.split('/').at(-1)}` : ''}
						</span>
					{/if}
				</button>
				{#if key === selected}
					<div class="details">
						{#if target.space.error}
							<p>Open {target.space.name} in Rook on {target.host ?? 'this PC'} to manage this session.</p>
						{:else if digest}
							{#if s.facts}
								{#if s.facts.goal?.note}<p>{s.facts.goal.note}</p>{/if}
								{#if s.facts.waiting_for.length}<p><strong>Waits for</strong> {s.facts.waiting_for.join(', ')}</p>{/if}
								{#each s.facts.commits as commit (commit)}<p>{commit}</p>{/each}
								{#if s.facts.pull_request}<p>{s.facts.pull_request}</p>{/if}
							{/if}
							<div class="digest">
								{#if digest.waiting}<p class="waiting">
										Waiting for you: {digest.waiting}. Only you can answer it.
									</p>{/if}
								{#if digest.ask}<p><strong>Asked</strong> {digest.ask}</p>{/if}
								{#if digest.answer}
									<p>
										<button type="button" class="link" onclick={() => void openDetail(target, 'answer')}>Answer</button>
										{digest.answer}
									</p>
								{/if}
								{#if digest.calls.length}
									<ul class="calls">
										{#if digest.earlier_calls}<li>{digest.earlier_calls} earlier calls</li>{/if}
										{#each digest.calls as call (call.id)}
											<li>
												<button type="button" class="link" onclick={() => void openDetail(target, call.id)}
													>{callLabel(call)}</button
												>
											</li>
										{/each}
									</ul>
								{/if}
								{#if digest.files_changed.length}
									<p>
										<strong>Changed</strong>
										{digest.files_changed.join(', ')}{digest.files_changed_more
											? ` and ${digest.files_changed_more} more`
											: ''}
									</p>
								{/if}
								{#each digest.errors as error (error)}<p class="failed">{error}</p>{/each}
							</div>
							{#if detail}<pre class="preview">{detail}</pre>{/if}
						{:else}
							<p>{digestNote || 'Reading summary…'}</p>
						{/if}
						{#if !s.archived && !target.space.error}
							<textarea
								rows="3"
								aria-label="Follow-up for {s.title || s.id}"
								placeholder="Message this session…"
								bind:value={drafts[key]}
								disabled={busy}
							></textarea>
							<div class="actions">
								<button
									type="button"
									title="Dictate locally"
									aria-label="Dictate locally"
									aria-pressed={voicePhase === 'recording'}
									disabled={busy || refreshing || (recording && voicePhase !== 'recording')}
									onclick={() => dictate(key)}><MicIcon />{voicePhase === 'recording' ? ' Finish' : ''}</button
								>
								{#if recording}
									<button type="button" onclick={() => void dictation.cancel()}>Discard</button>
								{:else}
									<button
										type="button"
										class="send"
										disabled={busy || !drafts[key]?.trim()}
										onclick={() => void manage(target, 'send')}>Send</button
									>
									{#if canStop(target)}
										<button type="button" class="stop" disabled={busy} onclick={() => void manage(target, 'stop')}
											>Stop</button
										>
									{/if}
								{/if}
							</div>
							<form
								class="actions"
								onsubmit={(event) => {
									event.preventDefault();
									const goal = drafts[goalKey(target)]?.trim();
									if (goal && !busy) {
										void manage(target, 'goal', goal);
									}
								}}
							>
								<input
									class="goal"
									aria-label="Goal for {s.title || s.id}"
									placeholder="Set a goal: what done means"
									bind:value={drafts[goalKey(target)]}
									disabled={busy}
								/>
								<button type="submit" disabled={busy || !drafts[goalKey(target)]?.trim()}>Set goal</button>
								{#if s.facts?.goal}
									<button type="button" disabled={busy} onclick={() => void manage(target, 'goal', 'stop')}
										>Remove goal</button
									>
								{/if}
							</form>
						{/if}
						{#if back && coder.view === 'session'}
							<button
								type="button"
								class="context"
								title="Add this session’s title, location and status to your unsent draft"
								onclick={() => addContext(target)}>Add status to chat</button
							>
						{/if}
					</div>
				{/if}
			</div>
		{:else}
			<p>
				{refreshing
					? 'Checking workspaces…'
					: search
						? 'No matching sessions.'
						: runningOnly
							? 'No sessions running.'
							: 'No sessions in open workspaces.'}
			</p>
		{/each}
	</div>
	<details hidden={page}>
		<summary>Machines · {machines.length}</summary>
		{#each machines as machine (machine.host)}
			<strong>{machine.host ?? 'This PC'}</strong>
			{#if machine.error}<p>{machine.error}</p>{/if}
			{#each machine.spaces as space (space.id)}
				<div class="space" title={space.error ?? space.name}>
					<span>{space.name}</span>
					<span>{space.error ? 'Offline' : space.sessions.length}</span>
				</div>
			{/each}
		{/each}
	</details>
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		flex: 1;
		font-size: var(--m-text-sm);
		color: var(--m-fg-muted);
	}
	header,
	.actions,
	.filters,
	.space {
		display: flex;
		align-items: center;
		gap: 4px;
	}
	header {
		padding: 0 10px 6px 14px;
	}
	header strong {
		font-size: 18px;
		color: var(--m-fg);
		margin-right: auto;
		letter-spacing: -0.5px;
	}
	button {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		font: inherit;
		cursor: pointer;
		border: none;
		border-radius: var(--m-radius-md);
		background: none;
		color: inherit;
		padding: 6px;
	}
	button:disabled {
		cursor: default;
		opacity: 0.5;
	}
	button:hover:enabled,
	button[aria-pressed='true'],
	.chosen {
		color: var(--m-fg);
		background: var(--m-bg-3);
	}
	input,
	textarea {
		font: inherit;
		background: var(--m-bg-1);
		color: var(--m-fg);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
		padding: 8px;
		min-width: 0;
	}
	input {
		margin: 0 12px;
	}
	input.goal {
		margin: 0;
		flex: 1;
	}
	button:focus-visible,
	input:focus-visible,
	textarea:focus-visible,
	summary:focus-visible {
		outline: 2px solid var(--m-accent);
		outline-offset: -2px;
	}
	textarea {
		resize: vertical;
		box-sizing: border-box;
		width: 100%;
	}
	.filters {
		padding: 8px 10px;
	}
	.filters button {
		font-weight: 500;
	}
	.list {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 0 6px;
	}
	.row {
		border-radius: var(--m-radius-md);
		margin: 2px 0;
	}
	.pick {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		text-align: left;
		width: 100%;
		padding: 9px 8px;
		gap: 4px;
	}
	.label,
	.location,
	.space span {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.label {
		color: var(--m-fg);
		font-weight: 500;
	}
	.location {
		grid-column: 1/-1;
		font-size: var(--m-text-xs);
		color: var(--m-fg-muted);
	}
	.state {
		grid-area: 1/2;
		font-size: var(--m-text-xs);
	}
	.live,
	.context:hover {
		color: var(--m-accent);
	}
	.failed,
	.stop {
		color: var(--m-danger);
	}
	.start {
		padding: 0 10px 8px;
		display: grid;
		gap: 6px;
	}
	.start .send {
		background: var(--m-fg);
		color: var(--m-bg-1);
		padding: 4px 12px;
	}
	.calls {
		list-style: none;
		margin: 0;
		padding: 0 8px;
		font-size: var(--m-text-xs);
	}
	.link {
		color: var(--m-accent);
		text-align: left;
	}
	.state.waiting,
	.waiting {
		color: var(--m-accent);
	}
	.preview {
		white-space: pre-wrap;
		max-height: 12em;
		overflow: auto;
		margin: 0 0 8px;
		line-height: 1.5;
	}
	.details {
		padding: 0 8px 8px;
	}
	.actions {
		margin-top: 4px;
	}
	.actions .send {
		background: var(--m-fg);
		color: var(--m-bg-1);
		padding: 4px 12px;
	}
	.stop {
		margin-left: auto;
	}
	.context {
		font-size: var(--m-text-xs);
	}
	p {
		padding: 6px 8px;
		overflow-wrap: anywhere;
	}
	details {
		border-top: 1px solid var(--m-border);
		padding: 8px 14px 0;
		max-height: 35%;
		overflow: auto;
	}
	summary {
		cursor: pointer;
		padding: 5px 0;
	}
	details strong {
		display: block;
		color: var(--m-fg);
		margin: 8px 0;
		overflow-wrap: anywhere;
	}
	.space {
		justify-content: space-between;
		min-height: 24px;
	}
</style>
