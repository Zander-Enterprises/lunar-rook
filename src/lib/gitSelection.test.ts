import { describe, expect, it } from 'vitest';
import { GitSelection, reviewLines } from './gitSelection.svelte';

describe('Git checklist', () => {
	it('keeps unchecked deletions, excludes unchecked additions and preserves line endings', () => {
		const r = reviewLines('old\r\nend', 'new\r\nend\r\nextra')!;
		const selection = new GitSelection();
		selection.set(['file', 'unrelated'], false);
		selection.change(
			'file',
			r,
			r.rows.filter((l) => l.text === 'new\r\n'),
			true,
		);
		expect(selection.picks(['file', 'unrelated'])[0]?.partial?.selected).toBe('old\r\nnew\r\nend');
		selection.change('file', r, r.rows, true);
		expect(selection.picks(['file', 'unrelated'])).toEqual([{ path: 'file', partial: null }]);
	});
	it('keeps every line in its place when only some of a change are picked', () => {
		const r = reviewLines('a\nb\nc\n', 'A\nB\nC\nD\n')!;
		const picked = (...texts: string[]) => {
			const selection = new GitSelection();
			selection.set(['file'], false);
			const lines = r.rows.filter((line) => texts.includes(line.text.trim()));
			selection.change('file', r, lines, true);
			return selection.picks(['file'])[0]?.partial?.selected;
		};
		expect(picked('a', 'A')).toBe('A\nb\nc\n');
		expect(picked('b', 'B')).toBe('a\nB\nc\n');
		expect(picked('c', 'C')).toBe('a\nb\nC\n');
		expect(picked('D')).toBe('a\nb\nc\nD\n');
		expect(picked('b')).toBe('a\nc\n');
	});
	it('leaves out after a commit what was left out before it', () => {
		const r = reviewLines('a\nb\n', 'A\nB\n')!;
		const selection = new GitSelection();
		selection.set(['secrets'], false);
		selection.change('some', r, [r.rows[0]!, r.rows[2]!], false);
		const picks = selection.picks(['secrets', 'some', 'whole']);
		expect(picks.map((pick) => pick.path)).toEqual(['some', 'whole']);
		selection.committed(picks);
		expect(selection.picks(['secrets', 'some', 'whole']).map((pick) => pick.path)).toEqual(['whole']);
	});
	it('separates distant changes and keeps context out of the selection', () => {
		const middle = 'same\n'.repeat(10);
		const r = reviewLines('one\n' + middle + 'two', '1\n' + middle + '2')!;
		expect(r.hunks).toHaveLength(2);
		const selection = new GitSelection();
		selection.change('file', r, r.hunks[1]!, false);
		expect(selection.picks(['file'])[0]?.partial?.selected).toBe('1\n' + middle + 'two');
	});
	it('handles new and deleted files', () => {
		for (const r of [reviewLines(null, 'abc\nxyz'), reviewLines('xyz\nabc', null)]) {
			const selection = new GitSelection();
			selection.change('file', r!, [r!.rows[1]!], false);
			expect(selection.picks(['file'])[0]?.partial?.selected).toBe(r!.base ? 'abc' : 'abc\n');
		}
	});
});
