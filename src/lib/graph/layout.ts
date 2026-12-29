// Where the dots of the code graph go. Dots push each other away, links pull
// theirs together, and everything is drawn to the middle, until it settles.

export type Dot = {
	key: string;
	name: string;
	x: number;
	y: number;
	/** How many others it is linked to. */
	degree: number;
	radius: number;
};
export type DotLink = { from: number; to: number };

const LINK_LENGTH = 60;
const PUSH = 5200;
/** Side of the squares that far dots are taken together in. */
const CELL = 130;
/** The furthest a dot moves in one step. */
const FASTEST = 14;
/** Below this it is still. */
const SETTLED = 0.02;

type Cell = { x: number; y: number; weight: number; dots: number[] };

/** Dots with many links need more room around them. */
const weightOf = (dot: Dot): number => 1 + dot.degree / 12;

export class GraphLayout {
	dots: Dot[] = [];
	links: DotLink[] = [];
	/** The dots each one is linked to. */
	neighbors: Set<number>[] = [];
	/** Held by the pointer, so nothing moves it. */
	held: number | null = null;
	#speed: { x: number; y: number }[] = [];
	#heat = 0;

	/** Shows these. A dot that was there before stays where it was. */
	set(items: readonly { key: string; name: string }[], links: readonly DotLink[]): void {
		const before = new Map(this.dots.map((dot) => [dot.key, dot]));
		this.links = links.filter(({ from, to }) => from < items.length && to < items.length && from !== to);
		this.neighbors = items.map(() => new Set<number>());
		for (const { from, to } of this.links) {
			this.neighbors[from]?.add(to);
			this.neighbors[to]?.add(from);
		}
		this.dots = items.map(({ key, name }, at) => {
			const degree = this.neighbors[at]?.size ?? 0;
			// A sunflower: even, and the same every time.
			const start = { x: Math.cos(at * 2.4) * 16 * Math.sqrt(at + 1), y: Math.sin(at * 2.4) * 16 * Math.sqrt(at + 1) };
			const { x, y } = before.get(key) ?? start;
			return { key, name, x, y, degree, radius: 2.5 + Math.sqrt(degree) * 1.3 };
		});
		this.#speed = items.map(() => ({ x: 0, y: 0 }));
		this.held = null;
		this.warm(before.size === 0 ? 1 : 0.4);
	}

	warm(heat: number): void {
		this.#heat = Math.max(this.#heat, heat);
	}

	/** One step. False once it has settled. */
	step(): boolean {
		if (this.#heat < SETTLED && this.held === null) {
			return false;
		}
		this.#push();
		this.#pull();
		this.dots.forEach((dot, at) => {
			const speed = this.#speed[at];
			if (speed === undefined) {
				return;
			}
			if (at === this.held) {
				speed.x = 0;
				speed.y = 0;
				return;
			}
			speed.x = (speed.x - dot.x * 0.012 * this.#heat) * 0.6;
			speed.y = (speed.y - dot.y * 0.016 * this.#heat) * 0.6;
			dot.x += Math.max(-FASTEST, Math.min(FASTEST, speed.x));
			dot.y += Math.max(-FASTEST, Math.min(FASTEST, speed.y));
		});
		this.#heat = Math.max(this.held === null ? 0 : 0.3, this.#heat * 0.985);
		return true;
	}

	/** The dot under a point, a little beside it counts too. */
	at(x: number, y: number, slack: number, isShown: (at: number) => boolean): number | null {
		let found: number | null = null;
		let nearest = slack;
		this.dots.forEach((dot, at) => {
			const distance = Math.hypot(dot.x - x, dot.y - y) - dot.radius;
			if (distance < nearest && isShown(at)) {
				nearest = distance;
				found = at;
			}
		});
		return found;
	}

	#cells(): Map<string, Cell> {
		const cells = new Map<string, Cell>();
		this.dots.forEach((dot, at) => {
			const key = cellOf(dot.x, dot.y);
			const cell = cells.get(key) ?? { x: 0, y: 0, weight: 0, dots: [] };
			cell.x += dot.x;
			cell.y += dot.y;
			cell.weight += weightOf(dot);
			cell.dots.push(at);
			cells.set(key, cell);
		});
		for (const cell of cells.values()) {
			cell.x /= cell.dots.length;
			cell.y /= cell.dots.length;
		}
		return cells;
	}

	#push(): void {
		const cells = [...this.#cells().values()];
		this.dots.forEach((dot, at) => {
			const speed = this.#speed[at];
			if (speed === undefined) {
				return;
			}
			const pushFrom = (x: number, y: number, weight: number): void => {
				const dx = dot.x - x;
				const dy = dot.y - y;
				const squared = dx * dx + dy * dy + 30;
				const force = (PUSH * weight * this.#heat) / (squared * Math.sqrt(squared));
				speed.x += dx * force;
				speed.y += dy * force;
			};
			for (const cell of cells) {
				if (Math.abs(cell.x - dot.x) > CELL * 1.5 || Math.abs(cell.y - dot.y) > CELL * 1.5) {
					pushFrom(cell.x, cell.y, cell.weight);
					continue;
				}
				for (const other of cell.dots) {
					const near = this.dots[other];
					if (near !== undefined && other !== at) {
						pushFrom(near.x, near.y, weightOf(near));
					}
				}
			}
		});
	}

	#pull(): void {
		for (const { from, to } of this.links) {
			const [one, other] = [this.dots[from], this.dots[to]];
			const [ones, others] = [this.#speed[from], this.#speed[to]];
			if (!one || !other || !ones || !others) {
				continue;
			}
			const dx = other.x - one.x;
			const dy = other.y - one.y;
			const length = Math.hypot(dx, dy) || 1;
			const force = ((length - LINK_LENGTH) / length) * 0.09 * this.#heat;
			const weak = force / Math.sqrt(Math.min(one.degree, other.degree));
			// The one with fewer links gives way.
			const share = other.degree / (one.degree + other.degree);
			ones.x += dx * weak * share;
			ones.y += dy * weak * share;
			others.x -= dx * weak * (1 - share);
			others.y -= dy * weak * (1 - share);
		}
	}
}

function cellOf(x: number, y: number): string {
	return `${Math.floor(x / CELL)},${Math.floor(y / CELL)}`;
}
