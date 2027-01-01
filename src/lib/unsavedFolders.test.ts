import { describe, expect, it, vi } from 'vitest';

import { ipc } from './ipc';
import type { Workspace, WorkspaceFolder } from './protocol';
import { workspace } from './state.svelte';

// Nothing here has a backend: every call stays unanswered.
vi.mock('./transport', async (importOriginal) => ({
	...(await importOriginal<typeof import('./transport')>()),
	call: vi.fn(() => new Promise(() => {})),
	subscribe: vi.fn(() => new Promise(() => {})),
}));

const KEPT = '/repo';
const GONE = '/repo/.worktrees/task';

function folder(path: string): WorkspaceFolder {
	return { path, name: path.split('/').pop() ?? path, host: 'local', origin: { kind: 'user_picked' } };
}

function snapshot(...paths: string[]): Workspace {
	return { id: 'w', folders: paths.map(folder), active_folder: paths[0] ?? null };
}

describe('unsaved editor text and work folders (ADR 0200)', () => {
	it('reports the folder to the core, and keeps the text when the folder goes', async () => {
		const report = vi.spyOn(ipc.coder, 'setUnsavedFolders').mockResolvedValue();
		await workspace.adoptWorkspaceSnapshot(snapshot(GONE, KEPT));
		workspace.newUntitledTab();
		workspace.updateText(workspace.activePath ?? '', 'not saved yet');
		workspace.reportUnsavedFolders();
		expect(report).toHaveBeenLastCalledWith([GONE]);

		await workspace.adoptWorkspaceSnapshot(snapshot(KEPT));

		expect(workspace.folderStates.get(GONE)?.openFiles.map((file) => file.text)).toEqual(['not saved yet']);
		expect(workspace.openFiles.map((file) => file.text)).toEqual(['not saved yet']);
		expect(workspace.toast).toContain(GONE);

		// A later snapshot does not copy it again.
		await workspace.adoptWorkspaceSnapshot(snapshot(KEPT));
		expect(workspace.openFiles).toHaveLength(1);
	});
});
