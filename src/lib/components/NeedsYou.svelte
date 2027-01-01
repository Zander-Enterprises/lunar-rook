<script lang="ts">
	// The Sessions page's list of everything that needs the owner (ADR 0194).
	// Cards belong to the agents' sessions. Never copy them into the assistant's transcript.
	import { onMount, tick, untrack } from 'svelte';
	import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
	import { ipc } from '../ipc';
	import {
		cardKey,
		cardMark,
		hasNeeds,
		holdPlaces,
		kindLabel,
		needsYou,
		takesMessage,
		unexplained,
		unlisted,
		type CardEntry,
		type HeldEntry,
		type SessionEntry,
	} from '../needs-you';
	import { formatError, type QuestionAnswer } from '../protocol';
	import { duration, targetKey, type Machine } from '../rook-assistant';
	import { workspace } from '../state.svelte';
	import { subscribe } from '../transport';
	import ToolBodyAskUser from './ToolBodyAskUser.svelte';

	/** Clicks wait this long after entries moved. */
	const SETTLE_MS = 550;
	/** Long enough for a click on the entry's own Send button to land. */
	const LET_GO_MS = 300;
	/** A workspace that did not answer sends no notice when it can again. */
	const RETRY_MS = 5000;

	let { machines }: { machines: Machine[] } = $props();

	let cards = $state.raw<CanopyCard[]>([]);
	// The listing that the cards were loaded after.
	let checked = $state.raw<Machine[] | null>(null);
	let loaded = $state(false);
	let unanswered = $state.raw<string[]>([]);
	let problem = $state('');
	let drafts = $state<Record<string, string>>({});
	let sending = $state<Record<string, boolean>>({});
	let holding = $state(false);
	let heading = $state<HTMLElement>();
	let list = $state<HTMLElement>();

	const seen = new Set<string>();
	const answering = new Set<string>();
	let revision = 0;
	let disposed = false;
	let polling = false;
	let again = false;
	let previous: HeldEntry[] = [];
	let typingKey: string | null = null;
	let focusedKey: string | null = null;
	let releaseTimer: number | undefined;
	let retryTimer: number | undefined;
	let movedAt = 0;

	const live = $derived(needsYou(machines, cards, checked, seen));
	const shown = $derived.by(() => {
		previous = holdPlaces(holding ? previous : [], live);
		return previous;
	});
	const count = $derived(shown.filter((entry) => !entry.gone).length);
	const local = $derived(machines.find((machine) => machine.host === null));
	const notices = $derived(noticesOf());
	// Anything that shifts an entry under the pointer.
	const layout = $derived(JSON.stringify([notices, shown.map((entry) => [entry.key, entry.gone, whyOf(entry)])]));
	// Said only when everything was checked and nothing waits.
	const isClear = $derived(loaded && !!local?.spaces.length && !notices.length && !hasNeeds(machines));
	const title = $derived(count ? `Needs you · ${count}` : isClear ? 'Nothing needs you.' : 'Needs you');

	$effect.pre(() => {
		void layout;
		movedAt = performance.now();
	});

	// Runs before the entries leave the page, while the focus still shows where it was.
	$effect.pre(() => {
		const keys = new Set(shown.map((entry) => entry.key));
		untrack(() => {
			rescueFocus(keys);
			keepFocus();
		});
	});

	$effect(() => {
		void machines;
		untrack(() => void refresh());
	});

	// What the list can't say, each in one line.
	function noticesOf(): string[] {
		const silent = [...new Set([...unanswered, ...unlisted(machines)])];
		const unclear = unexplained(machines);
		return [
			problem && `Couldn’t check for permissions and questions. ${problem}`,
			local?.error && `Couldn’t list sessions. ${local.error}`,
			silent.length && `No answer from ${silent.join(', ')}. Something may wait there.`,
			unclear && 'Some sessions stand still without saying why. See the list below.',
		].filter((line): line is string => Boolean(line));
	}

	function whyOf(entry: HeldEntry): string {
		return entry.type === 'session' ? entry.need.why : '';
	}

	// Moving an entry to its new place would drop the focus in it.
	function keepFocus() {
		const active = document.activeElement;
		if (!(active instanceof HTMLElement) || !list?.contains(active)) {
			return;
		}
		void tick().then(() => {
			if (active.isConnected && document.activeElement === document.body) {
				active.focus();
			}
		});
	}

	// To the heading, never to another entry's button.
	function rescueFocus(keys: Set<string>) {
		if (focusedKey === null || keys.has(focusedKey)) {
			return;
		}
		const active = document.activeElement;
		const isLost =
			!active || active === document.body || active.closest<HTMLElement>('[data-key]')?.dataset['key'] === focusedKey;
		focusedKey = null;
		if (isLost) {
			void tick().then(() => heading?.focus());
		}
	}

	async function refresh() {
		if (disposed || answering.size > 0 || polling) {
			// A card may have opened since the running load began.
			again ||= polling;
			return;
		}
		const generation = revision;
		const listing = machines;
		polling = true;
		try {
			const pending = await ipc.assistant.permissions({ kind: 'list' });
			if (generation === revision) {
				for (const card of pending.cards) {
					seen.add(cardMark(card.workspace, card.session, card.started_at_ms));
				}
				cards = pending.cards;
				unanswered = pending.unanswered;
				checked = listing;
				loaded = true;
				problem = '';
			}
		} catch (err) {
			if (generation === revision) {
				cards = [];
				unanswered = [];
				checked = null;
				problem = formatError(err);
			}
		} finally {
			polling = false;
		}
		window.clearTimeout(retryTimer);
		if (!disposed && (problem || unanswered.length)) {
			retryTimer = window.setTimeout(() => void refresh(), RETRY_MS);
		}
		if (again) {
			again = false;
			await refresh();
		}
	}

	function isWaiting(key: string): boolean {
		return shown.some((entry) => entry.key === key && !entry.gone);
	}

	// Throws when the answer did not count, so that the form stays usable.
	async function decide(entry: CardEntry, answers: QuestionAnswer[]) {
		if (disposed || answering.has(entry.key)) {
			return;
		}
		if (!isWaiting(entry.key)) {
			const reason = 'That request is no longer listed.';
			workspace.flash(reason);
			throw new Error(reason);
		}
		answering.add(entry.key);
		revision++;
		const { workspace: id, session, call_id } = entry.card;
		try {
			await ipc.assistant.permissions({ kind: 'decide', workspace: id, session, call_id, answers });
			if (typingKey === entry.key) {
				letGo();
			}
			cards = cards.filter((card) => cardKey(card) !== entry.key);
		} catch (err) {
			workspace.flash(formatError(err));
			throw err;
		} finally {
			answering.delete(entry.key);
			void refresh();
		}
	}

	async function send(entry: SessionEntry) {
		const { space, session } = entry.target;
		const draftKey = targetKey(entry.target);
		const text = drafts[draftKey]?.trim();
		if (!text || sending[entry.key] || !isWaiting(entry.key)) {
			return;
		}
		sending[entry.key] = true;
		try {
			await ipc.assistant.run(null, { kind: 'send', workspace: space.id, id: session.id, text });
			drafts[draftKey] = '';
			if (typingKey === entry.key) {
				letGo();
			}
			workspace.flash('Message sent');
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			sending[entry.key] = false;
		}
	}

	function hold(key: string) {
		window.clearTimeout(releaseTimer);
		typingKey = key;
		holding = true;
	}

	function letGo() {
		window.clearTimeout(releaseTimer);
		typingKey = null;
		holding = false;
	}

	function focusIn(event: FocusEvent, key: string) {
		focusedKey = key;
		if (event.target instanceof HTMLTextAreaElement) {
			hold(key);
		} else if (typingKey === key) {
			window.clearTimeout(releaseTimer);
		}
	}

	function focusOut(event: FocusEvent & { currentTarget: HTMLElement }, key: string) {
		const next = event.relatedTarget;
		if (next instanceof Node && event.currentTarget.contains(next)) {
			return;
		}
		// With no next element, the focused one may only have been disabled.
		if (next) {
			focusedKey = null;
		}
		if (typingKey === key) {
			window.clearTimeout(releaseTimer);
			releaseTimer = window.setTimeout(letGo, LET_GO_MS);
		}
	}

	// The click's own time, since a busy window can handle it late. Some Linux
	// compositors give times of another clock, which don't count.
	function clickedAt(event: MouseEvent): number {
		const now = performance.now();
		const isPlausible = event.timeStamp <= now && event.timeStamp > now - 10_000;
		return isPlausible ? event.timeStamp : now;
	}

	// A double click must not answer the entry that moved up. Keyboard clicks
	// have no click count and stay on their own entry.
	function stopEarlyClick(event: MouseEvent) {
		if (event.detail > 0 && clickedAt(event) - movedAt < SETTLE_MS) {
			event.preventDefault();
			event.stopPropagation();
		}
	}

	onMount(() => {
		const off = subscribe('rook-sessions-changed', () => void refresh());
		return () => {
			disposed = true;
			revision++;
			window.clearTimeout(releaseTimer);
			window.clearTimeout(retryTimer);
			void off.then((stop) => stop());
		};
	});
