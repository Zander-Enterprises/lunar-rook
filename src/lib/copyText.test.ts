// @vitest-environment happy-dom
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { copyText } from './copyText';
import { frontendLog } from './logs.svelte';
import { handleMarkdownCopyClick } from './markdown';

vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
vi.mock('./logs.svelte', () => ({ frontendLog: vi.fn() }));

const nativeWrite = vi.mocked(writeText);
const webWrite = vi.fn<(text: string) => Promise<void>>();

beforeEach(() => {
	vi.resetAllMocks();
	Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: webWrite } });
	// WebKitGTK refuses the web clipboard from a clicked button.
	webWrite.mockRejectedValue(new Error('NotAllowedError'));
	nativeWrite.mockResolvedValue();
});

function clickCodeBlockCopy(): HTMLButtonElement {
	document.body.innerHTML = '<div><pre>the prompt</pre><button class="md-copy-code">Copy</button></div>';
	const button = document.querySelector('button')!;
	button.addEventListener('click', handleMarkdownCopyClick);
	button.click();
	return button;
}

describe('copyText', () => {
	it('uses the native clipboard without touching the web one', async () => {
		await copyText('hello');
		expect(nativeWrite).toHaveBeenCalledWith('hello');
		expect(webWrite).not.toHaveBeenCalled();
	});

	it('falls back to the web clipboard when the native one fails', async () => {
		nativeWrite.mockRejectedValue('no plugin');
		webWrite.mockResolvedValue();
		await copyText('hello');
		expect(webWrite).toHaveBeenCalledWith('hello');
		expect(frontendLog).not.toHaveBeenCalled();
	});

	it('rejects and logs both reasons, never the text, when both fail', async () => {
		nativeWrite.mockRejectedValue('no plugin');
		await expect(copyText('my secret')).rejects.toThrow('NotAllowedError');
		const logged = vi.mocked(frontendLog).mock.calls.flat().join(' ');
		expect(logged).toContain('no plugin');
		expect(logged).toContain('NotAllowedError');
		expect(logged).not.toContain('my secret');
	});
});

describe('code block Copy button', () => {
	it('copies when the webview refuses the web clipboard', async () => {
		const button = clickCodeBlockCopy();
		await vi.waitFor(() => expect(button.textContent).toBe('Copied'));
		expect(nativeWrite).toHaveBeenCalledWith('the prompt');
	});

	it('says Failed when neither clipboard takes the text', async () => {
		nativeWrite.mockRejectedValue('no plugin');
		const button = clickCodeBlockCopy();
		await vi.waitFor(() => expect(button.textContent).toBe('Failed'));
	});
});
