// The Issues board: its columns, filters and order.

import type { IssueColumn, IssueList, IssueRow, IssueSpot } from './protocol';

/** In board order. `empty` says what would be in a column with no cards. */
export const COLUMNS: readonly { id: IssueColumn; title: string; empty: string }[] = [
	{ id: 'backlog', title: 'Backlog', empty: 'Issues nobody has picked yet.' },
	{ id: 'todo', title: 'Todo', empty: 'Drag the issues to work on next here, the most important first.' },
	{ id: 'working', title: 'Working', empty: 'No chat is working on an issue.' },
	{ id: 'needs_you', title: 'Needs you', empty: 'Nothing waits for you.' },
	{ id: 'done', title: 'Done', empty: 'Nothing was closed in the last 30 days.' },
];

/** A filter's value for an issue that has no milestone. No name can be this,
 * since names hold no line break. */
export const NONE = '\n';

/** An empty string leaves that filter off. */
export type IssueFilters = { text: string; repo: string; label: string; milestone: string };

export const NO_FILTERS: Readonly<IssueFilters> = { text: '', repo: '', label: '', milestone: '' };

export function isFiltered(filters: IssueFilters): boolean {
	return Object.values(filters).some((value) => value.trim() !== '' || value === NONE);
}

/** Every word must be in the title, or be the number, as `142` or `#142`. */
function matchesText(issue: IssueRow, text: string): boolean {
	const title = issue.title.toLowerCase();
	const words = text.toLowerCase().split(/\s+/).filter(Boolean);
	return words.every((word) => title.includes(word) || word.replace(/^#/, '') === String(issue.number));
}

function matchesMilestone(issue: IssueRow, wanted: string): boolean {
	return wanted === '' || issue.milestone === (wanted === NONE ? null : wanted);
}

export function matches(issue: IssueRow, filters: IssueFilters): boolean {
	return (
		(filters.repo === '' || issue.repo === filters.repo) &&
		(filters.label === '' || issue.labels.some((label) => label.name === filters.label)) &&
		matchesMilestone(issue, filters.milestone) &&
		matchesText(issue, filters.text)
	);
}

/** The names to choose from, each once, in reading order. */
export function choices(list: IssueList, namesOf: (issue: IssueRow) => readonly string[]): string[] {
	const names = [...new Set(list.issues.flatMap(namesOf))];
	return names.toSorted((first, second) => first.localeCompare(second, undefined, { numeric: true }));
}

/** Numbers repeat between repositories. */
export function keyOf(issue: Pick<IssueRow, 'repo' | 'number'>): string {
	return `${issue.repo}#${issue.number}`;
}

/** A card's way to another column, while it is being saved. */
export type IssueTrip = { column: IssueColumn; spot: IssueSpot };

/** The cards in board order, with those being moved already where they go. */
export function arrange(issues: readonly IssueRow[], trips: ReadonlyMap<string, IssueTrip>): IssueRow[] {
	const arranged = issues.filter((issue) => !trips.has(keyOf(issue)));
	for (const issue of issues) {
		const trip = trips.get(keyOf(issue));
		if (trip !== undefined) {
			arranged.splice(placeOf(arranged, trip), 0, { ...issue, column: trip.column });
		}
	}
	return arranged;
}

/** Only Todo has an order of its own. Elsewhere the last changed is first. */
function placeOf(issues: readonly IssueRow[], { column, spot }: IssueTrip): number {
	if (column !== 'todo' || spot.kind === 'first') {
		return 0;
	}
	if (spot.kind === 'last') {
		return issues.length;
	}
	const index = issues.findIndex((issue) => keyOf(issue) === spot.key);
	if (index === -1) {
		return issues.length;
	}
	return spot.kind === 'before' ? index : index + 1;
}

/** Whether putting a card in Working starts a chat on it. One that waits for
 * the owner is at work already. */
export function startsChat(issue: IssueRow, column: IssueColumn): boolean {
	return column === 'working' && issue.column !== 'working' && issue.column !== 'needs_you';
}

/** The page of an issue's repository, for the `#12` in its text. */
export function repoPageOf(url: string): string | null {
	return /^(https:\/\/.+)\/issues\/\d+$/.exec(url)?.[1] ?? null;
}
