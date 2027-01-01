// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { workspaceCreate } from '../workspaceCreate.svelte';
import WorkspaceCreate from './WorkspaceCreate.svelte';

const create = vi.hoisted(() => vi.fn());
vi.mock('../ipc', () => ({ ipc: { workspaces: { create }, window: {} } }));
vi.mock('../workspace-id', () => ({ currentAppInfo: () => ({ mode: 'workspace' }) }));

let dialog: ReturnType<typeof mount> | undefined;

beforeEach(() => {
	create.mockReset().mockReturnValue(new Promise(() => {}));
	workspaceCreate.open();
	workspaceCreate.name = 'Atlas';
	dialog = mount(WorkspaceCreate, { target: document.body });
	flushSync();
});
afterEach(async () => {
	await unmount(dialog!);
	workspaceCreate.close();
	document.body.innerHTML = '';
});

function press(selector: string, key: string): KeyboardEvent {
	const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
	document.querySelector(selector)!.dispatchEvent(event);
	flushSync();
	return event;
}

describe('new workspace dialog', () => {
	it('creates on Enter in the name field', () => {
		press('input[type="text"]', 'Enter');
		expect(create).toHaveBeenCalledOnce();
	});

	it('leaves Enter on the custom colour to the colour picker', () => {
		const event = press('input[type="color"]', 'Enter');
		expect(create).not.toHaveBeenCalled();
		expect(event.defaultPrevented).toBe(false);
	});

	it('cannot be dismissed while it is creating', () => {
		press('input[type="text"]', 'Enter');
		press('[role="dialog"]', 'Escape');
		document.querySelector<HTMLElement>('.backdrop')!.click();
		flushSync();
		expect(workspaceCreate.visible).toBe(true);
	});
});
