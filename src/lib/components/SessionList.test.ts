// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import SessionList from './SessionList.svelte';

type Session = {
	id: string;
	title: string;
	updated_at_ms: number;
	archived?: boolean;
	orchestrator_session_id?: string;
};

const mocks = vi.hoisted(() => {
	const current = {
		visibleSessionId: 'b' as string | null,
		isSessionAwaitingInput: () => false,
		isSessionRunning: () => false,
		isSessionAttention: () => false,
	};
	return {
		coder: {
			activeFolderPath: '/project',
			signedIn: true,
			status: {},
			sessions: [] as unknown[],
			hubBucket: null,
			current,
			setSessionArchived: vi.fn(),
			moveOn: vi.fn(),
		},
	};
});
vi.mock('../coder.svelte', () => ({ coder: mocks.coder }));
vi.mock('../ipc', () => ({ ipc: {} }));
vi.mock('../logs.svelte', () => ({ frontendLog: vi.fn() }));
vi.mock('../state.svelte', () => ({ workspace: { gitBranch: {} } }));
vi.mock('../screen.svelte', () => ({ screen: { current: 'chat' } }));
vi.mock('../sessionDismissals.svelte', () => ({ sessionDismissals: { isDismissed: () => false } }));
vi.mock('../sessionActions', () => ({ sessionBranch: () => null, worktreeFolderForBranch: () => null }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));

let app: ReturnType<typeof mount>;
let target: HTMLElement;

function show(sessions: Session[]): void {
	mocks.coder.sessions = sessions;
	app = mount(SessionList, { target });
	flushSync();
}

const session = (id: string, more: Partial<Session> = {}): Session => ({ id, title: id, updated_at_ms: 0, ...more });

const titles = (): string[] =>
	[...target.querySelectorAll('.session-title-text')].map((title) => title.textContent ?? '');

function click(label: string, row = 0): void {
	const buttons = target.querySelectorAll<HTMLButtonElement>(`button[aria-label="${label}"]`);
	const button = buttons[row];
	if (button === undefined) {
		throw new Error(`no button "${label}" in row ${row}`);
	}
	button.click();
	flushSync();
}

beforeEach(() => {
	mocks.coder.current.visibleSessionId = 'b';
	mocks.coder.setSessionArchived.mockReset().mockResolvedValue(true);
	mocks.coder.moveOn.mockReset().mockResolvedValue(undefined);
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(async () => {
	await unmount(app);
	target.remove();
});

test('the archive shows archived sessions, workers of a listed manager included', () => {
	show([
		session('a'),
		session('b'),
		session('old', { archived: true }),
		session('worker', { archived: true, orchestrator_session_id: 'a' }),
	]);
	expect(titles()).toEqual(['a', 'b']);
	click('Archived sessions');
	expect(titles()).toEqual(['old', 'worker']);
	click('Archived. Back to sessions');
	expect(titles()).toEqual(['a', 'b']);
});

test('an empty archive says what it is for', () => {
	show([session('a')]);
	click('Archived sessions');
	expect(target.textContent).toContain('Nothing archived');
});

test('archiving the open session goes on to the next one', async () => {
	show([session('a'), session('b'), session('c')]);
	click('Archive session', 1);
	expect(mocks.coder.setSessionArchived).toHaveBeenCalledWith('b', true);
	await vi.waitFor(() => expect(mocks.coder.moveOn).toHaveBeenCalledWith('c'));
});

test('archiving another session leaves the open one alone', async () => {
	show([session('a'), session('b'), session('c')]);
	click('Archive session', 0);
	await tick();
	await tick();
	expect(mocks.coder.setSessionArchived).toHaveBeenCalledWith('a', true);
	expect(mocks.coder.moveOn).not.toHaveBeenCalled();
});

test('a session that could not be archived stays open', async () => {
	mocks.coder.setSessionArchived.mockResolvedValue(false);
	show([session('a'), session('b')]);
	click('Archive session', 1);
	await tick();
	await tick();
	expect(mocks.coder.moveOn).not.toHaveBeenCalled();
});
