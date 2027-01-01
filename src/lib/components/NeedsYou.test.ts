// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
import type { CanopyRequest } from '../../../crates/moon-protocol/bindings/CanopyRequest';
import type { RookNeedKind } from '../../../crates/moon-protocol/bindings/RookNeedKind';
import type { RookSession } from '../../../crates/moon-protocol/bindings/RookSession';
import type { Machine } from '../rook-assistant';
import NeedsYou from './NeedsYou.svelte';

const mocks = vi.hoisted(() => ({
	permissions: vi.fn(),
	run: vi.fn(),
	flash: vi.fn(),
	notices: [] as (() => void)[],
}));
vi.mock('../ipc', () => ({ ipc: { assistant: { permissions: mocks.permissions, run: mocks.run } } }));
vi.mock('../state.svelte', () => ({ workspace: { flash: mocks.flash } }));
vi.mock('../coder.svelte', () => ({ isPermissionCard: () => false }));
vi.mock('./toolBodyHelpers', () => ({ fmtJson: String }));
vi.mock('../transport', () => ({
	subscribe: (event: string, handler: () => void) => {
		if (event === 'rook-sessions-changed') {
			mocks.notices.push(handler);
		}
		return Promise.resolve(() => {});
	},
}));

function session(id: string, kind: RookNeedKind | null, since = 0): RookSession {
	return {
		id,
		title: id,
		project: 'app',
		digest: null,
		running: false,
		failed: false,
		interrupted: false,
		archived: false,
		updated_at_ms: 0,
		facts: {
			id,
			state: kind === 'stalled' ? 'stalled' : 'waiting_for_owner',
			need: kind && { kind, since_ms: since, why: `${id} needs a key` },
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

function machines(alpha: RookSession[], beta: RookSession[] = []): Machine[] {
	const space = (id: string, sessions: RookSession[]) => ({
		id,
		name: id,
		error: null,
		unanswered: false,
		text: null,
		projects: ['app'],
		sessions,
	});
	return [{ host: null, spaces: [space('alpha', alpha), space('beta', beta)] }];
}

const asks = session('asks', 'question', 500);
const quiet = session('asks', null);
quiet.facts!.state = 'idle';
const card: CanopyCard = {
	workspace: 'beta',
	workspace_name: 'beta',
	session: 'asks',
	title: 'asks',
	call_id: 'call-1',
	kind: 'question',
	questions: [{ id: 'q', question: 'Which?', options: [{ id: 'yes', label: 'Yes' }], allow_multiple: false }],
	started_at_ms: 500,
};

/** What the workspaces answer: the open cards, and what a decision does. */
function answer(open: () => CanopyCard[], decide: () => Promise<unknown> = async () => {}, unanswered: string[] = []) {
	mocks.permissions.mockImplementation((request: CanopyRequest) =>
		request.kind === 'list' ? Promise.resolve({ cards: open(), unanswered }) : decide(),
	);
}

let app: ReturnType<typeof mount>;
let target: HTMLElement;

async function wait(ms = 0) {
	await vi.advanceTimersByTimeAsync(ms);
	flushSync();
}

async function show(listing: Machine[]) {
	app = mount(NeedsYou, { target, props: { machines: listing } });
	flushSync();
	await wait();
}

async function notice() {
	mocks.notices.at(-1)!();
	await wait();
}

const titles = () => [...target.querySelectorAll('.where')].map((where) => where.textContent?.split(' / ').at(-1));
const option = () => target.querySelector<HTMLButtonElement>('.ask-option')!;
const heading = () => target.querySelector('h2')!.textContent;
const options = () => [...target.querySelectorAll<HTMLButtonElement>('.ask-option')];
function pointerClick(button: HTMLElement, at = performance.now()) {
	const click = new MouseEvent('click', { bubbles: true, detail: 1 });
	Object.defineProperty(click, 'timeStamp', { value: at });
	button.dispatchEvent(click);
}
const keyboardClick = (button: HTMLElement) =>
	button.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 0 }));
function type(box: HTMLTextAreaElement, text: string) {
	box.value = text;
	box.dispatchEvent(new Event('input', { bubbles: true }));
}
const press = (box: HTMLElement, key: string) =>
	box.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
