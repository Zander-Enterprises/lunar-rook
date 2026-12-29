// Shows and hides the notes' own view, which lies over this page (ADR 0138).

interface Port {
	show(top: number, bottom: number): Promise<void>;
	hide(): Promise<void>;
}

export class NotesView {
	#isWanted = false;

	constructor(private readonly port: Port) {}

	async show(top: number, bottom: number): Promise<void> {
		this.#isWanted = true;
		await this.port.show(top, bottom);
		// The first time, the notes have to start. Somebody who left by then
		// would get them over the other screen, with no way back.
		if (!this.#isWanted) {
			await this.port.hide();
		}
	}

	hide(): Promise<void> {
		this.#isWanted = false;
		return this.port.hide();
	}
}
