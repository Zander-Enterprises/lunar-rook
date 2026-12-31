import { describe, expect, it } from 'vitest';
import {
	callLabel,
	sessionRequest,
	findSessions,
	hostReloader,
	status,
	targetKey,
	type Machine,
} from './rook-assistant';

function machine(host: string | null, running: boolean): Machine {
	return {
		host,
		spaces: [
			{
				id: 'main',
				name: 'Main',
				error: null,
				text: null,
				projects: ['Lunar'],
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
