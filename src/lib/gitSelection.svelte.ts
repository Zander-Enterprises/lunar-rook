import { diffLines } from 'diff';
import type { GitPick } from '../../crates/moon-protocol/bindings/GitPick';

export type Line = { id: number; kind: '+' | '-' | ' '; text: string; old: number | null; next: number | null };

/** The lines of a change with their hunks, `null` if comparing takes too long. */
export function reviewLines(base: string | null, working: string | null) {
	const rows: Line[] = [];
	let old = 1,
		next = 1;
	const changes = diffLines(base ?? '', working ?? '', { timeout: 150 });
	if (!changes) {
		return null;
	}
	for (const change of changes) {
		for (const text of change.value.match(/[^\n]*\n|[^\n]+$/g) ?? []) {
			rows.push({
				id: rows.length,
				kind: change.added ? '+' : change.removed ? '-' : ' ',
				text,
				old: change.added ? null : old++,
				next: change.removed ? null : next++,
			});
		}
	}
	const spans: { start: number; end: number }[] = [];
	for (const line of rows) {
		if (line.kind === ' ') {
			continue;
		}
		const last = spans.at(-1);
		const start = Math.max(0, line.id - 3);
		if (last && last.end >= start) {
			last.end = line.id + 4;
		} else {
			spans.push({ start, end: line.id + 4 });
		}
	}
	return { base, working, rows, hunks: spans.map(({ start, end }) => rows.slice(start, end)) };
}

/** The rows with each added line right after the removed one it replaces. A
 *  diff lists all removed lines of a change first, so picking some of them
 *  would otherwise move lines past each other. */
function inOrder(rows: readonly Line[]): Line[] {
	const ordered: Line[] = [];
	let removed: Line[] = [];
	let added: Line[] = [];
	const closeChange = () => {
		for (let at = 0; at < Math.max(removed.length, added.length); at += 1) {
			ordered.push(...removed.slice(at, at + 1), ...added.slice(at, at + 1));
		}
		removed = [];
		added = [];
	};
	for (const row of rows) {
		if (row.kind === ' ') {
			closeChange();
			ordered.push(row);
		} else {
			(row.kind === '-' ? removed : added).push(row);
		}
	}
	closeChange();
	return ordered;
}
export type Review = NonNullable<ReturnType<typeof reviewLines>>;
type PartialPick = { review: Review; ids: Set<number> };
/** Which files and lines go into the next commit of a project. */
export class GitSelection {
	lastCommit = $state.raw<{ branch: string; sha: string; message: string } | null>(null);
	// No override means include the entire file. A null override excludes it.
	private overrides = $state.raw(new Map<string, PartialPick | null>());
	get(path: string) {
		return this.overrides.get(path);
	}
	set(paths: string[], include: boolean) {
		const next = new Map(this.overrides);
		for (const path of paths) {
			if (include) {
				next.delete(path);
			} else {
				next.set(path, null);
			}
		}
		this.overrides = next;
	}
	/** After a commit of `picks`. What was left out stays left out, also the
	 *  rest of a file of which only some lines went in: a commit or an amend
	 *  right after must not take it along. */
	committed(picks: readonly GitPick[]) {
		const next = new Map(this.overrides);
		for (const { path, partial } of picks) {
			if (partial === null) {
				next.delete(path);
			} else {
				next.set(path, null);
			}
		}
		this.overrides = next;
	}
	change(path: string, review: Review, lines: Line[], include: boolean) {
		const prev = this.get(path);
		const all = review.rows.filter((l) => l.kind !== ' ');
		const ids = new Set(prev?.ids ?? (prev === null ? [] : all.map((l) => l.id)));
		for (const line of lines) {
			if (line.kind === ' ') {
				continue;
			}
			if (include) {
				ids.add(line.id);
			} else {
				ids.delete(line.id);
			}
		}
		if (ids.size === 0 || ids.size === all.length) {
			this.set([path], ids.size > 0);
			return;
		}
		this.overrides = new Map(this.overrides).set(path, { review, ids });
	}
	picks(paths: string[]): GitPick[] {
		const picks: GitPick[] = [];
		for (const path of paths) {
			const choice = this.get(path);
			if (choice === null) {
				continue;
			}
			if (!choice) {
				picks.push({ path, partial: null });
				continue;
			}
			const {
				review: { base, working, rows },
				ids,
			} = choice;
			const kept = inOrder(rows).filter((line) => line.kind === ' ' || (line.kind === '+') === ids.has(line.id));
			// Retaining a former last line before an insertion needs a separator.
			const eol = (working ?? base ?? '').includes('\r\n') ? '\r\n' : '\n';
			const selected = kept
				.map((l, i) => (i < kept.length - 1 && !l.text.endsWith('\n') ? l.text + eol : l.text))
				.join('');
			picks.push({ path, partial: { base, working, selected } });
		}
		return picks;
	}
}
