// The Issues board: its columns and filters.

import type { IssueColumn, IssueList, IssueRow } from './protocol';

/** In board order. `empty` says what would be in a column with no cards. */
export const COLUMNS: readonly { id: IssueColumn; title: string; empty: string }[] = [
	{ id: 'backlog', title: 'Backlog', empty: 'Issues nobody has picked yet.' },
	{ id: 'todo', title: 'Todo', empty: 'No issue is chosen to work on next.' },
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
export function keyOf(issue: IssueRow): string {
	return `${issue.repo}#${issue.number}`;
}
