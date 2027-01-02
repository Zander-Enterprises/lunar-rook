// A chat's draft and the text box that may be showing it, for dictation to write in (ADR 0209).
import type { Edit } from './dictatedText';

export interface DraftField {
	read(): string;
	/** Where new words go: after the selection, or at the end when the draft is not on screen. */
	caret(): number;
	replace(edit: Edit): void;
	/** Whether the owner is halfway a letter that takes several keys, which a write would break. */
	composing(): boolean;
	/** Call back after each change the owner makes, and when such a letter is done. */
	watch(onChange: () => void): () => void;
}

export interface DraftSource {
	read(): string;
	write(draft: string): void;
	/** The text box, when it shows this draft. */
	box(): HTMLTextAreaElement | undefined;
}

export function draftField(source: DraftSource): DraftField {
	let composing = false;
	let writing = false;

	// A box that has yet to show this draft is not it.
	function shownBox(): HTMLTextAreaElement | undefined {
		const box = source.box();
		return box?.isConnected && box.value === source.read() ? box : undefined;
	}

	function replaceInBox(box: HTMLTextAreaElement, { from, to, text, caret }: Edit): void {
		const delta = text.length - (to - from);
		const moved = (at: number) => {
			if (at > to) {
				return at + delta;
			}
			return at === to ? caret : Math.min(at, from + text.length);
		};
		const { selectionStart, selectionEnd, selectionDirection, scrollTop } = box;
		if (document.activeElement !== box || !insertText(box, from, to, text)) {
			box.setRangeText(text, from, to);
		}
		box.setSelectionRange(moved(selectionStart), moved(selectionEnd), selectionDirection);
		// Someone reading further up stays there.
		if (selectionEnd !== to) {
			box.scrollTop = scrollTop;
		}
	}

	return {
		read: () => source.read(),
		caret: () => shownBox()?.selectionEnd ?? source.read().length,
		composing: () => composing && shownBox() !== undefined,
		replace(edit) {
			const draft = source.read();
			const box = shownBox();
			writing = true;
			try {
				if (box !== undefined) {
					replaceInBox(box, edit);
				}
				source.write(draft.slice(0, edit.from) + edit.text + draft.slice(edit.to));
			} finally {
				writing = false;
			}
		},
		watch(onChange) {
			const onEvent = (event: Event) => {
				if (writing || event.target !== source.box()) {
					return;
				}
				composing = event.type === 'compositionupdate' || (event instanceof InputEvent && event.isComposing);
				if (!composing) {
					onChange();
				}
			};
			// On the window, so that the box's own listeners have stored the draft by then.
			const events = ['input', 'compositionupdate', 'compositionend'];
			for (const name of events) {
				window.addEventListener(name, onEvent);
			}
			return () => {
				for (const name of events) {
					window.removeEventListener(name, onEvent);
				}
			};
		},
	};
}

/** Keeps the box's own undo history, which a direct write clears. Needs the focus. */
function insertText(box: HTMLTextAreaElement, from: number, to: number, text: string): boolean {
	box.setSelectionRange(from, to);
	return text === '' ? document.execCommand('delete') : document.execCommand('insertText', false, text);
}
