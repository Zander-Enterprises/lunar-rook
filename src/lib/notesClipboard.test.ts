// @vitest-environment happy-dom
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';

import SCRIPT from '../../src-tauri/src/notes/clipboard.js?raw';

// The notes' copy script (src-tauri/src/notes/clipboard.js) runs in every
// frame, pages embedded in a note included.

const posted: unknown[] = [];
let active = false;

beforeAll(() => {
	// happy-dom's `document` isn't a `Document`, so the script gets its class.
	const documentClass: unknown = Object.getPrototypeOf(document).constructor;
	// The native copy, which fails as it does in WebKit's sandboxed frame.
	Reflect.set(Object.getPrototypeOf(document), 'execCommand', () => false);
	Reflect.set(window, 'webkit', {
		messageHandlers: { notesClipboard: { postMessage: (text: unknown) => posted.push(text) } },
	});
	Object.defineProperty(navigator, 'userActivation', {
		configurable: true,
		get: () => ({ isActive: active, hasBeenActive: active }),
	});
	// oxlint-disable-next-line typescript/no-implied-eval -- running the script as a frame would, with its own `Document`.
	new Function('Document', SCRIPT)(documentClass);
	document.addEventListener('copy', (event) => {
		event.clipboardData?.setData('text/plain', 'secret');
		event.preventDefault();
	});
});

beforeEach(() => {
	posted.length = 0;
});

describe('notes clipboard', () => {
	it('copies what a copy listener filled in after a click', () => {
		active = true;
		expect(document.execCommand('copy')).toBe(true);
		expect(posted).toEqual(['secret']);
	});

	it('never copies without a click, so an embedded page cannot fill the clipboard', () => {
		active = false;
		document.execCommand('copy');
		expect(posted).toEqual([]);
	});
});
