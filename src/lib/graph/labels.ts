// Keeps the names in the code graph from being drawn over each other.

const LINE = 14;
const GAP = 4;

export class LabelSpace {
	/** The names on each line of the canvas, as their left and right ends. */
	#lines = new Map<number, [number, number][]>();

	/** Whether a name fits there. If so the place is taken. */
	take(middle: number, base: number, width: number): boolean {
		const [left, right] = [middle - width / 2 - GAP, middle + width / 2 + GAP];
		const first = Math.floor((base - LINE) / LINE);
		const lines = [first, first + 1];
		const isTaken = lines.some((line) => this.#lines.get(line)?.some(([from, to]) => left < to && right > from));
		if (isTaken) {
			return false;
		}
		for (const line of lines) {
			this.#lines.set(line, [...(this.#lines.get(line) ?? []), [left, right]]);
		}
		return true;
	}
}
