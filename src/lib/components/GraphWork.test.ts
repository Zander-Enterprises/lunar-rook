// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { SessionWork } from '../../../crates/moon-protocol/bindings/SessionWork';
import type { WorkMap } from '../../../crates/moon-protocol/bindings/WorkMap';
import GraphWork from './GraphWork.svelte';

const work = (session: string, extra: Partial<SessionWork> = {}): SessionWork => ({
	session,
	title: `The ${session}`,
	status: 'working',
	goal: null,
	branch: 'moon/x',
	changed: ['src/a.ts'],
	affects: ['src/b.ts', 'src/c.ts'],
	not_in_graph: 1,
	same_files_as: [],
	uses_changes_of: [],
	...extra,
});
const mapOf = (...sessions: SessionWork[]): WorkMap => ({ has_graph: true, sessions, more_sessions: 0 });

let app: ReturnType<typeof mount> | undefined;
let target: HTMLElement;
const onchoose = vi.fn();
const onopen = vi.fn();

function show(map: WorkMap | null, chosen: string | null = null, error: string | null = null): string {
	app = mount(GraphWork, { target, props: { map, error, chosen, onchoose, onopen } });
	flushSync();
	return target.textContent;
}

const press = (name: string): void => {
	const button = [...target.querySelectorAll('button')].find((each) => each.textContent.includes(name));
	button!.click();
};

beforeEach(() => {
	vi.clearAllMocks();
	target = document.createElement('div');
	document.body.append(target);
});

afterEach(async () => {
	if (app !== undefined) {
		await unmount(app);
	}
	target.remove();
});

test('a chosen session says what it did and whom it meets', () => {
	const met = [{ session: 'store', files: ['src/a.ts'] }];
	const text = show(mapOf(work('page', { same_files_as: met, uses_changes_of: met }), work('store')), 'page');
	expect(text).toContain('Working · moon/x');
	const labels = [...target.querySelectorAll('.row')].map((row) => row.getAttribute('aria-label'));
	expect(labels[0]).toBe('The page, 1 changed file, some also changed by another session');
	expect(labels[1]).toBe('The store, 1 changed file');
	expect(text).toMatch(/1 changed · 2 affected\s+· 1 not in the graph/);
	expect(text).toMatch(/Same files as\s+The store\s+a\.ts/);
	expect(text).toMatch(/Uses changes of\s+The store\s+a\.ts/);
	press('Open session');
	expect(onopen).toHaveBeenCalledWith('page');
	// Pressed again, all work is shown.
	press('The page');
	expect(onchoose).toHaveBeenLastCalledWith(null);
});

test('only a chosen session is told of at length', () => {
	expect(show(mapOf(work('page'), work('store')))).not.toContain('affected');
	press('The store');
	expect(onchoose).toHaveBeenCalledWith('store');
});

test('no work, no answer yet and a failure each say so', async () => {
	expect(show(mapOf())).toContain('No session has changes');
	await unmount(app!);
	expect(show(null)).toContain('Reading what sessions changed');
	await unmount(app!);
	expect(show(null, null, 'Git broke')).toContain('Git broke');
});
