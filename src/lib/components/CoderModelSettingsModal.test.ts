// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import CoderModelSettingsModal from './CoderModelSettingsModal.svelte';

const fake = vi.hoisted(() => ({ startDeviceFlow: vi.fn(), connectClaudePlan: vi.fn() }));
vi.mock('../coder.svelte', () => ({
	coder: {
		identity: null,
		startDeviceFlow: fake.startDeviceFlow,
		connectClaudePlan: fake.connectClaudePlan,
		newProviderId: () => Promise.resolve('new'),
		providerCredits: {},
		catalogsLoading: [],
		modelSettings: null,
		workspaceInstructions: 'Be brief.',
		loadModelSettings: () => Promise.resolve(),
		loadCatalogs: () => Promise.resolve(),
		loadWorkspaceInstructions: () => Promise.resolve(),
		saveModelSettings: vi.fn(),
		offeredModels: [],
		providerModels: {},
	},
}));
vi.mock('../state.svelte', () => ({ workspace: { theme: 'dark', diffLayout: 'split', workspaceName: 'Atlas' } }));
vi.mock('../workspacePicker.svelte', () => ({ workspacePicker: { open: vi.fn() } }));
vi.mock('../ipc', () => ({
	ipc: {
		coder: {
			getBaseInstructions: () => Promise.resolve({ text: 'Base', is_shipped: true }),
			cloudWorkspaces: () => Promise.resolve([]),
		},
	},
}));

let dialog: ReturnType<typeof mount> | undefined;
const onClose = vi.fn();

beforeEach(() => {
	onClose.mockReset();
	dialog = mount(CoderModelSettingsModal, { target: document.body, props: { onClose } });
	flushSync();
});
afterEach(async () => {
	await unmount(dialog!);
	document.body.innerHTML = '';
});

function click(label: string): void {
	const button = [...document.querySelectorAll('button')].find(
		(el) => el.textContent?.trim() === label || el.getAttribute('aria-label') === label,
	);
	expect(button, label).toBeDefined();
	button!.click();
	flushSync();
}

async function typeInstructions(text: string): Promise<HTMLTextAreaElement> {
	click('Instructions');
	const field = () => document.querySelector<HTMLTextAreaElement>('[aria-label="Instructions for this workspace"]')!;
	await vi.waitFor(() => expect(field().value).toBe('Be brief.'));
	field().value = text;
	field().dispatchEvent(new Event('input', { bubbles: true }));
	flushSync();
	return field();
}

describe('settings dialog', () => {
	it('opens on General, with every section listed', () => {
		expect(document.querySelector('nav [aria-current="page"]')?.textContent?.trim()).toBe('General');
		expect([...document.querySelectorAll('nav button')].map((el) => el.textContent?.trim())).toEqual([
			'General',
			'Appearance & editor',
			'Models',
			'Jobs',
			'Accounts',
			'Instructions',
			'Memory',
			'Skills',
			'Tools',
			'Advanced',
		]);
	});

	it('keeps typed input across a look at another page', async () => {
		const field = await typeInstructions('Keep it short.');
		click('General');
		click('Instructions');
		expect(field.isConnected).toBe(true);
		expect(field.value).toBe('Keep it short.');
	});

	it('closes at once when nothing is unsaved', () => {
		click('Close');
		expect(onClose).toHaveBeenCalledOnce();
	});

	it('asks before discarding unsaved input', async () => {
		await typeInstructions('Keep it short.');
		click('Close');
		expect(onClose).not.toHaveBeenCalled();
		click('Keep editing');
		expect(document.querySelector('[role="alertdialog"]')).toBeNull();
		click('Close');
		click('Discard');
		expect(onClose).toHaveBeenCalledOnce();
	});
});

/** Escape as the browser sends it: to whatever has the focus. */
function pressEscape(): void {
	(document.activeElement ?? document.body).dispatchEvent(
		new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
	);
	flushSync();
}

describe('settings dialog exits', () => {
	it('asks before Hugging Face sign-in closes the dialog, and signs in only after', async () => {
		await typeInstructions('Keep it short.');
		click('Accounts');
		click('Hugging Face');
		expect([onClose.mock.calls.length, fake.startDeviceFlow.mock.calls.length]).toEqual([0, 0]);
		click('Discard');
		expect([onClose.mock.calls.length, fake.startDeviceFlow.mock.calls.length]).toEqual([1, 1]);
	});

	it('still closes on Escape after a General link hid the focused button', async () => {
		const link = [...document.querySelectorAll('button')].find((el) => el.textContent?.trim() === 'Edit appearance')!;
		link.focus();
		click('Edit appearance');
		await vi.waitFor(() => expect(document.activeElement?.getAttribute('role')).toBe('dialog'));
		pressEscape();
		expect(onClose).toHaveBeenCalledOnce();
	});

	it('focuses the question, and gives Escape back after "Keep editing"', async () => {
		const field = await typeInstructions('Keep it short.');
		field.focus();
		pressEscape();
		await vi.waitFor(() => expect(document.activeElement?.textContent?.trim()).toBe('Keep editing'));
		click('Keep editing');
		await vi.waitFor(() => expect(document.activeElement).toBe(field));
		pressEscape();
		expect(document.querySelector('[role="alertdialog"]')).not.toBeNull();
	});

	it('closes on Escape when nothing in the dialog has the focus', () => {
		if (document.activeElement instanceof HTMLElement) {
			document.activeElement.blur();
		}
		pressEscape();
		expect(onClose).toHaveBeenCalledOnce();
	});
});

describe('adding an account that closes the dialog', () => {
	it('asks first when another page holds unsaved input', async () => {
		await unmount(dialog!);
		document.body.innerHTML = '';
		dialog = mount(CoderModelSettingsModal, { target: document.body, props: { onClose, addKind: 'claude_code' } });
		flushSync();
		await typeInstructions('Keep it short.');
		click('Accounts');
		await vi.waitFor(() => expect(document.querySelector('.settings-page:not([hidden]) form')).not.toBeNull());
		document
			.querySelector('.settings-page:not([hidden]) form')!
			.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await vi.waitFor(() => expect(document.querySelector('[role="alertdialog"]')).not.toBeNull());
		expect(onClose).not.toHaveBeenCalled();
	});
});
