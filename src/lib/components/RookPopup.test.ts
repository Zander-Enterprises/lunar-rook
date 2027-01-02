// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
import type { CanopyRequest } from '../../../crates/moon-protocol/bindings/CanopyRequest';
import type { RookWorkspace } from '../../../crates/moon-protocol/bindings/RookWorkspace';
import RookPopup from './RookPopup.svelte';

const mocks = vi.hoisted(() => ({
	permissions: vi.fn(),
	run: vi.fn(),
	watch: vi.fn(),
	unwatch: vi.fn(),
	send: vi.fn(),
	handlers: new Map<string, Set<(payload: unknown) => void>>(),
	coder: { draft: '' },
}));
vi.mock('../ipc', () => ({
	ipc: {
		assistant: {
			permissions: mocks.permissions,
			run: mocks.run,
			watch: mocks.watch,
			unwatch: mocks.unwatch,
			visible: () => Promise.resolve(),
			resize: () => Promise.resolve(),
			model: () => Promise.resolve({ providers: [] }),
		},
		assistantModel: { get: () => Promise.resolve(null) },
		coder: { listSessions: () => Promise.resolve([]) },
		workspaces: { catalog: () => Promise.resolve([]) },
	},
}));
vi.mock('../coder.svelte', () => ({
	coder: Object.assign(mocks.coder, {
		rows: [],
		busy: false,
		send: mocks.send,
		wireRuntime: () => Promise.resolve(),
		refreshStatus: () => Promise.resolve(),
		newSession: () => Promise.resolve(),
	}),
	isPermissionCard: () => false,
}));
vi.mock('../workspace-id', () => ({ resolveAppInfo: () => Promise.resolve() }));
vi.mock('../state.svelte', () => ({ workspace: { flash: vi.fn(), toast: '' } }));
vi.mock('../dictation.svelte', () => ({
	dictation: { phase: 'idle', phaseFor: () => 'idle', stopListening: vi.fn() },
	mergeWords: vi.fn(),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn() }));
vi.mock('./toolBodyHelpers', () => ({ fmtJson: String }));
vi.mock('../transport', () => ({
	subscribe: (event: string, handler: (payload: unknown) => void) => {
		const handlers = mocks.handlers.get(event) ?? new Set();
		mocks.handlers.set(event, handlers.add(handler));
		return Promise.resolve(() => handlers.delete(handler));
	},
}));

