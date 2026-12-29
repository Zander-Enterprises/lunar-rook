import { describe, expect, it } from 'vitest';
import { folderOf, mainFolders } from './folders';
import { LabelSpace } from './labels';
import { GraphLayout } from './layout';

const items = (...keys: string[]) => keys.map((key) => ({ key, name: key }));

function settle(layout: GraphLayout): number {
	let steps = 0;
	while (layout.step()) {
		steps += 1;
		expect(steps).toBeLessThan(2000);
	}
	return steps;
}

const distance = (layout: GraphLayout, one: number, other: number): number => {
	const [a, b] = [layout.dots[one], layout.dots[other]];
	return Math.hypot((a?.x ?? 0) - (b?.x ?? 0), (a?.y ?? 0) - (b?.y ?? 0));
};

describe('GraphLayout', () => {
	it('settles with linked dots closer than others, and none on another', () => {
		const layout = new GraphLayout();
		const keys = Array.from({ length: 60 }, (_, at) => `f${at}`);
		// Two groups of thirty, each around its first.
		const links = keys.flatMap((_, at) => (at % 30 === 0 ? [] : [{ from: at, to: at < 30 ? 0 : 30 }]));
		layout.set(items(...keys), links);
		expect(settle(layout)).toBeGreaterThan(50);
		expect(distance(layout, 1, 0)).toBeLessThan(distance(layout, 1, 30));
		for (let one = 0; one < 60; one += 1) {
			expect(Number.isFinite(layout.dots[one]?.x)).toBe(true);
			for (let other = 0; other < one; other += 1) {
				expect(distance(layout, one, other)).toBeGreaterThan(1);
			}
		}
	});

	it('leaves known dots in place when the files change', () => {
		const layout = new GraphLayout();
		layout.set(items('a', 'b'), [{ from: 0, to: 1 }]);
		settle(layout);
		const before = { x: layout.dots[1]?.x, y: layout.dots[1]?.y };
		layout.set(items('new', 'b'), [{ from: 0, to: 1 }]);
		expect(layout.dots[1]).toMatchObject({ key: 'b', ...before });
	});

	it('leaves out links to nothing, and counts a pair once', () => {
		const layout = new GraphLayout();
		layout.set(items('a', 'b'), [
			{ from: 0, to: 1 },
			{ from: 1, to: 0 },
			{ from: 0, to: 0 },
			{ from: 0, to: 9 },
		]);
		expect(layout.links).toHaveLength(2);
		expect(layout.dots.map((dot) => dot.degree)).toEqual([1, 1]);
	});

	it('finds the dot under the pointer, but none that is hidden', () => {
		const layout = new GraphLayout();
		layout.set(items('a'), []);
		const { x, y } = layout.dots[0] ?? { x: 0, y: 0 };
		expect(layout.at(x + 3, y, 6, () => true)).toBe(0);
		expect(layout.at(x + 3, y, 6, () => false)).toBeNull();
		expect(layout.at(x + 90, y, 6, () => true)).toBeNull();
	});

	it('holds still what the pointer holds', () => {
		const layout = new GraphLayout();
		layout.set(items('a', 'b'), [{ from: 0, to: 1 }]);
		const [dot] = layout.dots;
		if (dot === undefined) {
			throw new Error('no dot');
		}
		layout.held = 0;
		dot.x = 500;
		layout.step();
		expect(dot.x).toBe(500);
	});
});

describe('mainFolders', () => {
	it('gives the largest folders a color, and the rest one together', () => {
		const files = ['src/a/1', 'src/a/2', 'src/a/3', 'src/b/1', 'src/b/2', 'docs/1', 'top'];
		const paths = (most: number) => mainFolders(files, most).map(({ path, count }) => [path, count]);
		expect(paths(2)).toEqual([
			['src/', 5],
			['', 2],
		]);
		expect(paths(3)).toEqual([
			['src/a/', 3],
			['', 2],
			['src/', 2],
		]);
	});

	it('goes down to where a project divides', () => {
		expect(mainFolders(['a/b/c/1', 'a/b/d/1'], 8).map(({ path }) => path)).toEqual(['a/b/c/', 'a/b/d/']);
		expect(mainFolders([], 8)).toEqual([]);
	});

	it('puts a file in the closest folder', () => {
		const folders = [
			{ path: '', count: 1 },
			{ path: 'src/', count: 1 },
			{ path: 'src/a/', count: 1 },
		];
		expect(folderOf('src/a/1', folders)).toBe(2);
		expect(folderOf('src/x', folders)).toBe(1);
		expect(folderOf('readme', folders)).toBe(0);
	});
});

describe('LabelSpace', () => {
	it('takes a name only where no other is', () => {
		const space = new LabelSpace();
		expect(space.take(100, 100, 60)).toBe(true);
		expect(space.take(130, 104, 60)).toBe(false);
		expect(space.take(130, 90, 60)).toBe(false);
		// Beside it, below it, and where the refused one would have been.
		expect(space.take(180, 100, 60)).toBe(true);
		expect(space.take(100, 130, 60)).toBe(true);
	});
});
