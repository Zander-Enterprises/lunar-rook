import { describe, expect, it } from 'vitest';
import { choices, isFiltered, keyOf, matches, NONE, NO_FILTERS, type IssueFilters } from './issues';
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
		expect(choices({ repos: [], issues }, (row) => [row.milestone ?? ''])).toEqual(['1.9', '1.10']);
	});

	it('tells apart the same number in two repositories', () => {
		expect(keyOf(issue(1))).not.toBe(keyOf(issue(1, { repo: 'team/server' })));
	});
});
