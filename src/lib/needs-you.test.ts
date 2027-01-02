import { describe, expect, it } from 'vitest';
import type { CanopyCard } from '../../crates/moon-protocol/bindings/CanopyCard';
import type { RookNeedKind } from '../../crates/moon-protocol/bindings/RookNeedKind';
import type { RookSession } from '../../crates/moon-protocol/bindings/RookSession';
import {
	askable,
	cardKey,
	cardMark,
	hasNeeds,
	holdPlaces,
	kindLabel,
	needsYou,
	takesMessage,
	unexplained,
	unlisted,
	type Entry,
} from './needs-you';
import type { Machine } from './rook-assistant';

function session(id: string, kind: RookNeedKind | null, since = 0, archived = false): RookSession {
	return {
		id,
		title: id,
		project: 'app',
		digest: null,
		running: false,
		failed: false,
		interrupted: false,
		archived,
		updated_at_ms: 0,
		facts: {
			id,
			state: 'idle',
			need: kind && { kind, since_ms: since, why: '' },
			set_aside: false,
			goal: null,
			waiting_for: [],
			changed_at_ms: null,
			change: '',
			commits: [],
			pull_request: null,
			worked_ms: 0,
			stalled_ms: 0,
			stalled_since_ms: null,
			events: [],
		},
	};
}

function machine(sessions: RookSession[], host: string | null = null, error: string | null = null): Machine {
	return {
		host,
		spaces: [
			{ id: 'w', name: 'Work', error, unanswered: false, text: null, projects: ['app'], sessions, pull_requests: [] },
		],
	};
}

function card(id: string, since = 0): CanopyCard {
	return {
		workspace: 'w',
		workspace_name: 'Work',
		session: id,
		title: id,
		call_id: `call-${id}`,
		kind: 'command',
		questions: [],
		started_at_ms: since,
		pull_request: null,
	};
}

const titles = (entries: Entry[]) => entries.map((entry) => entry.title);

describe('needsYou', () => {
	it('puts cards first, then blocked goals, then stalls, each longest wait first', () => {
		const machines = [
			machine([
				session('stalled', 'stalled', 1),
				session('late', 'blocked', 9),
				session('early', 'blocked', 2),
				session('asks', 'question', 50),
				session('runs', 'permission', 40),
				session('quiet', null),
			]),
		];
		const entries = needsYou(machines, [card('asks', 50), card('runs', 40)]);
		expect(titles(entries)).toEqual(['runs', 'asks', 'early', 'late', 'stalled']);
		expect(entries.map(kindLabel)).toEqual(['Command', 'Command', 'Blocked goal', 'Blocked goal', 'Stalled']);
		expect(entries[0]).toMatchObject({ workspace: 'Work', project: 'app' });
	});

	it('breaks a tie by key', () => {
		const machines = [machine([session('b', 'blocked'), session('a', 'blocked')])];
		expect(titles(needsYou(machines, []))).toEqual(['a', 'b']);
	});

	it('leaves out archived sessions, closed workspaces and other PCs', () => {
		expect(needsYou([machine([session('a', 'blocked', 0, true)])], [])).toEqual([]);
		expect(needsYou([machine([session('a', 'blocked')], null, 'closed')], [])).toEqual([]);
		expect(needsYou([machine([session('a', 'blocked')], 'ez')], [])).toEqual([]);
	});

	it('shows a card of a session that is not listed', () => {
		const entries = needsYou([machine([])], [card('scratch')]);
		expect(entries).toMatchObject([{ type: 'card', workspace: 'Work', project: '', title: 'scratch' }]);
	});

	it('lists a session whose card never came, once the cards were loaded after it', () => {
		const machines = [machine([session('a', 'permission', 7)])];
		expect(needsYou(machines, [])).toEqual([]);
		const entries = needsYou(machines, [], machines);
		expect(entries.map(kindLabel)).toEqual(['Permission']);
		expect(entries[0]?.type === 'session' && takesMessage(entries[0])).toBe(false);
	});

	it('takes no answered or present card for one that never came', () => {
		const machines = [machine([session('a', 'question', 7)])];
		expect(needsYou(machines, [], machines, new Set([cardMark('w', 'a', 7)]))).toEqual([]);
		expect(needsYou(machines, [card('a', 8)], machines)).toHaveLength(1);
	});
});

