// The one way to put text on the system clipboard, so every copy action
// works in the Linux webview.

import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { frontendLog } from './logs.svelte';

const LABEL_RESET_MS = 1200;

/** Copy `text`, or reject when no clipboard takes it. Native first:
 *  WebKitGTK rejects `navigator.clipboard` from an unfocused button.
 *  The web API covers a plain browser dev build. */
export async function copyText(text: string): Promise<void> {
	try {
		await writeText(text);
	} catch (nativeError) {
		await copyWithWebClipboard(text, nativeError);
	}
}

async function copyWithWebClipboard(text: string, nativeError: unknown): Promise<void> {
	try {
		await navigator.clipboard.writeText(text);
	} catch (webError) {
		// Log the reasons only; the text is the user's.
		frontendLog('moon-ide', 'warn', `copy failed: native: ${String(nativeError)}; web: ${String(webError)}`);
		throw webError;
	}
}

/** Copy for a "Copy" button that reports the result in its own label. */
export async function copyFromButton(button: HTMLButtonElement, text: string): Promise<void> {
	button.textContent = await copyText(text).then(
		() => 'Copied',
		() => 'Failed',
	);
	window.setTimeout(() => {
		button.textContent = 'Copy';
	}, LABEL_RESET_MS);
}
