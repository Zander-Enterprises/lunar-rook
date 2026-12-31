import type { RookCall } from '../../crates/moon-protocol/bindings/RookCall';
import type { RookSession } from '../../crates/moon-protocol/bindings/RookSession';
import type { RookWorkspace } from '../../crates/moon-protocol/bindings/RookWorkspace';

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

export function status(s: RookSession): string {
	if (s.running) {
		return 'Running';
	}
	if (s.archived) {
		return 'Archived';
	}
	if (s.failed) {
		return 'Failed';
	}
	if (s.interrupted) {
		return 'Interrupted';
	}
	return 'Idle';
}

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
			Number(b.session.running) - Number(a.session.running) || b.session.updated_at_ms - a.session.updated_at_ms,
	);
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
