<script lang="ts">
	// Everything that needs the owner, as a list on the Sessions page (ADR 0194)
	// and one entry at a time in Canopy (ADR 0207).
	// Cards belong to the agents' sessions. Never copy them into the assistant's transcript.
	import { openUrl } from '@tauri-apps/plugin-opener';
	import { onMount, tick, untrack } from 'svelte';
	import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
	import type { RookPullRequest } from '../../../crates/moon-protocol/bindings/RookPullRequest';
	import { ipc } from '../ipc';
	import {
		askable,
		cardKey,
		cardMark,
		hasNeeds,
		holdPlaces,
		kindLabel,
		needsYou,
		stallKey,
		takesMessage,
		unexplained,
		unlisted,
		type CardEntry,
		type HeldEntry,
		type PullEntry,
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
	/** How often the servers are asked about pull requests while the queue is visible. */
	const LOOK_MS = 60_000;

	/** What a workspace last said of its pull requests, and why it said nothing. */
	type Look = { pulls: RookPullRequest[]; failed: string };

	let {
		machines,
		oneAtATime = false,
		asked = 0,
		moved = 0,
		onfocuslost,
	}: {
		machines: Machine[];
		oneAtATime?: boolean;
		/** Counts the times the owner asked for the queue. */
		asked?: number;
		/** Counts the times something around the list moved it. */
		moved?: number;
		/** Takes the focus when the list it was in leaves altogether. */
		onfocuslost?: () => void;
	} = $props();

	let cards = $state.raw<CanopyCard[]>([]);
	// The listing that the cards were loaded after.
	let checked = $state.raw<Machine[] | null>(null);
	let loaded = $state(false);
	let unanswered = $state.raw<string[]>([]);
	let problem = $state('');
	let drafts = $state<Record<string, string>>({});
	// Entries with a message or a set-aside on its way.
	let sending = $state<Record<string, boolean>>({});
	// Stalls set aside here, until a listing no longer has them.
	let setAsideStalls = $state.raw<ReadonlySet<string>>(new Set());
	let looks = $state.raw<ReadonlyMap<string, Look>>(new Map());
	// Something was dropped from the looks, and no look has said since what is left.
	let isStale = $state(false);
	let holding = $state(false);
	// The key of the entry to show one at a time.
	let selected = $state<string | null>(null);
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
	let looking = false;
	let lookAgain = false;
	// Counts what made a running look out of date.
	let lookRevision = 0;
	let lookedAt = -Infinity;
	let lookTimer: number | undefined;

	const pulls = $derived(new Map([...looks].map(([id, found]) => [id, found.pulls] as const)));
	const askableIds = $derived(JSON.stringify(askable(machines).map((space) => space.id)));
	const failedLooks = $derived(askable(machines).filter((space) => looks.get(space.id)?.failed));
	const isLookedAt = $derived(askable(machines).every((space) => looks.get(space.id)?.failed === ''));
	const live = $derived(
		needsYou(machines, cards, checked, seen, pulls).filter((entry) => !setAsideStalls.has(stallKey(entry))),
	);
	const shown = $derived.by(() => {
		previous = holdPlaces(holding ? previous : [], live);
		return previous;
	});
	const count = $derived(shown.filter((entry) => !entry.gone).length);
	const current = $derived(shown.find((entry) => entry.key === selected) ?? shown[0]);
	const currentKey = $derived(current?.key);
	const position = $derived(current ? shown.indexOf(current) : 0);
	const visible = $derived(oneAtATime ? shown.filter((entry) => entry === current) : shown);
	// Until both the sessions and their cards came, the first entry may still change.
	const isListed = $derived(
		!!checked?.some((machine) => machine.host === null && (machine.spaces.length > 0 || !!machine.error)),
	);
	const local = $derived(machines.find((machine) => machine.host === null));
	const notices = $derived(noticesOf());
	// Anything that shifts an entry under the pointer.
	const layout = $derived(
		JSON.stringify([moved, notices, visible.map((entry) => [entry.key, entry.gone, whyOf(entry)])]),
	);
	// Said only when everything was checked and nothing waits.
	const isClear = $derived(
		loaded && isLookedAt && !isStale && !!local?.spaces.length && !notices.length && !hasNeeds(machines),
	);
	const title = $derived(count ? `Needs you · ${count}` : isClear ? 'Nothing needs you.' : 'Needs you');
	// In Canopy's small window nothing shows while there is nothing to say.
	const isShown = $derived(!oneAtATime || shown.length > 0 || notices.length > 0 || asked > 0);

	// Forgotten once listed without it, so that the next stall shows.
	$effect.pre(() => {
		const listed = new Set(needsYou(machines, []).map(stallKey));
		untrack(() => {
			const kept = [...setAsideStalls].filter((stall) => listed.has(stall));
			if (kept.length < setAsideStalls.size) {
				setAsideStalls = new Set(kept);
			}
		});
	});

	// A request for the queue starts at the first entry again.
	$effect.pre(() => {
		if (asked) {
			// Pinned here: where the first entry already shows, nothing else changes.
			untrack(() => {
				letGo();
				selected = isListed ? (shown[0]?.key ?? null) : null;
			});
		}
	});

	// Stays on the shown entry while others come and go around it.
	$effect.pre(() => {
		if (isListed && current) {
			selected = current.key;
		}
	});

	// An entry shows from its top, where what is asked for stands.
	$effect(() => {
		void currentKey;
		if (oneAtATime && list) {
			list.scrollTop = 0;
		}
	});

	$effect.pre(() => {
		void position;
		void shown.length;
		untrack(rescueStepFocus);
	});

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

	// A workspace that was not looked at yet. Other changes of the listing wait for the timer.
	$effect(() => {
		void askableIds;
		untrack(() => {
			if (askable(machines).some((space) => !looks.has(space.id))) {
				void look();
			}
		});
	});

	// What the list can't say, each in one line.
	function noticesOf(): string[] {
		const silent = [...new Set([...unanswered, ...unlisted(machines)])];
		const unclear = unexplained(machines);
		return [
			problem && `Couldn’t check for permissions and questions. ${problem}`,
			local?.error && `Couldn’t list sessions. ${local.error}`,
			silent.length && `No answer from ${silent.join(', ')}. Something may wait there.`,
			unclear &&
				`Some sessions stand still without saying why. ${oneAtATime ? 'Open Sessions to see them.' : 'See the list below.'}`,
			failedLooks.length &&
				`Couldn’t look for pull requests in ${failedLooks.map((space) => space.name).join(', ')}. ${looks.get(failedLooks[0]!.id)?.failed}`,
		].filter((line): line is string => Boolean(line));
	}

	// The lines of an entry that can change its height.
	function whyOf(entry: HeldEntry): string {
		if (entry.type === 'pull') {
			return JSON.stringify([entry.pull.title, entry.goal, entry.pull.problem]);
		}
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
			void tick().then(takeFocus);
		}
	}

	function takeFocus() {
		if (heading?.isConnected) {
			heading.focus();
		} else {
			onfocuslost?.();
		}
	}

	// A previous or next button that stops working or leaves takes the focus with it.
	function rescueStepFocus() {
		const button = document.activeElement;
		if (!(button instanceof HTMLButtonElement) || !button.classList.contains('step')) {
			return;
		}
		if (!heading?.closest('section')?.contains(button)) {
			return;
		}
		void tick().then(() => {
			const isStranded = !button.isConnected || button.disabled;
			const active = document.activeElement;
			if (isStranded && (active === button || active === document.body)) {
				takeFocus();
			}
		});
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
				takeCards(pending.cards);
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

	// A Merge card that left was answered, so its pull request is asked about again.
	function takeCards(next: CanopyCard[]) {
		const stays = new Set(next.map(cardKey));
		const answered = cards.flatMap((card) =>
			card.pull_request && !stays.has(cardKey(card)) ? [card.pull_request] : [],
		);
		cards = next;
		if (answered.length) {
			forgetPulls(answered);
		}
	}

	// A workspace that fails keeps its last entries, with the reason.
	async function lookIn(id: string): Promise<Look> {
		try {
			const [answer] = await ipc.assistant.run(null, { kind: 'pull_requests', workspace: id });
			return { pulls: answer?.pull_requests ?? [], failed: '' };
		} catch (err) {
			const failed = formatError(err);
			const kept = looks.get(id)?.pulls ?? [];
			return { pulls: kept.map((pull) => unasked(pull, failed)), failed };
		}
	}

	function unasked(pull: RookPullRequest, why: string): RookPullRequest {
		return { ...pull, problem: why };
	}

	async function look() {
		if (disposed) {
			return;
		}
		if (document.visibilityState === 'hidden') {
			// Due as soon as the page shows again.
			lookedAt = -Infinity;
			return;
		}
		if (looking) {
			lookAgain = true;
			return;
		}
		looking = true;
		window.clearTimeout(lookTimer);
		lookedAt = Date.now();
		const generation = lookRevision;
		const spaces = askable(machines);
		looks = new Map([...looks].filter(([id]) => spaces.some((space) => space.id === id)));
		// Each is kept as it comes, so that a slow one holds up no other.
		await Promise.all(
			spaces.map(async ({ id }) => {
				const found = await lookIn(id);
				if (generation === lookRevision && !disposed) {
					looks = new Map(looks).set(id, found);
				}
			}),
		);
		looking = false;
		if (generation === lookRevision) {
			isStale = false;
		} else {
			lookedAt = -Infinity;
		}
		if (lookAgain) {
			lookAgain = false;
			await look();
			return;
		}
		lookLater();
	}

	// One timer, and none while hidden. On becoming visible, a look that is due runs at once.
	function lookLater() {
		window.clearTimeout(lookTimer);
		if (disposed || document.visibilityState === 'hidden') {
			return;
		}
		lookTimer = window.setTimeout(() => void look(), Math.max(0, lookedAt + LOOK_MS - Date.now()));
	}

	// Drops what the owner just dealt with, and looks again at once.
	function forgetPulls(urls: string[]) {
		const gone = new Set(urls.map((url) => url.toLowerCase()));
		const isGone = (pull: RookPullRequest) => gone.has(pull.url.toLowerCase());
		lookRevision++;
		isStale = true;
		// Not kept as gone while the owner types in another entry.
		previous = previous.filter((held) => held.type !== 'pull' || !isGone(held.pull));
		looks = new Map(
			[...looks].map(([id, found]) => [id, { ...found, pulls: found.pulls.filter((pull) => !isGone(pull)) }] as const),
		);
		void look();
	}

	function openPull(entry: PullEntry) {
		if (isWaiting(entry.key)) {
			void openUrl(entry.pull.url).catch((err: unknown) => workspace.flash(formatError(err)));
		}
	}

	async function setPullAside(entry: PullEntry) {
		if (sending[entry.key] || !isWaiting(entry.key)) {
			return;
		}
		sending[entry.key] = true;
		try {
			const { session: id, url } = entry.pull;
			await ipc.assistant.run(null, { kind: 'set_pull_aside', workspace: entry.space, id, url });
			forgetPulls([url]);
		} catch (err) {
			workspace.flash(formatError(err));
			// The session may name another pull request by now.
			void look();
		} finally {
			sending[entry.key] = false;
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
			takeCards(cards.filter((card) => cardKey(card) !== entry.key));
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

	function hasDraft(entry: SessionEntry): boolean {
		return Boolean(drafts[targetKey(entry.target)]?.trim());
	}

	// Takes a stall out of the queue until its session is written to again.
	async function setAside(entry: SessionEntry) {
		const { space, session } = entry.target;
		// Unsent words would be lost with the entry.
		if (sending[entry.key] || hasDraft(entry) || !isWaiting(entry.key)) {
			return;
		}
		sending[entry.key] = true;
		try {
			await ipc.assistant.run(null, { kind: 'set_aside', workspace: space.id, id: session.id });
			if (typingKey === entry.key) {
				letGo();
			}
			// Not kept as gone while the owner types in another entry.
			previous = previous.filter((held) => held.key !== entry.key);
			setAsideStalls = new Set([...setAsideStalls, stallKey(entry)]);
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			sending[entry.key] = false;
		}
	}

	// Previous and next. Leaving an entry ends the hold on its place.
	function step(by: number) {
		const next = shown[position + by];
		if (!next) {
			return;
		}
		letGo();
		focusedKey = null;
		selected = next.key;
	}

	function hold(key: string) {
		window.clearTimeout(releaseTimer);
		selected = key;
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
		selected = key;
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
		document.addEventListener('visibilitychange', lookLater);
		return () => {
			document.removeEventListener('visibilitychange', lookLater);
			window.clearTimeout(lookTimer);
			disposed = true;
			revision++;
			window.clearTimeout(releaseTimer);
			window.clearTimeout(retryTimer);
			void off.then((stop) => stop());
		};
	});
</script>

{#if isShown}
	<section aria-label="Needs you" class:compact={oneAtATime}>
		<div class="top">
			<h2 bind:this={heading} tabindex="-1">{title}</h2>
			{#if oneAtATime && shown.length > 1}
				<button
					type="button"
					class="step"
					aria-label="Previous request"
					disabled={position === 0}
					onclick={() => step(-1)}>‹</button
				>
				<span class="count">{position + 1} / {shown.length}</span>
				<button
					type="button"
					class="step"
					aria-label="Next request"
					disabled={position === shown.length - 1}
					onclick={() => step(1)}>›</button
				>
			{/if}
		</div>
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
					hidden={oneAtATime && entry !== current}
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
					{:else if entry.type === 'pull'}
						<p class="why">{entry.pull.title || entry.pull.url}</p>
						{#if entry.goal}
							<p>Goal: {entry.goal}</p>
						{/if}
						{#if entry.pull.problem}
							<p class="problem">Couldn’t ask the server: {entry.pull.problem}</p>
						{/if}
						{#if !entry.gone}
							<div class="actions">
								<button type="button" class="send" onclick={() => openPull(entry)}>Open</button>
								<button
									type="button"
									class="aside"
									title="Hide until the session is written to again"
									disabled={sending[entry.key]}
									onclick={() => void setPullAside(entry)}>Set aside</button
								>
							</div>
						{/if}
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
							<div class="actions">
								<button
									type="button"
									class="send"
									disabled={sending[entry.key] || !hasDraft(entry)}
									onclick={() => void send(entry)}>Send</button
								>
								{#if entry.need.kind === 'stalled'}
									<button
										type="button"
										class="aside"
										title={hasDraft(entry)
											? 'Send or clear your message first'
											: 'Hide until the session is written to again'}
										disabled={sending[entry.key] || hasDraft(entry)}
										onclick={() => void setAside(entry)}>Set aside</button
									>
								{/if}
							</div>
						{/if}
					{:else}
						<p>Answer it in the session’s own chat.</p>
					{/if}
				</li>
			{/each}
		</ul>
	</section>
{/if}

<style>
	/* At most half the page, so the session list stays usable. */
	section {
		display: flex;
		flex: none;
		flex-direction: column;
		max-height: 50%;
		overflow-wrap: anywhere;
	}
	/* Tall enough for the buttons, so that their arrival moves nothing. */
	.top {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		min-height: 25px;
		margin: var(--m-space-2) 0;
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: var(--m-text-md);
	}
	.step {
		width: 25px;
		height: 25px;
		padding: 0;
		font: inherit;
		font-size: 18px;
		line-height: 1;
		color: var(--m-fg);
		background: transparent;
		border: 1px solid #484b53;
		border-radius: 999px;
		cursor: pointer;
	}
	.step:disabled {
		opacity: 0.55;
		cursor: default;
	}
	.count {
		font:
			12px/1.5 RookMono,
			monospace;
		letter-spacing: normal;
		color: #cbd3e1;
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
	li[hidden] {
		display: none;
	}
	/* Canopy's small window. */
	.compact {
		flex: 0 1 auto;
		min-height: 0;
		max-height: 380px;
		padding: 12px 16px;
		font-size: 13px;
		background: #08090d;
		border: 1px solid #41434b;
		border-radius: 20px;
	}
	.compact .top {
		margin: 0 0 var(--m-space-2);
	}
	.compact h2 {
		font-size: 13px;
	}
	.compact ul {
		scrollbar-width: thin;
	}
	.compact li {
		padding: 0;
		border: none;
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
	.actions {
		display: flex;
		gap: var(--m-space-2);
	}
	.send,
	.aside {
		padding: 4px 12px;
		font: inherit;
		border-radius: var(--m-radius-md);
		cursor: pointer;
	}
	.send {
		color: var(--m-bg-1);
		background: var(--m-fg);
		border: none;
	}
	.aside {
		color: var(--m-fg);
		background: transparent;
		border: 1px solid var(--m-border);
	}
	.send:disabled,
	.aside:disabled {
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