const decisions = () => mocks.permissions.mock.calls.filter(([request]) => request.kind === 'decide');

beforeEach(() => {
	vi.useFakeTimers();
	mocks.permissions.mockReset();
	mocks.run.mockReset().mockResolvedValue([]);
	mocks.flash.mockReset();
	mocks.notices.length = 0;
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(async () => {
	await unmount(app);
	target.remove();
	vi.useRealTimers();
});

test('lists both workspaces with cards first, then blocked goals, then stalls', async () => {
	answer(() => [card]);
	await show(machines([session('stuck', 'stalled', 1), session('blocked', 'blocked', 2)], [asks]));
	expect(titles()).toEqual(['asks', 'blocked', 'stuck']);
	expect(heading()).toBe('Needs you · 3');
});

test('an answered card leaves the list', async () => {
	let open = [card];
	answer(
		() => open,
		async () => (open = []),
	);
	await show(machines([], [asks]));
	await wait(600);
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(1);
	expect(titles()).toEqual([]);
});

test('a click just after entries changed does nothing', async () => {
	answer(() => [card]);
	await show(machines([], [asks]));
	await wait(500);
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(0);
	await wait(100);
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(1);
});

test('an entry being typed in keeps its place and text', async () => {
	let open: CanopyCard[] = [];
	answer(() => open);
	await show(machines([session('blocked', 'blocked', 2)], [quiet]));
	const box = target.querySelector('textarea')!;
	box.focus();
	box.value = 'use the test key';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	open = [card];
	await notice();
	expect(titles()).toEqual(['blocked', 'asks']);
	expect(target.querySelector('textarea')).toBe(box);
	expect(box.value).toBe('use the test key');
});

test('a message is sent once, and a failed one keeps its text', async () => {
	answer(() => []);
	mocks.run.mockRejectedValue(new Error('closed'));
	await show(machines([session('blocked', 'blocked', 2)]));
	const box = target.querySelector('textarea')!;
	box.value = 'go on';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
	await wait();
	expect(mocks.run).toHaveBeenCalledExactlyOnceWith(null, {
		kind: 'send',
		workspace: 'alpha',
		id: 'blocked',
		text: 'go on',
	});
	expect(mocks.flash).toHaveBeenCalledWith(expect.stringContaining('closed'));
	expect(box.value).toBe('go on');
});

test('a refused answer says why', async () => {
	answer(
		() => [card],
		() => Promise.reject(new Error('no longer pending')),
	);
	await show(machines([], [asks]));
	await wait(600);
	pointerClick(option());
	await wait();
	expect(mocks.flash).toHaveBeenCalledWith(expect.stringContaining('no longer pending'));
	expect(titles()).toEqual(['asks']);
});

test('a load that began before an answer does not bring the card back', async () => {
	let open = [card];
	answer(
		() => open,
		async () => (open = []),
	);
	await show(machines([], [asks]));
	await wait(600);
	let finish: (reply: unknown) => void = () => {};
	mocks.permissions.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
	await notice();
	pointerClick(option());
	await wait();
	expect(titles()).toEqual([]);
	finish({ cards: [card], unanswered: [] });
	await wait();
	expect(titles()).toEqual([]);
});

test('a failed card load still shows a blocked session', async () => {
	mocks.permissions.mockRejectedValue(new Error('socket'));
	await show(machines([session('blocked', 'blocked', 2)]));
	expect(target.querySelector('[role="alert"]')?.textContent).toContain('socket');
	expect(titles()).toEqual(['blocked']);
});

test('says when nothing needs the owner', async () => {
	answer(() => []);
	await show(machines([]));
	expect(heading()).toBe('Nothing needs you.');
});

test('lets the order go shortly after the focus left the entry', async () => {
	let open: CanopyCard[] = [];
	answer(() => open);
	await show(machines([session('blocked', 'blocked', 2)], [quiet]));
	const box = target.querySelector('textarea')!;
	box.focus();
	open = [card];
	await notice();
	box.blur();
	await wait(299);
	expect(titles()).toEqual(['blocked', 'asks']);
	await wait(1);
	expect(titles()).toEqual(['asks', 'blocked']);
});

test('a card that left while being typed in keeps the text and takes no answer', async () => {
	let open = [card];
	answer(() => open);
	await show(machines([], [asks]));
	const box = target.querySelector('textarea')!;
	box.focus();
	box.value = 'the second one';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	open = [];
	await notice();
	expect(target.textContent).toContain('No longer listed');
	expect(box.value).toBe('the second one');
	box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
	await wait();
	expect(decisions()).toHaveLength(0);
	expect(mocks.flash).toHaveBeenCalledWith('That request is no longer listed.');
});

test('the focus goes to the heading when its entry leaves', async () => {
	let open = [card];
	answer(() => open);
	await show(machines([], [asks]));
	option().focus();
	open = [];
	await notice();
	expect(document.activeElement).toBe(target.querySelector('h2'));
});

test('a card that never came is answered in the session’s chat', async () => {
	answer(() => []);
	await show(machines([session('hidden', 'permission', 3)]));
	expect(target.textContent).toContain('Answer it in the session’s own chat.');
	expect(target.querySelector('li button, li textarea')).toBeNull();
});

test('says when the sessions could not be listed', async () => {
	answer(() => [card]);
	await show([{ host: null, spaces: [], error: 'no reply' }]);
	expect(target.querySelector('[role="alert"]')?.textContent).toContain('no reply');
	expect(titles()).toEqual(['asks']);
	expect(heading()).toBe('Needs you · 1');
});

test('a sent message clears its box, and Shift+Enter sends nothing', async () => {
	answer(() => []);
	await show(machines([session('blocked', 'blocked', 2)]));
	const box = target.querySelector('textarea')!;
	box.value = 'go on';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', shiftKey: true, bubbles: true }));
	await wait();
	expect(mocks.run).not.toHaveBeenCalled();
	box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
	await wait();
	expect(mocks.run).toHaveBeenCalledOnce();
	expect(box.value).toBe('');
});

test('a second card is answered while the first answer is on its way', async () => {
	let open = [card, { ...card, call_id: 'call-2', started_at_ms: 600 }];
	const finish: (() => void)[] = [];
	answer(
		() => open,
		() => new Promise((resolve) => finish.push(() => resolve({}))),
	);
	await show(machines([], [asks]));
	await wait(600);
	const [first, second] = options();
	pointerClick(first!);
	pointerClick(second!);
	await wait();
	expect(decisions().map(([request]) => request.call_id)).toEqual(['call-1', 'call-2']);
	open = [];
	finish.forEach((done) => done());
	await wait();
	expect(titles()).toEqual([]);
});

const later: CanopyCard = { ...card, call_id: 'call-2', started_at_ms: 600 };

test('a double click answers one card, not the one that moved up', async () => {
	let open = [card, later];
	answer(
		() => open,
		async () => (open = [later]),
	);
	await show(machines([], [asks]));
	await wait(600);
	pointerClick(option());
	await wait();
	expect(options()).toHaveLength(1);
	pointerClick(option());
	await wait(500);
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(1);
	await wait(100);
	pointerClick(option());
	await wait();
	expect(decisions().map(([request]) => request.call_id)).toEqual(['call-1', 'call-2']);
});

test('a click made before the entries moved does nothing, however late it is handled', async () => {
	answer(() => [card]);
	await show(machines([], [asks]));
	const before = performance.now();
	await wait(2000);
	pointerClick(option(), before);
	await wait();
	expect(decisions()).toHaveLength(0);
});

test('a keyboard click counts at once', async () => {
	answer(() => [card]);
	await show(machines([], [asks]));
	keyboardClick(option());
	await wait();
	expect(decisions()).toHaveLength(1);
});

test('a notice above the list that comes or goes holds clicks back', async () => {
	let unanswered: string[] = [];
	mocks.permissions.mockImplementation((request: CanopyRequest) =>
		Promise.resolve(request.kind === 'list' ? { cards: [card], unanswered } : {}),
	);
	await show(machines([], [asks]));
	await wait(600);
	unanswered = ['alpha'];
	await notice();
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(0);
});

test('a failed typed answer keeps its words and can be sent again', async () => {
	let works = false;
	answer(
		() => [card],
		() => (works ? Promise.resolve() : Promise.reject(new Error('no reply'))),
	);
	await show(machines([], [asks]));
	const box = target.querySelector('textarea')!;
	type(box, 'a long answer');
	press(box, 'Enter');
	await wait();
	expect(mocks.flash).toHaveBeenCalledWith(expect.stringContaining('no reply'));
	expect(target.querySelector('textarea')).toBe(box);
	expect(box.value).toBe('a long answer');
	expect(box.disabled).toBe(false);
	works = true;
	press(box, 'Enter');
	await wait();
	expect(decisions()).toHaveLength(2);
});

test('a refused choice can be made again', async () => {
	answer(
		() => [card],
		() => Promise.reject(new Error('no reply')),
	);
	await show(machines([], [asks]));
	await wait(600);
	pointerClick(option());
	await wait();
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(2);
});

test('a new question with a used call id is a new entry', async () => {
	let open = [card];
	answer(() => open);
	await show(machines([], [asks]));
	type(target.querySelector('textarea')!, 'for the first');
	target.querySelector('textarea')!.blur();
	await wait(600);
	open = [{ ...card, started_at_ms: 900 }];
	await notice();
	await wait(600);
	expect([...target.querySelectorAll('textarea')].at(-1)!.value).toBe('');
});

test('a message is not sent twice while the first is on its way', async () => {
	answer(() => []);
	mocks.run.mockReturnValue(new Promise(() => {}));
	await show(machines([session('blocked', 'blocked', 2)]));
	const box = target.querySelector('textarea')!;
	type(box, 'go on');
	press(box, 'Enter');
	press(box, 'Enter');
	await wait();
	expect(mocks.run).toHaveBeenCalledOnce();
});

test('names a workspace that gave no answer, and asks it again', async () => {
	answer(() => [], undefined, ['beta']);
	await show(machines([]));
	expect(heading()).toBe('Needs you');
	expect(target.querySelector('[role="alert"]')?.textContent).toContain('No answer from beta');
	answer(() => []);
	await wait(5000);
	expect(heading()).toBe('Nothing needs you.');
	expect(target.querySelector('[role="alert"]')).toBeNull();
});

test('a workspace whose sessions could not be listed is named too', async () => {
	answer(() => []);
	const listing = machines([]);
	listing[0]!.spaces[1]!.unanswered = true;
	await show(listing);
	expect(heading()).toBe('Needs you');
	expect(target.textContent).toContain('No answer from beta');
});

test('does not say that nothing waits when a session gives no reason', async () => {
	answer(() => []);
	await show(machines([session('older', null)]));
	expect(heading()).toBe('Needs you');
	expect(target.textContent).toContain('without saying why');
});

test('an entry that moves keeps the focus', async () => {
	let open: CanopyCard[] = [];
	answer(() => open);
	await show(machines([session('one', 'blocked', 1), session('two', 'blocked', 2)], [asks]));
	target.querySelectorAll('textarea')[1]!.focus();
	open = [card];
	await notice();
	option().focus();
	await wait(300);
	expect(titles()).toEqual(['asks', 'one', 'two']);
	expect(document.activeElement).toBe(option());
});

test('a click time of another clock neither opens nor shuts the guard', async () => {
	answer(() => [card]);
	await show(machines([], [asks]));
	pointerClick(option(), performance.now() + 1_000_000);
	await wait();
	expect(decisions()).toHaveLength(0);
	await wait(600);
	pointerClick(option(), performance.now() - 1_000_000);
	await wait();
	expect(decisions()).toHaveLength(1);
});

test('a card whose answer failed while another was typed in can still be answered', async () => {
	const fail: (() => void)[] = [];
	answer(
		() => [card],
		() => new Promise((_resolve, reject) => fail.push(() => reject(new Error('no reply')))),
	);
	await show(machines([session('blocked', 'blocked', 2)], [asks]));
	await wait(600);
	pointerClick(option());
	[...target.querySelectorAll('textarea')].at(-1)!.focus();
	fail[0]!();
	await wait(600);
	expect(option().disabled).toBe(false);
	pointerClick(option());
	await wait();
	expect(decisions()).toHaveLength(2);
});
