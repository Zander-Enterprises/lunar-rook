// What needs the owner and in what order, on the Sessions page and in Canopy
// (ADR 0194, ADR 0207).
import type { CanopyCard } from '../../crates/moon-protocol/bindings/CanopyCard';
import type { CanopyKind } from '../../crates/moon-protocol/bindings/CanopyKind';
import type { RookNeed } from '../../crates/moon-protocol/bindings/RookNeed';
import type { RookNeedKind } from '../../crates/moon-protocol/bindings/RookNeedKind';
import type { RookPullRequest } from '../../crates/moon-protocol/bindings/RookPullRequest';
import type { RookWorkspace } from '../../crates/moon-protocol/bindings/RookWorkspace';
import { targetKey, type Machine, type Target } from './rook-assistant';

const KIND_LABELS: Record<CanopyKind, string> = {
	command: 'Command',
	write: 'File write',
	agent_file: 'Agent file',
	cloud: 'Cloud models',
	folder: 'Folder',
	look: 'Screen look',
	claude_permission: 'Claude Code',
	question: 'Question',
};

const NEED_LABELS: Record<RookNeedKind, string> = {
	permission: 'Permission',
	question: 'Question',
	blocked: 'Blocked goal',
	stalled: 'Stalled',
};

// Cards first, since an agent is in the middle of its work.
const GROUPS: Record<RookNeedKind, number> = { permission: 0, question: 0, blocked: 1, stalled: 2 };
// A finished pull request holds up nothing by itself.
const PULL_GROUP = 3;

type Place = { workspace: string; project: string; title: string };
type Common = Place & { key: string; group: number; since: number };
export type CardEntry = Common & { type: 'card'; card: CanopyCard };
export type SessionEntry = Common & { type: 'session'; target: Target; need: RookNeed };
export type PullEntry = Common & { type: 'pull'; space: string; goal: string; pull: RookPullRequest };
export type Entry = CardEntry | SessionEntry | PullEntry;
export type HeldEntry = Entry & { gone: boolean };

export function cardKey(card: CanopyCard): string {
	// With the time, since some models number their calls from zero each turn.
	return JSON.stringify(['card', card.workspace, card.session, card.call_id, card.started_at_ms]);
}

/** A card as a session's need names it: by when it opened. */
export function cardMark(workspace: string, session: string, startedAtMs: number): string {
	return JSON.stringify([workspace, session, startedAtMs]);
}

/** Names one stall, so that a later one of the same session shows again. */
export function stallKey({ key, since }: Entry): string {
	return JSON.stringify([key, since]);
}

export function kindLabel(entry: Entry): string {
	if (entry.type === 'pull' || (entry.type === 'card' && entry.card.pull_request)) {
		return 'Pull request';
	}
	return entry.type === 'card' ? KIND_LABELS[entry.card.kind] : NEED_LABELS[entry.need.kind];
}

/** A session entry that a message resumes. A card is answered on the card. */
export function takesMessage({ need }: SessionEntry): boolean {
	return need.kind === 'blocked' || need.kind === 'stalled';
}

/** Running workspaces whose sessions could not be listed. */
export function unlisted(machines: Machine[]): string[] {
	return machines
		.filter((machine) => machine.host === null)
		.flatMap(({ spaces }) => spaces.filter((space) => space.unanswered).map((space) => space.name));
}

/** How many listed sessions stand still without saying what they need, as those
 *  of an older Rook do. One that was set aside needs nothing. */
export function unexplained(machines: Machine[]): number {
	return localSessions(machines).filter(({ session }) => {
		if (session.archived || session.facts?.need || session.facts?.set_aside) {
			return false;
		}
		const state = session.facts?.state;
		return state === 'waiting_for_owner' || state === 'stalled' || (session.running && !session.facts);
	}).length;
}

/** The workspaces of this PC that can be asked about pull requests: those that run. */
export function askable(machines: Machine[]): RookWorkspace[] {
	return machines
		.filter((machine) => machine.host === null)
		.flatMap(({ spaces }) => spaces.filter((space) => space.error === null || space.unanswered));
}

/** Whether any listed session needs the owner, shown or not. */
export function hasNeeds(machines: Machine[]): boolean {
	return needsOf(localSessions(machines)).length > 0;
}

function localSessions(machines: Machine[]): Target[] {
	return machines
		.filter((machine) => machine.host === null)
		.flatMap(({ host, spaces }) =>
			spaces
				.filter((space) => space.error === null)
				.flatMap((space) => space.sessions.map((session) => ({ host, space, session }))),
		);
}

