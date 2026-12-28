// A side panel's width: a per-machine preference, kept across launches.

export class PanelWidth {
	readonly #key: string;
	readonly #initial: number;
	#px = $state(0);

	constructor(key: string, initial: number) {
		this.#key = key;
		this.#initial = initial;
		const stored = Number(localStorage.getItem(key));
		this.#px = Number.isFinite(stored) && stored > 0 ? stored : initial;
	}

	get px(): number {
		return this.#px;
	}

	set(px: number): void {
		this.#px = px;
		localStorage.setItem(this.#key, String(px));
	}

	reset(): void {
		this.#px = this.#initial;
		localStorage.removeItem(this.#key);
	}
}
