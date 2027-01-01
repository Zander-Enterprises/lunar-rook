// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { sessionListing } from './session-listing.svelte';

const mocks = vi.hoisted(() => ({
	run: vi.fn(),
	watch: vi.fn(),
	unwatch: vi.fn(),
	catalog: vi.fn(),
	flash: vi.fn(),
	off: vi.fn(),
	notices: [] as ((host: string | null) => void)[],
}));
vi.mock('./ipc', () => ({
	ipc: {
		assistant: { run: mocks.run, watch: mocks.watch, unwatch: mocks.unwatch },
		workspaces: { catalog: mocks.catalog },
	},
}));
vi.mock('./state.svelte', () => ({ workspace: { flash: mocks.flash } }));
vi.mock('./transport', () => ({
	subscribe: (_event: string, handler: (host: string | null) => void) => {
		mocks.notices.push(handler);
		return Promise.resolve(mocks.off);
	},
}));

const settle = () => vi.advanceTimersByTimeAsync(0);
const hosts = () => mocks.run.mock.calls.map(([host]) => host);

beforeEach(() => {
	vi.useFakeTimers();
	mocks.run.mockReset().mockResolvedValue([]);
	mocks.watch.mockReset().mockResolvedValue(7);
	mocks.unwatch.mockReset().mockResolvedValue(undefined);
	mocks.catalog.mockReset().mockResolvedValue([{ remote: { host: 'server' } }, { remote: null }]);
	mocks.flash.mockReset();
	mocks.off.mockReset();
	mocks.notices.length = 0;
});

afterEach(() => {
	vi.useRealTimers();
});

test('lists this PC and the machines of the catalog', async () => {
	const listing = sessionListing({ isLocalOnly: () => false });
	const stop = listing.watch();
	await listing.reload();
	await settle();
	expect(hosts()).toEqual([null, 'server']);
	expect(listing.machines.map((machine) => machine.host)).toEqual([null, 'server']);
	expect(mocks.watch).toHaveBeenCalledExactlyOnceWith(false);
	mocks.notices[0]!('server');
	await settle();
	expect(hosts()).toEqual([null, 'server', 'server']);
	stop();
});

test('a local list reads no catalog and ignores notices of other machines', async () => {
	const listing = sessionListing({ isLocalOnly: () => true });
	const stop = listing.watch();
	await listing.reload();
	await settle();
	mocks.notices[0]!('server');
	await settle();
	expect(hosts()).toEqual([null]);
	expect(mocks.catalog).not.toHaveBeenCalled();
	expect(mocks.watch).toHaveBeenCalledExactlyOnceWith(true);
	mocks.notices[0]!(null);
	await settle();
	expect(hosts()).toEqual([null, null]);
	stop();
});

test('a failing watch is told and leaves no subscription', async () => {
	mocks.watch.mockRejectedValue(new Error('no watch'));
	const stop = sessionListing({ isLocalOnly: () => true }).watch();
	await settle();
	expect(mocks.flash).toHaveBeenCalledWith(expect.stringContaining('no watch'));
	expect(mocks.off).toHaveBeenCalledOnce();
	stop();
	await settle();
	expect(mocks.unwatch).not.toHaveBeenCalled();
});

test('a newer list watches after the one it replaces, and keeps its watch', async () => {
	let started: (view: number) => void = () => {};
	mocks.watch.mockReturnValueOnce(new Promise((resolve) => (started = resolve))).mockResolvedValueOnce(2);
	const stopQueue = sessionListing({ isLocalOnly: () => true }).watch();
	await settle();
	stopQueue();
	const stopView = sessionListing({ isLocalOnly: () => false }).watch();
	await settle();
	expect(mocks.watch.mock.calls).toEqual([[true]]);
	started(1);
	await settle();
	expect(mocks.watch.mock.calls).toEqual([[true], [false]]);
	expect(mocks.unwatch.mock.calls).toEqual([[1]]);
	stopView();
	await settle();
	expect(mocks.unwatch.mock.calls).toEqual([[1], [2]]);
});

test('a list closed before its turn starts no watch', async () => {
	let started: (view: number) => void = () => {};
	mocks.watch.mockReturnValueOnce(new Promise((resolve) => (started = resolve)));
	const stopFirst = sessionListing({ isLocalOnly: () => true }).watch();
	await settle();
	sessionListing({ isLocalOnly: () => false }).watch()();
	started(1);
	await settle();
	expect(mocks.watch.mock.calls).toEqual([[true]]);
	expect(mocks.unwatch).not.toHaveBeenCalled();
	expect(mocks.off).toHaveBeenCalledOnce();
	stopFirst();
	await settle();
	expect(mocks.unwatch.mock.calls).toEqual([[1]]);
});

test('a list closed before its watch came still ends it', async () => {
	let started: (view: number) => void = () => {};
	mocks.watch.mockReturnValue(new Promise((resolve) => (started = resolve)));
	const stop = sessionListing({ isLocalOnly: () => true }).watch();
	await settle();
	stop();
	expect(mocks.unwatch).not.toHaveBeenCalled();
	started(9);
	await settle();
	expect(mocks.off).toHaveBeenCalledOnce();
	expect(mocks.unwatch).toHaveBeenCalledExactlyOnceWith(9);
});