function placeOf({ space, session }: Target): Place {
	return { workspace: space.name, project: session.project, title: session.title || session.id };
}

// A card always shows, also one of a session that is not listed, such as a
// scratch chat. An agent waits on it either way.
function cardEntry(listed: Target[], card: CanopyCard): CardEntry {
	const target = listed.find(({ space, session }) => space.id === card.workspace && session.id === card.session);
	const place = target
		? placeOf(target)
		: { workspace: card.workspace_name, project: '', title: card.title || card.session };
	const group = card.pull_request ? PULL_GROUP : 0;
	return { type: 'card', key: cardKey(card), group, since: card.started_at_ms, card, ...place };
}

// One entry for each pull request, and none for one whose Merge card is open.
function pullEntries(machines: Machine[], cards: CanopyCard[], pulls: PullRequests): PullEntry[] {
	const listed = new Set(cards.flatMap((card) => (card.pull_request ? [card.pull_request.toLowerCase()] : [])));
	const entries: PullEntry[] = [];
	for (const space of askable(machines)) {
		for (const pull of pulls.get(space.id) ?? []) {
			const url = pull.url.toLowerCase();
			if (listed.has(url)) {
				continue;
			}
			listed.add(url);
			const session = space.sessions.find((row) => row.id === pull.session);
			entries.push({
				type: 'pull',
				key: JSON.stringify(['pull', url]),
				group: PULL_GROUP,
				since: pull.since_ms,
				space: space.id,
				goal: session?.facts?.goal?.text ?? '',
				pull,
				workspace: space.name,
				project: session?.project ?? '',
				title: session?.title || pull.session,
			});
		}
	}
	return entries;
}

function sessionEntry(target: Target, need: RookNeed): SessionEntry {
	const key = targetKey(target);
	return {
		type: 'session',
		// Its own key, so that it never takes the place of a message box.
		key: need.kind === 'permission' || need.kind === 'question' ? `unshown:${key}` : key,
		group: GROUPS[need.kind],
		since: need.since_ms,
		target,
		need,
		...placeOf(target),
	};
}

function needsOf(listed: Target[]): SessionEntry[] {
	return listed.flatMap((target) => {
		const need = target.session.archived ? null : target.session.facts?.need;
		return need ? [sessionEntry(target, need)] : [];
	});
}

// Sessions that wait on a card which never came, such as one of a shape Canopy can't show.
function unshownEntries(listed: Target[], cards: CanopyCard[], seen: ReadonlySet<string>): Entry[] {
	return needsOf(listed).filter((entry) => {
		const { space, session } = entry.target;
		if (takesMessage(entry) || seen.has(cardMark(space.id, session.id, entry.since))) {
			return false;
		}
		return !cards.some((card) => card.workspace === space.id && card.session === session.id);
	});
}

/** The pull requests of each workspace, by its id. */
export type PullRequests = ReadonlyMap<string, RookPullRequest[]>;

/** Everything that needs the owner. `checked` is the listing the cards were
 *  loaded after, and `seen` marks every card that ever came. */
export function needsYou(
	machines: Machine[],
	cards: CanopyCard[],
	checked: Machine[] | null = null,
	seen: ReadonlySet<string> = new Set(),
	pulls: PullRequests = new Map(),
): Entry[] {
	const listed = localSessions(machines);
	const entries = [
		...cards.map((card) => cardEntry(listed, card)),
		...needsOf(listed).filter(takesMessage),
		...unshownEntries(localSessions(checked ?? []), cards, seen),
		...pullEntries(machines, cards, pulls),
	];
	return entries.toSorted((a, b) => a.group - b.group || a.since - b.since || a.key.localeCompare(b.key));
}

/** Keeps what is shown in place while the owner types: what left stays, marked
 *  as gone, and what is new goes at the end. */
export function holdPlaces(shown: Entry[], next: Entry[]): HeldEntry[] {
	const waiting = new Map(next.map((entry) => [entry.key, entry]));
	const kept = shown.map((entry) => {
		const current = waiting.get(entry.key);
		waiting.delete(entry.key);
		return held(current ?? entry, !current);
	});
	return [...kept, ...[...waiting.values()].map((entry) => held(entry, false))];
}

function held(entry: Entry, gone: boolean): HeldEntry {
	return { ...entry, gone };
}
