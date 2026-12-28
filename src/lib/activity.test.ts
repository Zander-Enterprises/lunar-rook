import { describe, expect, it } from 'vitest';
import { describeActivity, runningTime, type ChatState } from './activity';
import type { CoderRow } from './coder.svelte';

type Row<Kind extends CoderRow['kind']> = Extract<CoderRow, { kind: Kind }>;

const user = (over: Partial<Row<'user'>> = {}): CoderRow => ({
	kind: 'user',
	id: 'u',
	text: 'go',
	images: [],
	queued: false,
	createdAt: 1000,
	fromCoordinator: false,
	...over,
});
const said = (text: string): CoderRow => ({
	kind: 'assistant',
	id: 'a',
	text,
	thinking: '',
	thinkingOpen: false,
	createdAt: 2000,
});
const tool = (name: string, args: object, over: Partial<Row<'tool'>> = {}): CoderRow => ({
	kind: 'tool',
	id: `t-${name}`,
	name,
	args,
	result: null,
	hasResult: false,
	isError: false,
	startedAt: 5000,
	durationMs: null,
	bgStatus: null,
	...over,
});

const chat = (over: Partial<ChatState> = {}): ChatState => ({
	rows: [],
	busy: false,
	awaitingInput: false,
	agents: [],
	sessions: [],
	commands: [],
	...over,
});

describe('describeActivity', () => {
	it('says nothing about an idle chat', () => {
		expect(describeActivity(chat({ rows: [user(), said('Done.')] }))).toBeNull();
	});

	it('tells thinking, writing and a running tool apart, timed from the question', () => {
		const at = (rows: CoderRow[]) => describeActivity(chat({ busy: true, rows }));
		expect(at([user()])).toMatchObject({ text: 'Thinking', since: 1000 });
		expect(at([user(), said('So')])).toMatchObject({ text: 'Writing' });
		expect(at([user(), said('So'), tool('bash', { cmd: 'ls -la\necho' })])).toMatchObject({
			text: 'Running a command',
			detail: 'ls -la',
		});
		// A finished tool is no longer what it does, and a queued message didn't start it.
		const after = [user(), tool('bash', { cmd: 'ls' }, { hasResult: true }), user({ queued: true, createdAt: 9000 })];
		expect(at(after)).toMatchObject({ text: 'Thinking', since: 1000 });
	});

	it('shows a sub-agent that works on after the answer, and its current step', () => {
		const agent = { toolCallId: 't-task', folder: 'source', rows: [user(), tool('read_file', { path: 'a.md' })] };
		const rows = [user(), tool('task', {}, { hasResult: true }), said('I started an audit.')];
		expect(describeActivity(chat({ rows, agents: [agent] }))).toEqual({
			text: 'Sub-agent working in source',
			detail: 'Reading: a.md',
			since: 5000,
			waiting: false,
		});
		expect(describeActivity(chat({ rows, agents: [agent, agent] }))?.text).toBe(
			'2 sub-agents working in the background',
		);
	});

	it('shows sessions the chat started, and when one of them asks', () => {
		const rows = [user(), tool('spawn_worker', {}, { hasResult: true }), said('Started.')];
		const session = (name: string, waiting = false) => ({ toolCallId: 't-spawn_worker', name, waiting });
		expect(describeActivity(chat({ rows, sessions: [session('models')] }))).toEqual({
			text: 'Session working',
			detail: 'models',
			since: 5000,
			waiting: false,
		});
		expect(describeActivity(chat({ rows, sessions: [session('models'), session('icons', true)] }))).toMatchObject({
			text: 'Session needs your answer',
			detail: 'icons',
			waiting: true,
		});
	});

	it('shows a command left running', () => {
		expect(describeActivity(chat({ commands: ['bun run dev'] }))).toMatchObject({
			text: 'Command running in the background',
			detail: 'bun run dev',
		});
	});

	it('says when it waits for the user, whatever else runs', () => {
		const waiting = describeActivity(chat({ busy: true, awaitingInput: true, rows: [user()] }));
		expect(waiting).toMatchObject({ text: 'Waiting for your answer', waiting: true });
	});
});

it('formats running time', () => {
	expect(runningTime(0, 8400)).toBe('8s');
	expect(runningTime(0, 125_000)).toBe('2m 05s');
	expect(runningTime(0, 3_840_000)).toBe('1h 04m');
	expect(runningTime(5000, 0)).toBe('0s');
});
