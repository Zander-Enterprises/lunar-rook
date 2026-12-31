// @vitest-environment happy-dom
import { mount, tick, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { GraphChatUsage } from '../../../crates/moon-protocol/bindings/GraphChatUsage';
import GraphUseMeter from './GraphUseMeter.svelte';

const mocks = vi.hoisted(() => ({
	chatUsage: vi.fn(),
	coder: { activeSession: { id: 'chat-1' }, busy: false },
}));
vi.mock('../ipc', () => ({ ipc: { graph: { chatUsage: mocks.chatUsage } } }));
vi.mock('../coder.svelte', () => ({ coder: mocks.coder }));

function used(answered: number, named: number, read: number): GraphChatUsage {
	const counts = { answered, empty: 0, failed: 0, without_used_by: 0, followed: 0, searches: 0, reads: 0 };
	return { counts: { ...counts, answer_tokens: 1000 }, named_tokens: named, read_tokens: read };
}

let app: ReturnType<typeof mount>;
let target: HTMLElement;

async function show(usage: GraphChatUsage): Promise<void> {
	mocks.chatUsage.mockResolvedValue(usage);
	app = mount(GraphUseMeter, { target });
	await vi.waitFor(() => expect(mocks.chatUsage).toHaveBeenCalledWith('chat-1'));
	await tick();
}

beforeEach(() => {
	mocks.chatUsage.mockReset();
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(async () => {
	await unmount(app);
	target.remove();
});

test('a chat that never asked the graph shows nothing', async () => {
	await show(used(0, 0, 0));
	expect(target.querySelector('button')).toBeNull();
});

test('the pill shows lookups, and its card at most what was avoided', async () => {
	await show(used(12, 48_000, 9000));
	const pill = target.querySelector('button')!;
	expect(pill.textContent.trim()).toBe('12');
	pill.click();
	await tick();
	const card = target.querySelector('[role=dialog]')!;
	expect(card.textContent).toContain('12 of 12');
	expect(card.textContent).toContain('up to ~38k tokens');
	expect(card.textContent).toContain('An estimate');
});

test('a graph that cost more than it can have saved claims nothing', async () => {
	await show(used(1, 500, 0));
	target.querySelector('button')!.click();
	await tick();
	expect(target.textContent).toContain('none so far');
	expect(target.textContent).not.toContain('up to');
});
