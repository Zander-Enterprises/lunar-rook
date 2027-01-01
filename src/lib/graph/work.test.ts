import { expect, test } from 'vitest';
import type { SessionWork } from '../../../crates/moon-protocol/bindings/SessionWork';
import { marksOf, namesOf, oneAtATime } from './work';

const work = (session: string, changed: string[], extra: Partial<SessionWork> = {}): SessionWork => ({
	session,
	title: session,
	status: 'idle',
	goal: null,
	branch: null,
	changed,
	affects: [],
	not_in_graph: 0,
	same_files_as: [],
	uses_changes_of: [],
	...extra,
});

const one = work('one', ['a', 'b'], { affects: ['page'], same_files_as: [{ session: 'two', files: ['b'] }] });
const two = work('two', ['b', 'c'], { affects: ['menu'], same_files_as: [{ session: 'one', files: ['b'] }] });
const map = { has_graph: true, sessions: [one, two], more_sessions: 0 };

test('all work is marked until a session is chosen, then only its own and what that affects', () => {
	const all = marksOf(map, null);
	expect([...all.changed]).toEqual(['a', 'b', 'c']);
	expect([...all.shared]).toEqual(['b']);
	expect(all.affected.size).toBe(0);
	const chosen = marksOf(map, one);
	expect([...chosen.changed]).toEqual(['a', 'b']);
	expect([...chosen.affected]).toEqual(['page']);
	expect(marksOf(null, null).changed.size).toBe(0);
});

test('a long list of files is named in part', () => {
	expect(namesOf(['src/a.ts', 'b.ts'])).toBe('a.ts, b.ts');
	expect(namesOf(['a', 'b', 'c', 'd', 'e'])).toBe('a, b, c and 2 more');
});

test('calls while one runs become one more', async () => {
	const ends: (() => void)[] = [];
	const load = oneAtATime(() => new Promise((resolve) => ends.push(resolve)));
	const first = load();
	void load();
	void load();
	expect(ends).toHaveLength(1);
	ends[0]?.();
	await Promise.resolve();
	await Promise.resolve();
	expect(ends).toHaveLength(2);
	ends[1]?.();
	await first;
	expect(ends).toHaveLength(2);
});
