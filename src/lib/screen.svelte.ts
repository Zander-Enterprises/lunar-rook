// Which screen fills the window. A per-machine preference, kept across
// launches.
//
// To add one: name it here, give it a button in `NavBar.svelte`, and say
// what it shows in `App.svelte` and `Sidebar.svelte`. `notes`, `sessions` and
// `issues` lie over the others.

const SCREENS = ['editor', 'chat', 'opencode', 'notes', 'sessions', 'issues'] as const;
export type ScreenId = (typeof SCREENS)[number];

const KEY = 'moon-screen';

export class Screen {
	#current = $state<ScreenId>('editor');

	constructor() {
		// Made at import, which unit tests do outside a browser.
		const stored = typeof localStorage === 'undefined' ? null : localStorage.getItem(KEY);
		this.#current = SCREENS.find((id) => id === stored) ?? 'editor';
	}

	get current(): ScreenId {
		return this.#current;
	}

	/** A chat has the middle to itself. */
	get isChat(): boolean {
		return this.#current === 'chat' || this.#current === 'opencode';
	}

	show(id: ScreenId): void {
		if (this.#current === id) {
			return;
		}
		this.#current = id;
		localStorage.setItem(KEY, id);
	}
}

export const screen = new Screen();
