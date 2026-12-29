import { describe, expect, it } from 'vitest';
import { NotesView } from './notesView';

/** A desktop shell whose notes take until `started` to show. */
function shell() {
	const starting: (() => void)[] = [];
	const state = { isShown: false };
	const view = new NotesView({
		show: async () => {
			await new Promise<void>((resolve) => starting.push(resolve));
			state.isShown = true;
		},
		hide: async () => {
			state.isShown = false;
		},
	});
	return { state, view, started: () => starting.shift()?.() };
}

describe('NotesView', () => {
	it('stays away when the user left before the notes had started', async () => {
		const { state, view, started } = shell();
		const showing = view.show(36, 24);
		await view.hide();
		started();
		await showing;
		expect(state.isShown).toBe(false);
	});

	it('stays when the user left and came back meanwhile', async () => {
		const { state, view, started } = shell();
		const first = view.show(36, 24);
		await view.hide();
		const second = view.show(36, 24);
		started();
		started();
		await Promise.all([first, second]);
		expect(state.isShown).toBe(true);
	});
});
