// Region cycling + direct region focus, shared between the F6 / Ctrl+0
// keybindings (App.svelte) and the corresponding palette commands. Lives
// in its own module — not in `state.svelte.ts` — because the cycle order
// depends on the DOM layout (right pane only when split, side panels
// only when open, etc.) rather than on
// persisted application state.
//
// Each region has a `data-region` attribute on its root element. The
// cycle walks an order computed from the current layout, asks the
// matching component to pull focus in via a ticker on `WorkspaceState`,
// and lets the component decide *what* to focus (Pierre Trees row, CodeMirror view, theme button…).
import { bottomPanel } from './bottomPanel.svelte';
import { coder } from './coder.svelte';
import { screen } from './screen.svelte';
import { workspace } from './state.svelte';

const REGIONS = ['files', 'editor-left', 'editor-right', 'bottom-panel', 'coder', 'status'] as const;

export type Region = (typeof REGIONS)[number];

export function regionOrder(): Region[] {
	// Everything else is under the notes.
	if (screen.current === 'notes') {
		return ['status'];
	}
	// The sessions beside the chat have no focus of their own to give.
	if (screen.current === 'chat') {
		return ['coder', 'status'];
	}
	const list: Region[] = [];
	if (workspace.sidePanelVisible) {
		list.push('files');
	}
	if (workspace.workspace) {
		list.push('editor-left');
		if (workspace.hasSplit) {
			list.push('editor-right');
		}
	}
	// Bottom panel only enters the cycle when it's actually
	// visible. Otherwise F6 would land on a region the user can't
	// see, which is more confusing than helpful.
	if (bottomPanel.visible) {
		list.push('bottom-panel');
	}
	if (coder.panelVisible) {
		list.push('coder');
	}
	list.push('status');
	return list;
}

export function currentRegion(): Region | null {
	const ae = document.activeElement;
	if (!(ae instanceof HTMLElement)) {
		return null;
	}
	const host = ae.closest<HTMLElement>('[data-region]');
	const id = host?.dataset.region;
	return REGIONS.find((region) => region === id) ?? null;
}

export function focusRegion(target: Region) {
	if (target === 'coder') {
		coder.requestComposerFocus();
		return;
	}
	if (target === 'files') {
		workspace.focusFilesPanel();
		return;
	}
	if (target === 'status') {
		workspace.requestStatusFocus();
		return;
	}
	if (target === 'bottom-panel') {
		// The panel itself doesn't yet have a richer focus model
		// (no editor / log-viewer body in slice 2). Pull DOM focus
		// to the region root so subsequent Tab navigation lands
		// inside the tab strip; future tab kinds will install
		// their own focus tickers.
		const root = document.querySelector<HTMLElement>('[data-region="bottom-panel"]');
		root?.focus();
		return;
	}
	const side = target === 'editor-left' ? 'left' : 'right';
	workspace.focusSide(side);
	workspace.requestEditorFocus();
}

export function cycleFocus(forward: boolean) {
	const order = regionOrder();
	if (order.length === 0) {
		return;
	}
	const current = currentRegion();
	// When focus is somewhere off-region (palette, dialog, body) F6
	// enters the cycle at the start and Shift+F6 at the end, so the
	// first press always lands on a sensible edge of the order.
	let next: Region | undefined;
	if (current === null) {
		next = forward ? order[0] : order[order.length - 1];
	} else {
		const idx = order.indexOf(current);
		const step = forward ? 1 : -1;
		next = order[(idx + step + order.length) % order.length];
	}
	if (next) {
		focusRegion(next);
	}
}
