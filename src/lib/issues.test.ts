import { describe, expect, it } from 'vitest';
import {
	arrange,
	choices,
	isFiltered,
	keyOf,
	matches,
	NONE,
	NO_FILTERS,
	repoPageOf,
	startsChat,
	type IssueFilters,
	type IssueTrip,
} from './issues';
import type { IssueRow } from './protocol';

function issue(number: number, over: Partial<IssueRow> = {}): IssueRow {
	return {
		repo: 'team/app',
		number,
		title: 'The map keeps its zoom',
		url: '',
		column: 'backlog',
		chat: null,
		labels: [],
		milestone: null,
		assignees: [],
		commentCount: 0,
		updatedAt: '2026-12-31T00:00:00Z',
		waitsFor: [],
		...over,
	};
}

const only = (over: Partial<IssueFilters>): IssueFilters => ({ ...NO_FILTERS, ...over });
describe('issue filters', () => {
	it('finds an issue by words of its title in any order, or by its number', () => {
		expect(matches(issue(42), only({ text: 'ZOOM map' }))).toBe(true);
		expect(matches(issue(42), only({ text: '#42' }))).toBe(true);
		expect(matches(issue(42), only({ text: '4' }))).toBe(false);
		expect(matches(issue(42), only({ text: 'map photos' }))).toBe(false);
	});

	it('needs every chosen filter to match', () => {
		const row = issue(1, { labels: [{ name: 'bug', color: 'ff0000' }], milestone: '1.4' });
		expect(matches(row, only({ label: 'bug', milestone: '1.4', repo: 'team/app' }))).toBe(true);
		expect(matches(row, only({ label: 'bug', milestone: '1.5' }))).toBe(false);
		expect(matches(row, only({ repo: 'team/other' }))).toBe(false);
	});

	it('finds issues with no milestone', () => {
		expect(matches(issue(1), only({ milestone: NONE }))).toBe(true);
		expect(matches(issue(1, { milestone: '1.4' }), only({ milestone: NONE }))).toBe(false);
	});

	it('knows when a filter is on', () => {
		expect(isFiltered(NO_FILTERS)).toBe(false);
		expect(isFiltered(only({ text: '  ' }))).toBe(false);
		expect(isFiltered(only({ milestone: NONE }))).toBe(true);
	});

	it('offers each name once, with numbers in order', () => {
		const issues = ['1.10', '1.9', '1.9'].map((milestone, index) => issue(index, { milestone }));
		expect(
			choices({ repos: [], issues, starts: { isOn: false, limit: 2, rests: null } }, (row) => [row.milestone ?? '']),
		).toEqual(['1.9', '1.10']);
	});

	it('tells apart the same number in two repositories', () => {
		expect(keyOf(issue(1))).not.toBe(keyOf(issue(1, { repo: 'team/server' })));
	});
});

describe('a card on its way', () => {
	const todo = (number: number) => issue(number, { column: 'todo' });
	const board = [todo(1), todo(2), issue(3)];
	const after = (number: number, trip: IssueTrip) =>
		arrange(board, new Map([[`team/app#${number}`, trip]]))
			.filter((row) => row.column === trip.column)
			.map((row) => row.number);

	it('is already where it goes in Todo', () => {
		const to = (spot: IssueTrip['spot']) => after(3, { column: 'todo', spot });
		expect(to({ kind: 'before', key: 'team/app#2' })).toEqual([1, 3, 2]);
		expect(to({ kind: 'after', key: 'team/app#1' })).toEqual([1, 3, 2]);
		expect(to({ kind: 'first' })).toEqual([3, 1, 2]);
		expect(to({ kind: 'last' })).toEqual([1, 2, 3]);
		expect(to({ kind: 'before', key: 'gone' })).toEqual([1, 2, 3]);
	});

	it('comes first in another column, and leaves its own', () => {
		expect(after(1, { column: 'backlog', spot: { kind: 'last' } })).toEqual([1, 3]);
		expect(arrange(board, new Map()).map((row) => row.number)).toEqual([1, 2, 3]);
	});

	it('starts a chat in Working, unless one waits for the owner', () => {
		const starts = (['backlog', 'todo', 'working', 'needs_you', 'done'] as const).map((column) =>
			startsChat(issue(1, { column }), 'working'),
		);
		expect(starts).toEqual([true, true, false, false, true]);
		expect(startsChat(issue(1), 'todo')).toBe(false);
	});
});

it('finds the page of a repository, also in a sub-folder', () => {
	expect(repoPageOf('https://x.org/git/team/app/issues/7')).toBe('https://x.org/git/team/app');
	expect(repoPageOf('')).toBeNull();
});
