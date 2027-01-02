// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import panel from './components/CoderPanel.svelte?raw';
import { followsTail, keepTail, STICKY_BOTTOM_THRESHOLD_PX, TailPosition, type TailScroll } from './transcriptFollow';

const away: TailScroll = { distance: 200, movedUp: true, resized: false, detached: false };

// Stand-ins that fire only when a test says so, and record what is watched.
let sizes: FakeResizeObserver;
let rows: FakeMutationObserver;
const madeSizes = (made: FakeResizeObserver) => (sizes = made);
const madeRows = (made: FakeMutationObserver) => (rows = made);

class FakeResizeObserver {
	watched = new Set<Element>();
	constructor(readonly fire: () => void) {
		madeSizes(this);
	}
	observe(el: Element) {
		this.watched.add(el);
	}
	disconnect() {
		this.watched.clear();
	}
}

class FakeMutationObserver {
	target: Node | undefined;
	options: MutationObserverInit | undefined;
	constructor(readonly fire: () => void) {
		madeRows(this);
	}
	observe(target: Node, options: MutationObserverInit) {
		this.target = target;
		this.options = options;
	}
	disconnect() {
		this.target = undefined;
	}
}

beforeEach(() => {
	vi.stubGlobal('ResizeObserver', FakeResizeObserver);
	vi.stubGlobal('MutationObserver', FakeMutationObserver);
});

afterEach(() => {
	vi.unstubAllGlobals();
});

// happy-dom has no layout, so the box clamps its scroll position itself.
function transcript() {
	const el = document.createElement('div');
	const box = { width: 400, height: 500, content: 2000 };
	let top = 0;
	const clamp = (value: number) => Math.max(0, Math.min(value, box.content - box.height));
	Object.defineProperties(el, {
		clientWidth: { get: () => box.width },
		clientHeight: { get: () => box.height },
		scrollHeight: { get: () => box.content },
		scrollTop: {
			get: () => top,
			set: (value: number) => {
				top = clamp(value);
			},
		},
	});
	const layout = (change: Partial<typeof box>) => {
		Object.assign(box, change);
		top = clamp(top);
	};
	return { el, layout };
}

// A transcript wired the way CoderPanel wires it, opened at its latest row.
function openedAtTail() {
	const { el, layout } = transcript();
	const position = new TailPosition();
	let following = true;
	const stop = keepTail(el, () => following, position);
	const scroll = () => {
		following = position.scrolled(el, following, false);
	};
	sizes.fire();
	scroll();
	const atTail = (grown = 0) => position.atTail(el, grown);
	return { el, layout, scroll, stop, resized: () => sizes.fire(), following: () => following, atTail };
}

// Browsers send the scroll event first; a forced layout can reverse the two.
describe.each(['scroll event first', 'resize observer first'])('%s', (order) => {
	function deliver(view: ReturnType<typeof openedAtTail>) {
		const events = [view.scroll, view.resized];
		if (order === 'resize observer first') {
			events.reverse();
		}
		return events;
	}

	test('a clamping resize then growth stays on the latest row', () => {
		const view = openedAtTail();
		expect(view.el.scrollTop).toBe(1500);

		view.layout({ width: 600, content: 1600 });
		expect(view.el.scrollTop).toBe(1100);
		const [first, second] = deliver(view);
		first!();
		view.layout({ content: 1900 });
		second!();
		view.resized();
		view.scroll();

		expect(view.following()).toBe(true);
		expect(view.el.scrollTop).toBe(1400);

		view.el.scrollTop = 1000;
		view.scroll();
		expect(view.following()).toBe(false);
	});

	test('a resize that brings the end near leaves a scrolled-up reader alone', () => {
		const view = openedAtTail();
		view.el.scrollTop = 1000;
		view.scroll();
		expect(view.following()).toBe(false);

		view.layout({ height: 1200 });
		expect(view.el.scrollTop).toBe(800);
		for (const event of deliver(view)) {
			event();
		}
		expect(view.following()).toBe(false);
		// A new row or a loaded image asks this, and must not start following.
		expect(view.atTail()).toBe(false);
		expect(view.atTail(300)).toBe(false);

		view.layout({ content: 2300 });
		view.resized();
		expect(view.el.scrollTop).toBe(800);

		view.el.scrollTop = 1100;
		view.scroll();
		expect(view.following()).toBe(true);
		expect(view.atTail()).toBe(true);
	});

	test('the composer growing, then shrinking back, keeps the latest row in view (#57)', () => {
		const view = openedAtTail();

		// The end moves away under a position that stays valid, so no scroll
		// event comes: only the resize observer can bring it back.
		view.layout({ height: 300 });
		expect(view.el.scrollTop).toBe(1500);
		view.resized();
		expect(view.el.scrollTop).toBe(1700);
		view.scroll();
		expect(view.following()).toBe(true);

		view.layout({ height: 500 });
		for (const event of deliver(view)) {
			event();
		}
		expect(view.following()).toBe(true);
		expect(view.el.scrollTop).toBe(1500);
	});

	test('the composer growing, then shrinking back, leaves a scrolled-up reader alone (#57)', () => {
		const view = openedAtTail();
		view.el.scrollTop = 1000;
		view.scroll();

		for (const height of [300, 500]) {
			view.layout({ height });
			for (const event of deliver(view)) {
				event();
			}
			expect(view.following()).toBe(false);
			expect(view.el.scrollTop).toBe(1000);
		}
	});
});

