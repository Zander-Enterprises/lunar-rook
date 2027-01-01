import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./ipc', () => ({ ipc: { issues: {} } }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));

import { IssueBoard } from './issueBoard.svelte';
import type { IssueColumn, IssueList, IssueMove, IssueRow } from './protocol';

function row(number: number, column: IssueColumn): IssueRow {
	return {
		repo: 'x.org/team/app',
		number,
		title: `Issue ${number}`,
		url: '',
		column,
		chat: null,
		labels: [],
		milestone: null,
		assignees: [],
		commentCount: 0,
		updatedAt: '2026-12-31T10:00:00Z',
		waitsFor: [],
	};
}

const repos = [{ id: 'x.org/team/app', name: 'team/app', folderPath: '/app', error: null }];
const listing = (...issues: IssueRow[]): IssueList => ({
	repos,
	issues,
	starts: { isOn: false, limit: 2, rests: null },
});
const moved = (...issues: IssueRow[]): IssueMove => ({ kind: 'moved', list: listing(...issues) });
const key = (number: number) => `x.org/team/app#${number}`;

const api = {
	list: vi.fn<(whole: boolean) => Promise<IssueList>>(),
	move: vi.fn<(request: object) => Promise<IssueMove>>(),
	start: vi.fn<(request: object) => Promise<IssueMove>>(),
	starts: vi.fn<(isOn: boolean, limit: number) => Promise<IssueList>>(),
};
const ask = vi.fn<(repo: string, labels: string[]) => Promise<boolean>>();

let board: IssueBoard;
const at = (column: IssueColumn) =>
	board.issues.filter((issue) => issue.column === column).map((issue) => issue.number);

/** An answer that comes when the test says so. */
function later<T>() {
	let give!: (value: T) => void;
	const promise = new Promise<T>((resolve) => (give = resolve));
	return { promise, give };
}

beforeEach(async () => {
	vi.resetAllMocks();
	board = new IssueBoard(api, ask);
	api.list.mockResolvedValue(listing(row(1, 'todo'), row(2, 'todo'), row(3, 'backlog')));
	await board.refresh();
});

describe('moving a card', () => {
	it('shows at once, and once only', async () => {
		const answer = later<IssueMove>();
		api.move.mockReturnValue(answer.promise);
		const move = board.move(key(3), 'todo', { kind: 'before', key: key(2) });
		expect(at('todo')).toEqual([1, 3, 2]);
		await board.move(key(3), 'done');
		expect(api.move).toHaveBeenCalledTimes(1);
		answer.give(moved(row(1, 'todo'), row(3, 'todo'), row(2, 'todo')));
		await move;
		expect([at('todo'), board.trips.size]).toEqual([[1, 3, 2], 0]);
	});

	it('is not undone by an answer that was asked for before', async () => {
		const old = later<IssueList>();
		api.list.mockReturnValue(old.promise);
		const reading = board.refresh();
		api.move.mockResolvedValue(moved(row(3, 'done')));
		await board.move(key(3), 'done');
		old.give(listing(row(3, 'backlog')));
		await reading;
		expect(at('done')).toEqual([3]);
	});

	it('goes back at once with the reason when the server refuses', async () => {
		api.move.mockRejectedValue({ kind: 'internal', message: 'it has open dependencies' });
		api.list.mockReturnValue(later<IssueList>().promise);
		await board.move(key(3), 'done');
		expect(at('backlog')).toEqual([3]);
		expect(board.problems.get(key(3))).toContain('open dependencies');
		expect(api.list).toHaveBeenLastCalledWith(true);
		api.move.mockResolvedValue(moved(row(3, 'done')));
		await board.move(key(3), 'done');
		expect(board.problems.size).toBe(0);
	});
});

describe('starting a chat', () => {
	it('puts the card in Working, or says why not', async () => {
		api.start.mockResolvedValueOnce(moved(row(1, 'working')));
		await board.start(key(1));
		expect(at('working')).toEqual([1]);
		api.start.mockRejectedValueOnce(new Error('not signed in'));
		api.list.mockResolvedValue(listing(row(1, 'todo')));
		await board.refresh();
		await board.start(key(1));
		expect(board.problems.get(key(1))).toContain('not signed in');
		expect(at('todo')).toEqual([1]);
	});
});

describe('labels a repository lacks', () => {
	beforeEach(() => {
		api.move.mockResolvedValue({ kind: 'needs_labels', labels: ['status/todo'] });
	});

	it('are made after the owner agrees', async () => {
		ask.mockResolvedValue(true);
		api.move.mockResolvedValueOnce({ kind: 'needs_labels', labels: ['status/todo'] });
		api.move.mockResolvedValueOnce(moved(row(3, 'todo')));
		await board.move(key(3), 'todo');
		expect(ask).toHaveBeenCalledWith('team/app', ['status/todo']);
		expect(api.move).toHaveBeenLastCalledWith(expect.objectContaining({ createLabels: true }));
		expect(at('todo')).toEqual([3]);
	});

	it('change nothing when the owner declines', async () => {
		ask.mockResolvedValue(false);
		await board.move(key(3), 'todo');
		expect(api.move).toHaveBeenCalledTimes(1);
		expect([at('backlog'), at('todo'), board.problems.size]).toEqual([[3], [1, 2], 0]);
	});

	it('are a problem when they are still not there', async () => {
		ask.mockResolvedValue(true);
		await board.move(key(3), 'todo');
		expect(board.problems.get(key(3))).toContain('still lacks status/todo');
	});
});

describe('reading', () => {
	it('keeps the board when a read fails', async () => {
		api.list.mockRejectedValueOnce(new Error('offline'));
		await board.refresh();
		expect(board.loadError).toContain('offline');
		expect(board.issues).toHaveLength(3);
		await board.refresh();
		expect(board.loadError).toBe('');
	});

	it('does not pile up, but the owner can always ask', async () => {
		const slow = later<IssueList>();
		api.list.mockReturnValue(slow.promise);
		void board.refresh();
		void board.refresh();
		expect(api.list).toHaveBeenCalledTimes(2);
		void board.refresh(true);
		expect(api.list).toHaveBeenCalledTimes(3);
	});

	it('goes on only while the board is on screen', () => {
		const listeners = new Map<string, () => void>();
		const page = {
			hidden: false,
			addEventListener: (name: string, listener: () => void) => listeners.set(name, listener),
			removeEventListener: (name: string) => listeners.delete(name),
		};
		vi.stubGlobal('document', page);
		vi.stubGlobal('window', globalThis);
		vi.useFakeTimers();
		api.list.mockClear();
		api.list.mockImplementation(async () => listing());
		const detach = board.attach();
		expect(api.list).toHaveBeenCalledTimes(1);
		page.hidden = true;
		listeners.get('visibilitychange')?.();
		vi.advanceTimersByTime(20_000);
		expect(api.list).toHaveBeenCalledTimes(1);
		detach();
		page.hidden = false;
		vi.advanceTimersByTime(20_000);
		expect([api.list.mock.calls.length, listeners.size]).toEqual([1, 0]);
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});
});

it('switches starting by itself on', async () => {
	api.starts.mockResolvedValue({ ...listing(), starts: { isOn: true, limit: 3, rests: null } });
	await board.setStarts(true, 3);
	expect(board.list?.starts).toMatchObject({ isOn: true, limit: 3 });
});
