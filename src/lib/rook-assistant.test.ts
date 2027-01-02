import { describe, expect, it } from 'vitest';
import {
	callLabel,
	chatLines,
	duration,
	happenings,
	stalledFor,
	needsRetry,
	sessionRequest,
	needsRequest,
	findSessions,
	hostReloader,
	status,
	targetKey,
	type Machine,
} from './rook-assistant';
import type { RookFacts } from '../../crates/moon-protocol/bindings/RookFacts';

function machine(host: string | null, running: boolean): Machine {
	return {
		host,
		spaces: [
			{
				id: 'main',
				name: 'Main',
				error: null,
				unanswered: false,
				text: null,
				projects: ['Lunar'],
				pull_requests: [],
				sessions: [
					{
						id: 'same-id',
						title: 'Review changes',
						project: 'Lunar',
						running,
						failed: false,
						archived: false,
						interrupted: false,
						updated_at_ms: running ? 12 : 42,
						digest: null,
						facts: null,
					},
				],
			},
		],
	};
}

describe('Canopy', () => {
	it('keeps identical session IDs on different machines separate', () => {
		const results = findSessions([machine(null, false), machine('zan@ez-se-01', true)], '', false);
		expect(results.map((row) => row.host)).toEqual(['zan@ez-se-01', null]);
		expect(new Set(results.map(targetKey)).size).toBe(2);
	});
	it('filters by host, project, status and activity', () => {
		const machines = [machine(null, false), machine('zan@ez-se-01', true)];
		expect(findSessions(machines, 'EZ-SE', false)).toHaveLength(1);
		expect(findSessions(machines, 'lunar', true)).toHaveLength(1);
		expect(findSessions(machines, 'idle', true)).toHaveLength(0);
		expect(findSessions(machines, 'this pc', false).map((row) => status(row.session))).toEqual(['Idle']);
	});
	it('a closed workspace cannot report a running turn', () => {
		const offline = machine(null, true);
		offline.spaces[0]!.error = 'offline';
		expect(findSessions([offline], '', true)).toEqual([]);
	});
});

function facts(state: RookFacts['state'], events: RookFacts['events'] = []): RookFacts {
	return {
		id: 'x',
		state,
		need: null,
		set_aside: false,
		goal: null,
		waiting_for: [],
		changed_at_ms: null,
		change: '',
		commits: [],
		pull_request: null,
		worked_ms: 0,
		stalled_ms: 60_000,
		stalled_since_ms: state === 'stalled' ? 1_000 : null,
		events,
	};
}

function listed(...states: RookFacts['state'][]): Machine[] {
	const base = machine(null, false);
	const session = base.spaces[0]!.sessions[0]!;
	base.spaces[0]!.sessions = states.map((state, index) =>
		Object.assign({}, session, {
			id: state,
			updated_at_ms: index,
			facts: facts(state, [{ at_ms: index, kind: 'commit', text: state }]),
		}),
	);
	return [base];
}

describe('the Sessions page', () => {
	it('puts what needs the owner first', () => {
		const rows = findSessions(listed('idle', 'working', 'stalled', 'waiting_for_owner', 'waiting_for_job'), '', false);
		expect(rows.map((row) => row.session.id)).toEqual([
			'waiting_for_owner',
			'stalled',
			'working',
			'waiting_for_job',
			'idle',
		]);
	});
	it('labels the state the workspace reported', () => {
		const rows = findSessions(listed('waiting_for_job', 'done'), '', false);
		expect(rows.map((row) => status(row.session))).toEqual(['Waiting for a job', 'Done']);
	});
	it('counts a stall that lasts', () => {
		expect(stalledFor(facts('stalled'), 121_000)).toBe(180_000);
		expect(stalledFor(facts('done'), 121_000)).toBe(60_000);
		expect([duration(20), duration(7_500_000)]).toEqual(['<1 min', '2 h 5 min']);
	});
	it('logs what happened in every session, newest first', () => {
		const log = happenings(listed('done', 'working'), 5);
		expect(log.map((line) => line.text)).toEqual(['working', 'done']);
		expect(log[0]?.workspace).toBe('Main');
		expect(happenings(listed('done', 'working'), 1)).toHaveLength(1);
	});
	it('reads the words and the open question of the chat', () => {
		const { lines, question } = chatLines([
			{ kind: 'user_message', id: 'u', text: 'hello' },
			{ kind: 'tool_call', id: 'a', name: 'ask_user', args: 1 },
			{ kind: 'tool_result', id: 'a', result: null, is_error: false },
			{ kind: 'tool_call', id: 'b', name: 'ask_user', args: 2 },
		]);
		expect(lines).toEqual([{ id: 'u', mine: true, text: 'hello' }]);
		expect(question).toEqual({ callId: 'b', args: 2 });
	});
});