test('a resize within the threshold that moves nothing does not start following', () => {
	const view = openedAtTail();
	view.el.scrollTop = 1000;
	view.scroll();

	view.layout({ height: 990 });
	view.resized();
	view.layout({ content: 2300 });
	view.resized();

	expect(view.following()).toBe(false);
	expect(view.el.scrollTop).toBe(1000);
});

test('a reader at the end counts as there, until the page outgrows the threshold', () => {
	const view = openedAtTail();
	expect(view.atTail()).toBe(true);

	view.layout({ content: 2300 });
	expect(view.atTail()).toBe(false);
	expect(view.atTail(300)).toBe(true);
	expect(view.atTail(300 - STICKY_BOTTOM_THRESHOLD_PX)).toBe(true);
	expect(view.atTail(300 - STICKY_BOTTOM_THRESHOLD_PX - 1)).toBe(false);
});

test('rows are watched as they come and go, and released on stop', () => {
	const el = document.createElement('div');
	const first = el.appendChild(document.createElement('p'));
	const stop = keepTail(el, () => true, new TailPosition());
	expect([...sizes.watched]).toEqual([el, first]);
	expect(rows.target).toBe(el);
	expect(rows.options).toEqual({ childList: true });

	const second = el.appendChild(document.createElement('p'));
	first.remove();
	rows.fire();
	expect([...sizes.watched]).toEqual([el, second]);

	stop();
	expect(sizes.watched.size).toBe(0);
	expect(rows.target).toBeUndefined();
});

test('each follow condition decides on its own', () => {
	expect(followsTail(true, away)).toBe(false);
	expect(followsTail(true, { ...away, movedUp: false })).toBe(true);
	expect(followsTail(false, { ...away, movedUp: false })).toBe(false);
	expect(followsTail(false, { ...away, distance: STICKY_BOTTOM_THRESHOLD_PX })).toBe(true);
	expect(followsTail(false, { ...away, distance: STICKY_BOTTOM_THRESHOLD_PX + 1 })).toBe(false);
	expect(followsTail(true, { ...away, resized: true })).toBe(true);
	expect(followsTail(false, { ...away, distance: 0, resized: true })).toBe(false);
	expect(followsTail(true, { ...away, distance: 0, detached: true })).toBe(false);
});

// Mounting CoderPanel needs the whole app, so its wiring and gap are read from
// the source: removing either part of the fix fails here.
test('CoderPanel follows the tail through this module', () => {
	expect(panel).toMatch(/stickyBottom = tailPosition\.scrolled\(scrollEl, stickyBottom, bottomClip !== 0\)/);
	expect(panel).toMatch(/return keepTail\(el, [^;]*, tailPosition\)/);
	expect(panel).toMatch(/bottomClip === 0 && tailPosition\.atTail\(scrollEl\)/);
	expect(panel).toMatch(/!stickyBottom && !tailPosition\.atTail\(scrollEl, image/);
});

test('the transcript ends clear of the composer fade', () => {
	const rule = /^\t\.transcript \{([^}]*)\}/m.exec(panel)?.[1];
	expect(rule).toContain('padding: var(--m-space-2) var(--m-space-4) calc(var(--m-space-4) * 2 + var(--m-space-3));');
});
