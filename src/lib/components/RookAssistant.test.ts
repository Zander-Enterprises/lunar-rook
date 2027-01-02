// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { RookSession } from '../../../crates/moon-protocol/bindings/RookSession';
import type { RookWorkspace } from '../../../crates/moon-protocol/bindings/RookWorkspace';
import RookAssistant from './RookAssistant.svelte';

const mocks = vi.hoisted(() => ({ run: vi.fn(), start: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));
vi.mock('../ipc', () => ({
	ipc: { assistant: { run: mocks.run, watch: () => Promise.resolve(1), unwatch: () => Promise.resolve() } },
}));
vi.mock('../coder.svelte', () => ({ coder: { view: 'list', draft: '' } }));
vi.mock('../dictation.svelte', () => ({ dictation: { phaseFor: () => 'idle', start: mocks.start } }));
vi.mock('../state.svelte', () => ({ workspace: { flash: vi.fn() } }));
vi.mock('../transport', () => ({ subscribe: () => Promise.resolve(() => {}) }));

const space = (unanswered: boolean): RookWorkspace => ({
	id: 'w',
	name: 'Work',
	error: unanswered ? 'Workspace timed out' : null,
	unanswered,
	sessions: [],
	text: null,
	projects: ['app'],
	pull_requests: [],
});

const session = (id: string): RookSession => ({
	id,
	title: `Session ${id}`,
	project: 'app',
	digest: null,
	running: false,
	failed: false,
	interrupted: false,
	archived: false,
	updated_at_ms: 0,
	facts: null,
});

let app: ReturnType<typeof mount>;

async function wait(ms = 0) {
	await vi.advanceTimersByTimeAsync(ms);
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	mocks.run.mockReset();
	mocks.start.mockReset();
});

afterEach(() => {
	vi.useRealTimers();
});

test('a missing list is asked for again until it comes, and not after the page closed', async () => {
	mocks.run.mockResolvedValue([space(true)]);
	app = mount(RookAssistant, { target: document.body, props: { page: true } });
	await wait();
	const first = mocks.run.mock.calls.length;
	await wait(5000);
	expect(mocks.run.mock.calls.length).toBe(first + 1);
	mocks.run.mockResolvedValue([space(false)]);
	await wait(5000);
	expect(mocks.run.mock.calls.length).toBe(first + 2);
	await wait(20_000);
	expect(mocks.run.mock.calls.length).toBe(first + 2);

	mocks.run.mockResolvedValue([space(true)]);
	await unmount(app);
	await wait(20_000);
	expect(mocks.run.mock.calls.length).toBe(first + 2);
});

test('dictation writes into the box of the session that was opened last', async () => {
	mocks.run.mockResolvedValue([{ ...space(false), sessions: [session('one'), session('two')] }]);
	app = mount(RookAssistant, { target: document.body, props: { page: true } });
	await wait();
	const rows = () => [...document.body.querySelectorAll<HTMLButtonElement>('button.pick')];
	rows()[0]?.click();
	await wait();
	rows()[1]?.click();
	await wait();
	const boxes = document.body.querySelectorAll('textarea');
	expect(boxes).toHaveLength(1);
	const box = document.body.querySelector('textarea');
	if (!box) {
		throw new Error('no follow-up box');
	}
	box.value = 'hello';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	box.setSelectionRange(2, 2);
	flushSync();
	document.body.querySelector<HTMLButtonElement>('button[aria-label="Dictate locally"]')?.click();
	expect(mocks.start).toHaveBeenCalledOnce();
	expect(mocks.start.mock.calls[0]?.[0].field.caret()).toBe(2);
	await unmount(app);
});