</script>

<section aria-label="Needs you">
	<h2 bind:this={heading} tabindex="-1">{title}</h2>
	{#each notices as notice (notice)}
		<p class="problem" role="alert">{notice}</p>
	{/each}
	<ul bind:this={list} onclickcapture={stopEarlyClick}>
		{#each shown as entry (entry.key)}
			<li
				data-key={entry.key}
				onfocusin={(event) => focusIn(event, entry.key)}
				onfocusout={(event) => focusOut(event, entry.key)}
				oninput={() => hold(entry.key)}
				class:gone={entry.gone}
			>
				<header>
					<strong>{kindLabel(entry)}</strong>
					<span class="where">{[entry.workspace, entry.project, entry.title].filter(Boolean).join(' / ')}</span>
					<span>{duration(Date.now() - entry.since)}</span>
				</header>
				{#if entry.gone}
					<p>No longer listed</p>
				{/if}
				{#if entry.type === 'card'}
					<ToolBodyAskUser
						args={{ questions: entry.card.questions }}
						result={undefined}
						hasResult={false}
						callId={entry.card.call_id}
						respond={(answers) => decide(entry, answers)}
					/>
				{:else if takesMessage(entry)}
					{@const draftKey = targetKey(entry.target)}
					<p class="why">{entry.need.why}</p>
					<textarea
						rows="2"
						aria-label="Message to {entry.title}"
						placeholder="Message this session… (Shift+Enter for a new line)"
						bind:value={drafts[draftKey]}
						readonly={entry.gone || sending[entry.key]}
						onkeydown={(event) => {
							if (event.key === 'Enter' && !event.shiftKey) {
								event.preventDefault();
								void send(entry);
							}
						}}
					></textarea>
					{#if !entry.gone}
						<button
							type="button"
							class="send"
							disabled={sending[entry.key] || !drafts[draftKey]?.trim()}
							onclick={() => void send(entry)}>Send</button
						>
					{/if}
				{:else}
					<p>Answer it in the session’s own chat.</p>
				{/if}
			</li>
		{/each}
	</ul>
</section>

<style>
	/* At most half the page, so the session list stays usable. */
	section {
		display: flex;
		flex: none;
		flex-direction: column;
		max-height: 50%;
		overflow-wrap: anywhere;
	}
	h2 {
		margin: var(--m-space-2) 0;
		font-size: var(--m-text-md);
	}
	p {
		margin: 0;
		color: var(--m-fg-muted);
	}
	.problem {
		color: var(--m-danger);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		min-height: 0;
		margin: 0;
		padding: 0;
		overflow: auto;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-2);
		padding: var(--m-space-2);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
	}
	/* What left offers no answer, but keeps what was typed. */
	.gone :global(.ask-options),
	.gone :global(.ask-actions) {
		display: none;
	}
	header {
		display: flex;
		gap: var(--m-space-2);
		color: var(--m-fg-muted);
	}
	strong {
		color: var(--m-fg);
		white-space: nowrap;
	}
	.where {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.why {
		color: var(--m-fg);
	}
	textarea {
		box-sizing: border-box;
		width: 100%;
		padding: var(--m-space-2);
		resize: vertical;
		font: inherit;
		color: var(--m-fg);
		background: var(--m-bg-1);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-md);
	}
	.send {
		align-self: flex-start;
		padding: 4px 12px;
		font: inherit;
		color: var(--m-bg-1);
		background: var(--m-fg);
		border: none;
		border-radius: var(--m-radius-md);
		cursor: pointer;
	}
	.send:disabled {
		opacity: 0.5;
		cursor: default;
	}
	h2:focus-visible,
	textarea:focus-visible,
	button:focus-visible {
		outline: 2px solid var(--m-accent);
		outline-offset: -2px;
	}
</style>