describe('what was not checked', () => {
	it('names running workspaces that gave no list, not closed ones or other PCs', () => {
		const silent = machine([], null, 'timed out');
		silent.spaces[0]!.unanswered = true;
		const remote = machine([], 'ez', 'timed out');
		remote.spaces[0]!.unanswered = true;
		expect(unlisted([silent, remote])).toEqual(['Work']);
		expect(unlisted([machine([], null, 'closed')])).toEqual([]);
	});

	it('counts sessions that stand still without saying why', () => {
		const still = (state: 'waiting_for_owner' | 'stalled' | 'idle') => {
			const row = session(state, null);
			row.facts!.state = state;
			return row;
		};
		expect(unexplained([machine([still('waiting_for_owner'), still('stalled'), still('idle')])])).toBe(2);
		expect(unexplained([machine([session('a', 'blocked')])])).toBe(0);
		const archived = { ...still('stalled'), archived: true };
		const unread = { ...session('b', null), facts: null };
		expect(unexplained([machine([archived, unread])])).toBe(0);
		const setAside = still('stalled');
		setAside.facts!.set_aside = true;
		expect(unexplained([machine([setAside])])).toBe(0);
		expect(unexplained([machine([{ ...unread, running: true }])])).toBe(1);
	});

	it('knows a need that no entry shows yet', () => {
		expect(hasNeeds([machine([session('a', 'permission')])])).toBe(true);
		expect(hasNeeds([machine([session('a', null)])])).toBe(false);
	});
});

it('tells two cards with the same call id apart', () => {
	expect(cardKey(card('a', 1))).not.toBe(cardKey(card('a', 2)));
});

describe('holdPlaces', () => {
	it('keeps places, marks what left and adds what is new at the end', () => {
		const shown = needsYou([machine([session('a', 'blocked', 1), session('b', 'blocked', 2)])], []);
		const next = needsYou([machine([session('new', 'blocked', 0), session('b', 'stalled', 2)])], []);
		const held = holdPlaces(shown, next);
		expect(held.map((entry) => [entry.title, entry.gone])).toEqual([
			['a', true],
			['b', false],
			['new', false],
		]);
		expect(kindLabel(held[1]!)).toBe('Stalled');
	});
});

describe('pull requests', () => {
	const pull = (id: string, url: string, since_ms: number) => ({
		session: id,
		url,
		title: 'T',
		since_ms,
		problem: null,
	});
	const address = (number: number) => `https://forge.example/o/r/pulls/${number}`;

	it('come last, longest wait first, once each', () => {
		const machines = [machine([session('a', 'stalled', 99)])];
		const pulls = new Map([['w', [pull('late', address(2), 5), pull('a', address(1), 3), pull('b', address(1), 1)]]]);
		const entries = needsYou(machines, [], null, new Set(), pulls);
		expect(titles(entries)).toEqual(['a', 'a', 'late']);
		expect(entries.map(kindLabel)).toEqual(['Stalled', 'Pull request', 'Pull request']);
		expect(entries[1]).toMatchObject({ project: 'app', goal: '', space: 'w' });
	});

	it('give way to their Merge card, which stands with them', () => {
		const pulls = new Map([['w', [pull('a', address(1), 3), pull('b', address(2), 4)]]]);
		const merge = { ...card('review', 9), pull_request: address(1).toUpperCase() };
		const entries = needsYou([machine([])], [merge], null, new Set(), pulls);
		expect(titles(entries)).toEqual(['b', 'review']);
		expect(entries.map(kindLabel)).toEqual(['Pull request', 'Pull request']);
	});

	it('are asked of running workspaces of this PC only', () => {
		const silent = machine([], null, 'timed out');
		silent.spaces[0]!.unanswered = true;
		expect(askable([silent, machine([])])).toHaveLength(2);
		expect(askable([machine([], null, 'closed'), machine([], 'ez')])).toEqual([]);
	});
});
