// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { draftField } from './draftField';

describe('draftField', () => {
	let box: HTMLTextAreaElement;
	let chat: { draft: string };
	let shown: boolean;

	const field = () =>
		draftField({
			read: () => chat.draft,
			write: (draft) => {
				chat.draft = draft;
			},
			box: () => (shown ? box : undefined),
		});

	function show(draft: string, from: number, to = from) {
		chat.draft = draft;
		box.value = draft;
		box.setSelectionRange(from, to);
	}

	beforeEach(() => {
		box = document.createElement('textarea');
		document.body.append(box);
		chat = { draft: '' };
		shown = true;
		document.execCommand = () => false;
	});

	afterEach(() => {
		box.remove();
		vi.restoreAllMocks();
	});

	it('writes after the selection, or at the end of a draft that is not on screen', () => {
		show('one two', 0, 3);
		expect(field().caret()).toBe(3);
		shown = false;
		expect(field().caret()).toBe(7);
		shown = true;
		box.value = 'another chat';
		expect(field().caret()).toBe(7);
	});

	it('moves the caret with the words it follows and keeps any other where it was', () => {
		show('typed end', 5);
		field().replace({ from: 5, to: 5, text: ' one ', caret: 9 });
		expect([chat.draft, box.value]).toEqual(['typed one  end', 'typed one  end']);
		expect(box.selectionStart).toBe(9);

		show('typed one end', 2, 4);
		field().replace({ from: 6, to: 9, text: 'three', caret: 11 });
		expect([box.selectionStart, box.selectionEnd]).toEqual([2, 4]);

		show('typed one end', 13);
		field().replace({ from: 6, to: 9, text: 'three', caret: 11 });
		expect(box.selectionStart).toBe(15);
	});

	it('never takes the focus, and writes only the draft of a chat that is not on screen', () => {
		const elsewhere = document.createElement('input');
		document.body.append(elsewhere);
		elsewhere.focus();
		show('typed', 5);
		field().replace({ from: 5, to: 5, text: ' one', caret: 9 });
		expect(document.activeElement).toBe(elsewhere);
		elsewhere.remove();

		box.value = 'another chat';
		field().replace({ from: 9, to: 9, text: ' two', caret: 13 });
		expect(chat.draft).toBe('typed one two');
		expect(box.value).toBe('another chat');
	});

	it('goes through the undo history of a focused box', () => {
		show('typed', 5);
		box.focus();
		const command = vi.spyOn(document, 'execCommand').mockImplementation((_name, _ui, text = '') => {
			box.setRangeText(text);
			return true;
		});
		const focused = field();
		focused.replace({ from: 5, to: 5, text: ' one', caret: 9 });
		expect(command).toHaveBeenLastCalledWith('insertText', false, ' one');
		focused.replace({ from: 5, to: 9, text: '', caret: 5 });
		expect(command).toHaveBeenLastCalledWith('delete');
		expect([chat.draft, box.value]).toEqual(['typed', 'typed']);
	});

	it('reports what the owner types, not its own writes, and waits for a composed letter', () => {
		show('typed', 5);
		const changed = vi.fn<() => void>();
		const watched = field();
		const stop = watched.watch(changed);
		const fire = (event: Event) => box.dispatchEvent(event);

		fire(new InputEvent('input', { bubbles: true }));
		expect(changed).toHaveBeenCalledTimes(1);

		fire(new CompositionEvent('compositionupdate', { bubbles: true }));
		fire(new InputEvent('input', { bubbles: true, isComposing: true }));
		expect(watched.composing()).toBe(true);
		expect(changed).toHaveBeenCalledTimes(1);
		fire(new CompositionEvent('compositionend', { bubbles: true }));
		expect(watched.composing()).toBe(false);
		expect(changed).toHaveBeenCalledTimes(2);

		box.focus();
		vi.spyOn(document, 'execCommand').mockImplementation(() => fire(new InputEvent('input', { bubbles: true })));
		watched.replace({ from: 5, to: 5, text: ' one', caret: 9 });
		expect(changed).toHaveBeenCalledTimes(2);

		stop();
		fire(new InputEvent('input', { bubbles: true }));
		expect(changed).toHaveBeenCalledTimes(2);
	});
});