describe('typed and dictated session commands', () => {
	it('recognizes a focused set of commands and leaves chat prompts alone', () => {
		expect(sessionRequest('Hey Rook, show me running sessions.')).toEqual({ query: '', running: true });
		expect(sessionRequest('Hey Canopy, show me running sessions.')).toBeNull();
		expect(sessionRequest('Rook, show me running sessions.')).toEqual({ query: '', running: true });
		expect(sessionRequest('Tell session Terra to rerun tests.')).toEqual({
			query: 'Terra',
			message: 'rerun tests',
			running: false,
		});
		expect(sessionRequest('Check session release')).toEqual({ query: 'release', running: false });
		expect(sessionRequest('Tell Jim to call me')).toBeNull();
		expect(sessionRequest('Show me how to build sessions')).toBeNull();
	});

	it('recognizes only the question of what needs the owner', () => {
		for (const words of [
			'What needs me?',
			'what needs my attention',
			'  Hey Rook, what needs me?  ',
			'Rook what needs me',
			'Hey Canopy, what needs my attention?',
			'Canopy: what needs me!',
		]) {
			expect(needsRequest(words), words).toBe(true);
		}
		for (const words of [
			'What needs me to restart?',
			'Tell me what needs me',
			'What needs doing?',
			'Rookie, what needs me?',
			'Hey, what needs me?',
			'',
		]) {
			expect(needsRequest(words), words).toBe(false);
		}
	});

	it('names a collapsed call by tool, count and target', () => {
		expect(callLabel({ id: '1', name: 'read_file', target: 'src/a.rs', count: 3, failed: false })).toBe(
			'read_file ×3 src/a.rs',
		);
		expect(callLabel({ id: '2', name: 'bash', target: '', count: 1, failed: true })).toBe('bash (failed)');
	});
});

describe('hostReloader', () => {
	function recorder(blocked = () => false) {
		const loads: (Set<string | null> | null)[] = [];
		const finish: (() => void)[] = [];
		const reloader = hostReloader(
			(hosts) =>
				new Promise<void>((resolve) => {
					loads.push(hosts);
					finish.push(resolve);
				}),
			blocked,
		);
		return { loads, finish, reloader };
	}

	it('keeps changes that arrive during a load and runs them once', async () => {
		const { loads, finish, reloader } = recorder();
		const first = reloader.all();
		void reloader.changed(null);
		void reloader.changed('server');
		void reloader.changed(null);
		expect(loads).toEqual([null]);
		finish[0]?.();
		await Promise.resolve();
		expect(loads).toEqual([null, new Set([null, 'server'])]);
		finish[1]?.();
		await first;
		expect(loads).toHaveLength(2);
	});

	it('holds changes while blocked and loads them when flushed', async () => {
		let blocked = true;
		const { loads, finish, reloader } = recorder(() => blocked);
		await reloader.changed('server');
		expect(loads).toEqual([]);
		blocked = false;
		const flushed = reloader.flush();
		expect(loads).toEqual([new Set(['server'])]);
		finish[0]?.();
		await flushed;
	});
});

it('asks again for a list of this PC that is missing, not for a closed workspace or another PC', () => {
	const silent = (host: string | null) => {
		const found = machine(host, false);
		found.spaces[0]!.unanswered = true;
		return found;
	};
	expect(needsRetry([machine(null, false)])).toBe(false);
	expect(needsRetry([silent('ez')])).toBe(false);
	expect(needsRetry([silent(null)])).toBe(true);
	expect(needsRetry([{ host: null, spaces: [], error: 'no reply' }])).toBe(true);
	const closed = machine(null, false);
	closed.spaces[0]!.error = 'closed';
	expect(needsRetry([closed])).toBe(false);
});
