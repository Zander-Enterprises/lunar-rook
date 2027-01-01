import type { RookCall } from '../../crates/moon-protocol/bindings/RookCall';
import type { RookEvent } from '../../crates/moon-protocol/bindings/RookEvent';
import type { RookFacts } from '../../crates/moon-protocol/bindings/RookFacts';
import type { RookState } from '../../crates/moon-protocol/bindings/RookState';
import type { RookSession } from '../../crates/moon-protocol/bindings/RookSession';
import type { RookWorkspace } from '../../crates/moon-protocol/bindings/RookWorkspace';
import type { CoderEvent } from './protocol';

export type Machine = { host: string | null; spaces: RookWorkspace[]; error?: string };
export type Target = { host: string | null; space: RookWorkspace; session: RookSession };

export function targetKey({ host, space, session }: Target): string {
	return JSON.stringify([host, space.id, session.id]);
}

/** One line for a collapsed tool call: the tool, how often, and what it acted on. */
export function callLabel(call: RookCall): string {
	const times = call.count > 1 ? ` ×${call.count}` : '';
	return `${call.name}${times}${call.target ? ` ${call.target}` : ''}${call.failed ? ' (failed)' : ''}`;
}

export const STATE_LABELS: Record<RookState, string> = {
	working: 'Working',
	waiting_for_job: 'Waiting for a job',
	waiting_for_owner: 'Waiting for you',
	stalled: 'Stalled',
	done: 'Done',
	idle: 'Idle',
};

export function status(s: RookSession): string {
	if (s.archived) {
		return 'Archived';
	}
	if (s.facts) {
		return STATE_LABELS[s.facts.state];
	}
	if (s.running) {
		return 'Running';
	}
	if (s.failed) {
		return 'Failed';
	}
	if (s.interrupted) {
		return 'Interrupted';
	}
	return 'Idle';
}

export function stateOf(s: RookSession): RookState {
	return s.facts?.state ?? (s.running ? 'working' : 'idle');
}

// What needs the owner first.
const URGENCY: Record<RookState, number> = {
	waiting_for_owner: 0,
	stalled: 1,
	working: 2,
	waiting_for_job: 3,
	done: 4,
	idle: 4,
};

/** A time span as the list shows it. */
export function duration(ms: number): string {
	const minutes = Math.floor(ms / 60_000);
	if (minutes < 1) {
		return '<1 min';
	}
	const hours = Math.floor(minutes / 60);
	return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
}

/** Time stalled, with the stall that lasts. */
export function stalledFor(facts: RookFacts, now: number): number {
	return facts.stalled_ms + (facts.stalled_since_ms === null ? 0 : Math.max(0, now - facts.stalled_since_ms));
}

export type Happening = RookEvent & { key: string; workspace: string; title: string };

/** The log: what happened in every listed session, newest first. */
export function happenings(machines: Machine[], limit = 100): Happening[] {
	const log = findSessions(machines, '', false).flatMap((target) =>
		(target.session.facts?.events ?? []).map((event, index) => ({
			at_ms: event.at_ms,
			kind: event.kind,
			text: event.text,
			key: `${targetKey(target)}:${index}:${event.at_ms}`,
			workspace: target.space.name,
			title: target.session.title || target.session.id,
		})),
	);
	return log.toSorted((a, b) => b.at_ms - a.at_ms).slice(0, limit);
}

/** The words of Canopy's chat, and the question it has open. */
export function chatLines(events: CoderEvent[]): { lines: ChatLine[]; question: OpenQuestion | null } {
	const lines: ChatLine[] = [];
	const open = new Map<string, unknown>();
	for (const event of events) {
		if (event.kind === 'user_message') {
			lines.push({ id: event.id, mine: true, text: event.text });
		} else if (event.kind === 'assistant_message_end' && event.text.trim()) {
			lines.push({ id: event.id, mine: false, text: event.text });
		} else if (event.kind === 'error') {
			lines.push({ id: `error:${lines.length}`, mine: false, text: event.message });
		} else if (event.kind === 'tool_call' && event.name === 'ask_user') {
			open.set(event.id, event.args);
		} else if (event.kind === 'tool_result') {
			open.delete(event.id);
		}
	}
	const newest = [...open].at(-1);
	return { lines, question: newest ? { callId: newest[0], args: newest[1] } : null };
}

export type ChatLine = { id: string; mine: boolean; text: string };
export type OpenQuestion = { callId: string; args: unknown };

export function findSessions(machines: Machine[], search: string, runningOnly: boolean): Target[] {
	const needle = search.toLowerCase().trim();
	const matches: Target[] = [];
	for (const { host, spaces } of machines) {
		for (const space of spaces) {
			for (const session of space.sessions) {
				if (runningOnly && (!session.running || space.error !== null)) {
					continue;
				}
				const label = [host ?? 'This PC', space.name, session.project, session.title, session.id, status(session)];
				if (label.join(' ').toLowerCase().includes(needle)) {
					matches.push({ host, space, session });
				}
			}
		}
	}
	return matches.toSorted(
		(a, b) =>
			URGENCY[stateOf(a.session)] - URGENCY[stateOf(b.session)] || b.session.updated_at_ms - a.session.updated_at_ms,
	);
}

/** Whether a list of this PC is missing and should be asked for again. No notice
 *  says when a workspace can answer again. */
export function needsRetry(machines: Machine[]): boolean {
	return machines.some(({ host, spaces, error }) => host === null && (!!error || spaces.some((s) => s.unanswered)));
}

/** Loads the hosts that changed, one load at a time. `load(null)` means all of them.
 *  A change that arrives while a load runs or is blocked is kept for the next one. */
export function hostReloader(load: (hosts: Set<string | null> | null) => Promise<void>, blocked: () => boolean) {
	const pending = new Set<string | null>();
	let everything = false;
	let loading = false;
	async function flush(): Promise<void> {
		if (loading) {
			return;
		}
		loading = true;
		try {
			while ((everything || pending.size > 0) && !blocked()) {
				const hosts = everything ? null : new Set(pending);
				everything = false;
				pending.clear();
				await load(hosts);
			}
		} finally {
			loading = false;
		}
	}
	return {
		flush,
		all() {
			everything = true;
			return flush();
		},
		changed(host: string | null) {
			pending.add(host);
			return flush();
		},
	};
}

export type SessionRequest = { query: string; running: boolean; message?: string };

/** "What needs me?", which shows the queue without asking a model. */
export function needsRequest(input: string): boolean {
	const text = input
		.trim()
		.replace(/^(?:hey )?(?:rook|canopy)\b[,.:!]* */i, '')
		.replace(/[.?!]+$/, '');
	return /^what needs (?:me|my attention)$/i.test(text);
}

/** Resolve these locally before anything reaches a model. Sending a follow-up
 *  still requires pressing Send on the selected session. */
export function sessionRequest(input: string): SessionRequest | null {
	const text = input
		.trim()
		.replace(/^(?:hey )?rook[, ]+ */i, '')
		.replace(/[.?!]+$/, '');
	if (
		/^(?:(?:show|list)(?: me)? (?:all |my )?(?:running )?sessions|which sessions are running|what['’]s running)$/i.test(
			text,
		)
	) {
		return { query: '', running: /running/i.test(text) };
	}
	const follow = /^tell (?:the )?session (.+?) to (.+)$/i.exec(text);
	if (follow?.[1] && follow[2]) {
		return { query: follow[1], message: follow[2], running: false };
	}
	const find = /^(?:find|show|check) (?:the )?session (.+)$/i.exec(text);
	if (find?.[1]) {
		return { query: find[1], running: false };
	}
	return null;
}
