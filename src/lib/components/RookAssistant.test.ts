// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { RookWorkspace } from '../../../crates/moon-protocol/bindings/RookWorkspace';
import RookAssistant from './RookAssistant.svelte';

const mocks = vi.hoisted(() => ({ run: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));
vi.mock('../ipc', () => ({
	ipc: { assistant: { run: mocks.run, watch: () => Promise.resolve(1), unwatch: () => Promise.resolve() } },
}));
vi.mock('../coder.svelte', () => ({ coder: { view: 'list', draft: '' } }));
vi.mock('../dictation.svelte', () => ({ dictation: { phaseFor: () => 'idle' }, mergeWords: vi.fn() }));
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

let app: ReturnType<typeof mount>;

async function wait(ms = 0) {
	await vi.advanceTimersByTimeAsync(ms);
	flushSync();
}

beforeEach(() => {
	vi.useFakeTimers();
	mocks.run.mockReset();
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