// A goal that was already blocked when Canopy opened.
const blocked: RookWorkspace = {
	id: 'alpha',
	name: 'alpha',
	error: null,
	unanswered: false,
	text: null,
	projects: ['app'],
	pull_requests: [],
	sessions: [
		{
			id: 'blocked',
			title: 'blocked',
			project: 'app',
			digest: null,
			running: false,
			failed: false,
			interrupted: false,
			archived: false,
			updated_at_ms: 0,
			facts: {
				id: 'blocked',
				state: 'waiting_for_owner',
				need: { kind: 'blocked', since_ms: 1, why: 'needs a key' },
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
		},
	],
};
const card: CanopyCard = {
	workspace: 'alpha',
	workspace_name: 'alpha',
	session: 'other',
	title: 'other',
	call_id: 'call-1',
	kind: 'question',
	questions: [{ id: 'q', question: 'Which?', options: [{ id: 'yes', label: 'Yes' }], allow_multiple: false }],
	started_at_ms: 500,
	pull_request: null,
};

/** A ResizeObserver that reports only what a test says. */
class FakeResizeObserver {
	static all: FakeResizeObserver[] = [];
	node: Element | null = null;
	constructor(readonly report: () => void) {
		FakeResizeObserver.all.push(this);
	}
	observe(node: Element) {
		this.node = node;
	}
	disconnect() {
		this.node = null;
	}
}

async function resize(node: Element, height: number) {
	node.getBoundingClientRect = () => new DOMRect(0, 0, 0, height);
	for (const observer of FakeResizeObserver.all.filter((each) => each.node === node)) {
		observer.report();
	}
	await wait();
}

let cards: CanopyCard[] = [];
let app: ReturnType<typeof mount>;
let target: HTMLElement;

async function wait(ms = 0) {
	await vi.advanceTimersByTimeAsync(ms);
	flushSync();
}

async function open() {
	app = mount(RookPopup, { target });
	flushSync();
	await wait();
	await wait();
}

function emit(event: string, payload: unknown) {
	for (const handler of mocks.handlers.get(event) ?? []) {
		handler(payload);
	}
}

const composer = () => target.querySelector<HTMLTextAreaElement>('[aria-label="Message Rook"]')!;
function write(words: string) {
	composer().value = words;
	composer().dispatchEvent(new Event('input', { bubbles: true }));
}
async function ask(words: string) {
	composer().focus();
	write(words);
	composer().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
	await wait();
}
const queue = () => target.querySelector('[aria-label="Needs you"]');
const onScreen = () => queue()?.querySelector('li:not([hidden]) .where')?.textContent;
// The queue's own looks at pull requests are tested with it.
const actions = () =>
	mocks.run.mock.calls.map(([, action]) => action.kind).filter((kind: string) => kind !== 'pull_requests');

beforeEach(() => {
	vi.useFakeTimers();
	vi.stubGlobal('ResizeObserver', FakeResizeObserver);
	FakeResizeObserver.all = [];
	localStorage.clear();
	cards = [];
	mocks.coder.draft = '';
	mocks.handlers.clear();
	mocks.send.mockReset();
	mocks.watch.mockReset().mockResolvedValue(1);
	mocks.unwatch.mockReset().mockResolvedValue(undefined);
	mocks.run.mockReset().mockResolvedValue([blocked]);
	mocks.permissions.mockReset().mockImplementation((request: CanopyRequest) => {
		if (request.kind === 'decide') {
			cards = [];
		}
		return Promise.resolve({ cards, unanswered: [] });
	});
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(async () => {
	await unmount(app);
	target.remove();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

test('shows a goal that got stuck while Canopy was closed', async () => {
	await open();
	expect(onScreen()).toContain('blocked');
	expect(actions()).toEqual(['list']);
});

test('“What needs me?” shows the first entry and sends nothing to a model', async () => {
	cards = [card];
	await open();
	queue()!.querySelector<HTMLButtonElement>('[aria-label="Next request"]')!.click();
	await wait();
	expect(onScreen()).toContain('blocked');
	await ask('Hey Canopy, what needs me?');
	expect(onScreen()).toContain('other');
	expect(mocks.coder.draft).toBe('');
	expect(mocks.send).not.toHaveBeenCalled();
	expect(actions()).toEqual(['list']);
});

test('“What needs me?” says that nothing waits', async () => {
	mocks.run.mockResolvedValue([{ ...blocked, sessions: [] }]);
	await open();
	expect(queue()).toBeNull();
	await ask('what needs my attention');
	expect(queue()?.querySelector('h2')?.textContent).toBe('Nothing needs you.');
	expect(mocks.send).not.toHaveBeenCalled();
});

test('an answer leaves Canopy’s draft and reaches no model', async () => {
	cards = [card];
	await open();
	write('half a thought');
	await wait(600);
	queue()!.querySelector<HTMLButtonElement>('li:not([hidden]) .ask-option')!.click();
	await wait();
	expect(mocks.permissions.mock.calls.filter(([request]) => request.kind === 'decide')).toHaveLength(1);
	expect(mocks.coder.draft).toBe('half a thought');
	expect(composer().value).toBe('half a thought');
	expect(mocks.send).not.toHaveBeenCalled();
	expect(actions()).toEqual(['list']);
});

test('loads again on a change notice, and nothing while hidden', async () => {
	await open();
	emit('rook-sessions-changed', null);
	await wait();
	expect(actions()).toEqual(['list', 'list']);
	emit('rook-assistant-toggle', false);
	await wait();
	expect(queue()).toBeNull();
	expect(mocks.unwatch).toHaveBeenCalledWith(1);
	const listed = mocks.run.mock.calls.length;
	const checked = mocks.permissions.mock.calls.length;
	emit('rook-sessions-changed', null);
	await wait(20_000);
	expect(mocks.run.mock.calls.length).toBe(listed);
	expect(mocks.permissions.mock.calls.length).toBe(checked);
});

const shownOption = () => queue()!.querySelector<HTMLButtonElement>('li:not([hidden]) .ask-option')!;
const decisions = () => mocks.permissions.mock.calls.filter(([request]) => request.kind === 'decide');
function pointerClick(button: HTMLElement) {
	const click = new MouseEvent('click', { bubbles: true, detail: 1 });
	Object.defineProperty(click, 'timeStamp', { value: performance.now() });
	button.dispatchEvent(click);
}

test.each(['.bar', '.thread'])('a new height of %s holds clicks back, the same height does not', async (beside) => {
	cards = [card];
	await open();
	const node = target.querySelector(beside)!;
	await resize(node, 76);
	await wait(600);
	await resize(node, 100);
	pointerClick(shownOption());
	await wait();
	expect(decisions()).toHaveLength(0);
	await wait(600);
	await resize(node, 100);
	pointerClick(shownOption());
	await wait();
	expect(decisions()).toHaveLength(1);
});

test('an error that leaves holds clicks back', async () => {
	cards = [card];
	mocks.send.mockRejectedValue(new Error('no model'));
	await open();
	await ask('hello');
	const dismiss = target.querySelector<HTMLButtonElement>('[aria-label="Dismiss"]')!;
	await wait(600);
	dismiss.click();
	await wait();
	pointerClick(shownOption());
	await wait();
	expect(decisions()).toHaveLength(0);
	await wait(600);
	pointerClick(shownOption());
	await wait();
	expect(decisions()).toHaveLength(1);
});

test('“What needs me?” keeps the entry it showed when a more urgent one arrives', async () => {
	await open();
	await ask('what needs me');
	// Only the cards load again; the listing stays as it is.
	mocks.run.mockReturnValue(new Promise(() => {}));
	cards = [card];
	emit('rook-sessions-changed', null);
	await wait();
	expect(onScreen()).toContain('blocked');
});

test('“What needs me?” leaves an entry that is being typed in', async () => {
	await open();
	const box = queue()!.querySelector('textarea')!;
	box.focus();
	box.value = 'go on';
	box.dispatchEvent(new Event('input', { bubbles: true }));
	cards = [card];
	emit('rook-sessions-changed', null);
	await wait();
	expect(onScreen()).toContain('blocked');
	await ask('what needs me');
	expect(onScreen()).toContain('other');
});

test('cards that come before the sessions do not settle the first entry', async () => {
	let list: (spaces: RookWorkspace[]) => void = () => {};
	mocks.run.mockReturnValue(new Promise((resolve) => (list = resolve)));
	const later = { ...card, session: 'late', title: 'late', call_id: 'call-2', started_at_ms: 600 };
	cards = [later];
	await open();
	expect(onScreen()).toContain('late');
	cards = [card, later];
	emit('rook-sessions-changed', null);
	await wait();
	expect(onScreen()).toContain('other');
	list([blocked]);
	await wait();
	expect(onScreen()).toContain('other');
});

test('answering the last entry by keyboard returns to Canopy’s message box', async () => {
	mocks.run.mockResolvedValue([{ ...blocked, sessions: [] }]);
	cards = [card];
	await open();
	shownOption().focus();
	shownOption().dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 0 }));
	await wait();
	expect(queue()).toBeNull();
	expect(document.activeElement).toBe(composer());
});

test('only the session view follows other machines', async () => {
	await open();
	expect(mocks.watch.mock.calls).toEqual([[true]]);
	target.querySelector<HTMLButtonElement>('[aria-label="Sessions"]')!.click();
	await wait();
	expect(mocks.watch.mock.calls).toEqual([[true], [false]]);
});
