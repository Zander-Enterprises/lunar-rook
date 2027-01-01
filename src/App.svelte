<script lang="ts">
	import { onMount } from 'svelte';
	import Sidebar from './lib/components/Sidebar.svelte';
	import BrowserFrames from './lib/components/BrowserFrames.svelte';
	import ImageLightbox from './lib/components/ImageLightbox.svelte';
	import LinkMenu from './lib/components/LinkMenu.svelte';
	import EditorPane from './lib/components/EditorPane.svelte';
	import StatusBar from './lib/components/StatusBar.svelte';
	import Splash from './lib/components/Splash.svelte';
	import Welcome from './lib/components/Welcome.svelte';
	import BranchSwitcher from './lib/components/BranchSwitcher.svelte';
	import CoderModelSettingsModal from './lib/components/CoderModelSettingsModal.svelte';
	import CommandPalette from './lib/components/CommandPalette.svelte';
	import CompanionModal from './lib/components/CompanionModal.svelte';
	import RemoteConnect from './lib/components/RemoteConnect.svelte';
	import PathPicker from './lib/components/PathPicker.svelte';
	import { pathPicker } from './lib/pathPicker.svelte';
	import RemoteStatusOverlay from './lib/components/RemoteStatusOverlay.svelte';
	import CoderColumn from './lib/components/CoderColumn.svelte';
	import NavBar from './lib/components/NavBar.svelte';
	import IssuesScreen from './lib/components/IssuesScreen.svelte';
	import NotesScreen from './lib/components/NotesScreen.svelte';
	import SessionsScreen from './lib/components/SessionsScreen.svelte';
	import ResizeHandle from './lib/components/ResizeHandle.svelte';
	import BottomPanel from './lib/components/BottomPanel.svelte';
	import { workspace } from './lib/state.svelte';
	import { coder } from './lib/coder.svelte';
	import { companion } from './lib/companion.svelte';
	import { DEFAULT_BOTTOM_PANEL_HEIGHT, MIN_BOTTOM_PANEL_HEIGHT, bottomPanel } from './lib/bottomPanel.svelte';
	import { terminal } from './lib/terminal.svelte';
	import { openPreferredTerminal } from './lib/openTerminal';
	import { palette, reloadWindow, searchPaletteInitialQuery, searchQueryFromSelection } from './lib/commands.svelte';
	import { cycleFocus } from './lib/focus';
	import { ipc } from './lib/ipc';
	import { formatError } from './lib/protocol';
	import { resolveAppInfo } from './lib/workspace-id';
	import { PanelWidth } from './lib/panelWidth.svelte';
	import { screen } from './lib/screen.svelte';
	import { applyWorkspaceScheme } from './lib/workspaceTheme';
	import { workspacePicker } from './lib/workspacePicker.svelte';
	import { workspaceCreate } from './lib/workspaceCreate.svelte';
	import { remote } from './lib/remote.svelte';
	import WorkspacePicker from './lib/components/WorkspacePicker.svelte';
	import WorkspaceCreate from './lib/components/WorkspaceCreate.svelte';
	import PrebootLanding from './lib/components/PrebootLanding.svelte';

	let prebootMode = $state(false);

	// The editor sits between the two and gets what they leave.
	const SIDEBAR_MIN = 200;
	const CODER_MIN = 300;
	const EDITOR_MIN = 320;
	const EDITOR_MIN_HEIGHT = 120;
	const sidebarWidth = new PanelWidth('moon-sidebar-width', 260);
	const coderWidth = new PanelWidth('moon-coder-width', 440);
	let sidebarEl: HTMLElement | undefined = $state();
	let mainEl: HTMLElement | undefined = $state();
	let coderEl: HTMLElement | undefined = $state();
	let bottomEl: HTMLElement | undefined = $state();

	const onChat = $derived(screen.isChat);

	/** How wide a side panel may get before what's in the middle is too
	 *  narrow. */
	function widest(panel: HTMLElement | undefined): number {
		const middle = onChat ? coderEl : mainEl;
		return (panel?.offsetWidth ?? 0) + Math.max(0, (middle?.offsetWidth ?? 0) - EDITOR_MIN);
	}

	// True when the keyboard event originated in a surface where
	// native word-motion (Alt+Arrow) is what the user actually
	// wants — the command palette search, the coder composer, any
	// HTML form field. Used by the window-level Alt+Arrow handler
	// to opt out so CM's own keymap / the browser default still
	// runs in those cases. CM editors are NOT in this list by
	// design: Alt+Left there is our "navigate back" gesture, not
	// word-motion.
	function isTextInputTarget(target: EventTarget | null): boolean {
		if (!(target instanceof HTMLElement)) {
			return false;
		}
		if (target.isContentEditable && !target.closest('.cm-editor')) {
			return true;
		}
		const tag = target.tagName;
		return tag === 'INPUT' || tag === 'TEXTAREA';
	}

	const isMac =
		typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/.test(navigator.platform || navigator.userAgent);

	// Whether Alt+Left / Alt+Right from `target` should stay with
	// the surface instead of navigating history. A terminal always
	// keeps it (the shell's word motion). Text fields keep it on
	// macOS only, where Option+Arrow moves by word; elsewhere the
	// chord does nothing in a field, so the coder composer and the
	// search boxes can navigate too.
	function keepsAltArrow(target: EventTarget | null): boolean {
		if (isFocusInsideTerminal()) {
			return true;
		}
		// It moves a card of the Issues board.
		if (screen.current === 'issues') {
			return true;
		}
		return isMac && isTextInputTarget(target);
	}

	// True when DOM focus currently sits inside an xterm.js
	// surface (the helper textarea xterm uses for input, the
	// `.xterm-screen` content layer, the `.term-host` wrapper).
	// Used by the Ctrl+L handler to prefer the terminal's
	// selection over a stale editor selection when the user is
	// actively reading scrollback. `:focus-within` would do this
	// declaratively but the JS path keeps the keymap predicate
	// alongside its fallback chain.
	function isFocusInsideTerminal(): boolean {
		const active = document.activeElement;
		if (!(active instanceof HTMLElement)) {
			return false;
		}
		return active.closest('.term-host, .xterm') !== null;
	}

	// Title bar = `<workspace-name> — <focused-folder>:<branch>`.
	// Re-synced on every change to any of the three inputs.
	// `setTitle` is per-window so each open workspace's window
	// stays labelled correctly without coordination.
	$effect(() => {
		const name = workspace.workspaceName;
		if (name === null) {
			return;
		}
		const folder = workspace.activeFolder?.name ?? null;
		const branch = workspace.gitBranch.name;
		let title = name;
		if (folder !== null) {
			title = `${name} — ${folder}`;
			if (branch !== null) {
				title = `${title}:${branch}`;
			}
		}
		void ipc.window.setTitle(title);
	});

	// The core must not trash a work folder that holds unsaved text.
	$effect(() => {
		workspace.reportUnsavedFolders();
	});

	onMount(() => {
		void hydrate();
		const onKey = async (event: KeyboardEvent) => {
			// F6 cycle is unmodified. Shift+F6 goes the other way.
			// Treat F6 specially so it works the same way regardless of
			// whether other modifiers are held — we only branch on Shift.
			if (event.key === 'F6') {
				event.preventDefault();
				cycleFocus(!event.shiftKey);
				return;
			}
			// Alt+Left / Alt+Right = navigate back / forward through
			// file history. Intentionally global rather than an
			// editor-scoped keymap so it works from a diff tab, an
			// image tab, or the tree — anywhere a user might want
			// to step back to the previous place they were
			// reading. Always swallows the event (preventDefault +
			// stopPropagation), regardless of whether there's
			// anywhere to navigate to: a stale "Alt+Left on a fresh
			// session" shouldn't leak through to CM's word-motion
			// default and silently move the caret. Terminals, and
			// text fields on macOS, keep the chord for word motion
			// (see `keepsAltArrow`).
			if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
				const arrow = event.key === 'ArrowLeft' ? 'back' : event.key === 'ArrowRight' ? 'forward' : null;
				if (arrow !== null && !keepsAltArrow(event.target)) {
					event.preventDefault();
					event.stopPropagation();
					if (arrow === 'back' && workspace.canNavigateBack) {
						void workspace.navigateBack();
					} else if (arrow === 'forward' && workspace.canNavigateForward) {
						void workspace.navigateForward();
					}
					return;
				}
				// Alt+Z: toggle soft-wrap on every editor pane. Same
				// keystroke VS Code / Cursor use, so muscle memory
				// carries over. Skipped inside text inputs / textareas
				// (palette, coder composer, etc.) so a literal `z`
				// with the Alt modifier still types in those surfaces
				// — the editor itself doesn't have a competing native
				// behaviour for Alt+Z, but inputs do (German layout
				// dead-keys, etc.) so this is the safer default.
				if (event.key.toLowerCase() === 'z' && !isTextInputTarget(event.target)) {
					event.preventDefault();
					event.stopPropagation();
					workspace.toggleLineWrap();
					return;
				}
			}
			const ctrl = event.ctrlKey || event.metaKey;
			if (!ctrl) {
				return;
			}
			const key = event.key.toLowerCase();
			if (!event.shiftKey && key === 's') {
				event.preventDefault();
				await workspace.saveActive();
				return;
			}
			if (!event.shiftKey && key === 'w') {
				event.preventDefault();
				workspace.closeActive();
				return;
			}
			if (!event.shiftKey && key === 'n') {
				// Refuse to open an untitled tab when there is no
				// workspace: untitled buffers piggyback on the same
				// editor pane scaffolding, which only renders inside an
				// open folder. The toast tells the user what to do
				// rather than silently doing nothing.
				event.preventDefault();
				if (!workspace.workspace) {
					workspace.flash('Open a folder before creating a new file.');
					return;
				}
				workspace.newUntitledTab();
				return;
			}
			if (!event.shiftKey && key === 'o') {
				// Open File…: native picker, then route through
				// `openHostFile`. Files inside the active folder
				// fall through to the regular `openFile` flow;
				// files outside it (or, in the Phase 2 container
				// world, outside the bind mount) are read via
				// `fs.readFileHost` and tracked with `isExternal`.
				// Same toast-on-no-folder shape as Ctrl+N because
				// the open-files list is per-folder.
				event.preventDefault();
				if (!workspace.workspace) {
					workspace.flash('Open a folder before opening a file.');
					return;
				}
				const selected = await pathPicker.pickFile();
				if (selected !== null) {
					await workspace.openHostFile(selected);
				}
				return;
			}
			// Ctrl+K: commands and chat sessions in one list. A terminal
			// keeps it for its own command prompt.
			if ((event.shiftKey && key === 'p') || (!event.shiftKey && key === 'k' && !isFocusInsideTerminal())) {
				event.preventDefault();
				palette.show('commands');
				return;
			}
			if (!event.shiftKey && key === 'p') {
				event.preventDefault();
				palette.show('files');
				return;
			}
			if (event.shiftKey && key === 'f') {
				event.preventDefault();
				// Pre-fill with the editor selection, mirroring
				// VS Code / Cursor — and when there's nothing
				// selected, fall back to the last needle we ran
				// this session so reopening the palette doesn't
				// force a retype. The input auto-selects on focus
				// so the user can immediately retype to replace,
				// or just hit Enter to re-run the search. Force
				// the replace row closed so the muscle-memory
				// "open search" shortcut never lands on the wider
				// refactor layout if a previous Ctrl+Shift+H left
				// it open.
				palette.setReplaceOpen(false);
				palette.show('search', searchPaletteInitialQuery());
				return;
			}
			if (event.shiftKey && key === 'h') {
				// Mass replace across files. Same selection-prefill
				// as Ctrl+Shift+F; the only difference is the
				// replace row opens automatically and focuses the
				// replacement input when the query is already
				// populated (see CommandPalette.svelte's focus
				// effect). Matches VS Code / IntelliJ's bindings so
				// users coming from those tools don't have to
				// re-learn it.
				event.preventDefault();
				palette.setReplaceOpen(true);
				palette.show('search', searchQueryFromSelection());
				return;
			}
			if (event.shiftKey && key === 'b') {
				// Branch switcher: recent local branches + open
				// GitHub PRs in one palette. Requires a workspace
				// — the `git for-each-ref` runs against the active
				// folder. Press-with-no-folder flashes a hint
				// instead of opening an empty palette so the user
				// gets the explanation, not silence.
				event.preventDefault();
				if (!workspace.workspace) {
					workspace.flash('Open a folder before switching branches.');
					return;
				}
				workspace.openBranchSwitcher();
				return;
			}
			if (event.shiftKey && key === 'g') {
				// GitHub inbox (ADR 0112). `openInboxTab` flashes when
				// there is no folder to host the tab.
				event.preventDefault();
				workspace.openInboxTab();
				return;
			}
			if (event.shiftKey && key === 'd') {
				// Git: Toggle Diff View. Hidden by the command's
				// own visibility check when there's nothing to
				// diff (clean / untracked / added / deleted /
				// untitled / non-text), so press-and-no-op is the
				// honest fallback when the user fires it on a
				// buffer that doesn't qualify. Always swallow so
				// the press doesn't leak through to anything else.
				event.preventDefault();
				const path = workspace.activePath;
				if (path === null) {
					return;
				}
				const file = workspace.openFiles.find((f) => f.path === path);
				if (!file || file.kind !== 'text' || file.isDeleted || file.isUntitled) {
					return;
				}
				const status = workspace.gitStatusEntries.find((e) => e.path === path)?.status;
				if (status !== 'modified') {
					return;
				}
				workspace.toggleDiffMode(path);
				return;
			}
			if (key === '\\') {
				event.preventDefault();
				if (workspace.hasSplit) {
					workspace.closeSplit();
				} else {
					workspace.splitActive('right');
				}
				return;
			}
			if (!event.shiftKey && key === 'r') {
				event.preventDefault();
				await reloadWindow();
				return;
			}
			// Phase 7.8 — multi-workspace shortcuts.
			//
			// Ctrl+Shift+N: open the "New workspace" modal in
			// this window. Submitting creates the workspace and
			// spawns a window for it; the calling window stays
			// where it was so the user keeps their context if
			// they bail.
			if (event.shiftKey && key === 'n') {
				event.preventDefault();
				workspaceCreate.open();
				return;
			}
			// Ctrl+Shift+O: workspace picker palette. Selecting
			// an entry focuses an existing window for that
			// workspace or spawns a fresh one.
			if (event.shiftKey && key === 'o') {
				event.preventDefault();
				void workspacePicker.open();
				return;
			}
			// Ctrl+Shift+A: add a folder to this window's workspace.
			// Same picker as the welcome screen's and folder bar's
			// `Add folder` button.
			if (event.shiftKey && key === 'a') {
				event.preventDefault();
				void pickFolder();
				return;
			}
			// Ctrl+Shift+W: close the calling window. The
			// last-window guard lives on the backend (refuses
			// to close it); the toast feedback path here keeps
			// that explicit for the user.
			if (event.shiftKey && key === 'w') {
				event.preventDefault();
				try {
					await ipc.window.close();
				} catch (err) {
					workspace.flash(formatError(err));
				}
				return;
			}
			if (!event.shiftKey && key === 'l') {
				// Echoes Cursor's `Ctrl+L = open coder chat` muscle
				// memory:
				//   - if the *focused* surface is a terminal pane
				//     and its selection is non-empty, attach the
				//     highlighted scrollback as a `<terminal_output>`
				//     chip — focus beats a stale editor selection
				//     left over from the user's previous task;
				//   - else if the editor has a non-empty selection,
				//     attach it to the coder composer as a chip;
				//   - else if any terminal pane has a non-empty
				//     selection, fall back to that;
				//   - otherwise just toggle coder visibility.
				event.preventDefault();
				const editorSelection = workspace.activeSelection;
				const terminalSelection = terminal.activeSelection;
				const inTerminal = isFocusInsideTerminal();
				if (inTerminal && terminalSelection !== null) {
					coder.addAttachmentFromTerminal({
						text: terminalSelection.text,
						label: terminalSelection.label,
						streamId: terminalSelection.streamId,
					});
					return;
				}
				if (editorSelection !== null) {
					coder.addAttachmentFromSelection(editorSelection);
					return;
				}
				if (terminalSelection !== null) {
					coder.addAttachmentFromTerminal({
						text: terminalSelection.text,
						label: terminalSelection.label,
						streamId: terminalSelection.streamId,
					});
					return;
				}
				coder.togglePanel();
				return;
			}
			if (!event.shiftKey && key === 'j') {
				// VSCode-style "show panel" toggle. Picks up service
				// log streams (and eventually terminals) — both live
				// in the bottom panel. We swallow the event regardless
				// of focus so the user can hit it from anywhere.
				event.preventDefault();
				// Stopped here too: a focused terminal, still alive
				// under the hidden panel, would send the shell the
				// line feed that Ctrl+J is.
				event.stopPropagation();
				// The Chat screen has no bottom panel: go where it is.
				const wasVisible = !onChat && bottomPanel.visible;
				if (onChat) {
					screen.show('editor');
					bottomPanel.show();
				} else {
					bottomPanel.toggle();
				}
				// The panel stays in the document while hidden; a
				// terminal left focused there would keep taking keys.
				const focused = document.activeElement;
				if (wasVisible && focused instanceof HTMLElement && focused.closest('[data-region="bottom-panel"]') !== null) {
					focused.blur();
				}
				// Auto-spawn a terminal when the user opens an empty
				// panel — same default the launch-time
				// `spawnInitialBottomPanelTerminal` applies, just on
				// the keystroke instead of at startup. Skip when the
				// panel was already visible (we're hiding it) or
				// when there's already at least one tab to focus.
				if (!wasVisible && bottomPanel.tabs.length === 0 && workspace.workspace) {
					void openPreferredTerminal();
				}
				return;
			}
			// Don't filter by Shift: French AZERTY needs Shift to type
			// a literal `0` (the digit row produces accented letters
			// otherwise), so the natural binding there is Ctrl+Shift+0.
			// On QWERTY it's plain Ctrl+0. Matching on the typed
			// character (`key`) lets both presses fire the same
			// shortcut without us caring about layout.
			if (key === '0') {
				event.preventDefault();
				workspace.focusFilesPanel();
				return;
			}
		};
		// Capture-phase listener. Pierre's `@pierre/trees` web
		// component (and occasionally other focusable surfaces)
		// swallow ArrowLeft / ArrowRight for their own internal
		// navigation via `stopPropagation()`. Capturing at the
		// window means our `Alt+Arrow` handler runs *before* any
		// descendant component sees the event, so navigation works
		// from the tree and anywhere else focus might have
		// wandered. The rest of the shortcuts in this listener are
		// Ctrl/Cmd-based and wouldn't collide with descendant
		// handlers either way; capture is strictly a fix for the
		// Alt+Arrow case but doesn't harm the others.
		window.addEventListener('keydown', onKey, true);
		return () => window.removeEventListener('keydown', onKey, true);
	});

	async function hydrate() {
		// Resolve the process's mode + workspace before any
		// other IPC fires. The answer never changes for the
		// process's lifetime; subsequent `currentWorkspaceId()`
		// reads return the cached value.
		const info = await resolveAppInfo();
		if (info.mode === 'preboot') {
			// Empty-catalog first launch. Render the
			// "Name your workspace" landing instead of the
			// regular IDE chrome; submitting spawns a real
			// `--workspace <slug>` child and exits this
			// process.
			prebootMode = true;
			workspace.hydrated = true;
			return;
		}
		// A remote window's backend calls only work once the SSH channel
		// is up; the splash (with the status overlay on top) holds until
		// then.
		await remote.init(info);
		await remote.waitUntilConnected();
		workspace.workspaceName = info.workspaceName ?? info.workspaceId;
		// Paint the workspace colour scheme before the chrome first
		// renders so no frame shows the neutral fallback palette.
		applyWorkspaceScheme(info.workspaceId, info.workspaceColor);
		// The backend has already replayed the persisted folder list and
		// active-folder pointer at launch (see src-tauri/src/lib.rs),
		// so the first call to `workspace_active` returns the full,
		// correct shape. We then let `restoreAppState` fill in the
		// per-folder UI state (open tabs etc.) from `app_state.json`.
		try {
			const ws = await ipc.workspace.active();
			if (ws) {
				await workspace.adoptWorkspaceSnapshot(ws);
			}
			// Always restore app state — theme applies even with no workspace
			// (the welcome screen still respects the saved theme).
			await workspace.restoreAppState();
		} finally {
			// Belt-and-braces: `restoreAppState` already flips the flag
			// on every exit it controls, but if anything upstream throws
			// we still need to leave the splash. Idempotent.
			workspace.hydrated = true;
		}
	}

	async function pickFolder() {
		const selected = await pathPicker.pickFolder();
		if (selected === null) {
			return;
		}
		await workspace.openLocal(selected);
	}
</script>

{#if !workspace.hydrated}
	<!-- Holds the viewport until we know whether there's a workspace
	     and which theme to paint in. Otherwise the Welcome screen
	     flashes its `Add folder` card under dark themes on every
	     launch of a project that was already open. -->
	<Splash />
{:else if prebootMode}
	<!-- First launch with an empty catalog. The user names a
	     workspace; we spawn a real `--workspace <slug>` child
	     and exit this preboot process. -->
	<PrebootLanding />
{:else}
	<!-- Files and git on the left, the editor over the terminal in the
	     middle, the agent on the right. On the Chat screen the agent has
	     the middle to itself; the editor and the terminals are hidden,
	     not unmounted, so they are as they were on the way back. -->
	<NavBar />
	<div class="app" inert={screen.current === 'notes' || screen.current === 'sessions' || screen.current === 'issues'}>
		{#if workspace.sidePanelVisible}
			<aside class="sidebar" bind:this={sidebarEl} style:width="{sidebarWidth.px}px">
				<Sidebar onPickFolder={pickFolder} />
			</aside>
			<ResizeHandle
				label="Resize sidebar"
				axis="x"
				direction={1}
				min={SIDEBAR_MIN}
				size={() => sidebarEl?.offsetWidth ?? sidebarWidth.px}
				max={() => widest(sidebarEl)}
				onResize={(px) => sidebarWidth.set(px)}
				onReset={() => sidebarWidth.reset()}
			/>
		{/if}
		<main class="main" class:hidden={onChat} bind:this={mainEl}>
			{#if workspace.workspace}
				<div class="editor-area">
					<EditorPane side="left" />
					{#if workspace.hasSplit}
						<div class="pane-divider"></div>
						<EditorPane side="right" />
					{/if}
				</div>
			{:else}
				<Welcome onPickFolder={pickFolder} />
			{/if}
			{#if bottomPanel.visible}
				<ResizeHandle
					label="Resize bottom panel"
					axis="y"
					direction={-1}
					min={MIN_BOTTOM_PANEL_HEIGHT}
					size={() => bottomEl?.offsetHeight ?? bottomPanel.height}
					max={() => (mainEl?.offsetHeight ?? 0) - EDITOR_MIN_HEIGHT}
					onResize={(px) => bottomPanel.setHeight(px)}
					onReset={() => bottomPanel.setHeight(DEFAULT_BOTTOM_PANEL_HEIGHT)}
					onDone={() => bottomPanel.saveHeight()}
				/>
			{/if}
			<!-- Hidden, not unmounted: a terminal's screen and scrollback
				 live in its xterm instance, and would be gone when the
				 panel came back. -->
			<div
				class="bottom-host"
				class:hidden={!bottomPanel.visible}
				bind:this={bottomEl}
				style:height="{bottomPanel.height}px"
			>
				<BottomPanel />
			</div>
		</main>
		{#if coder.panelVisible || onChat}
			{#if !onChat}
				<ResizeHandle
					label="Resize coder panel"
					axis="x"
					direction={-1}
					min={CODER_MIN}
					size={() => coderEl?.offsetWidth ?? coderWidth.px}
					max={() => widest(coderEl)}
					onResize={(px) => coderWidth.set(px)}
					onReset={() => coderWidth.reset()}
				/>
			{/if}
			<aside
				class="coder"
				class:alone={onChat}
				bind:this={coderEl}
				style:width={onChat ? undefined : `${coderWidth.px}px`}
			>
				<CoderColumn />
			</aside>
		{/if}
	</div>
	{#if screen.current === 'notes'}
		<NotesScreen />
	{/if}
	{#if screen.current === 'sessions'}
		<SessionsScreen />
	{/if}
	{#if screen.current === 'issues'}
		<IssuesScreen />
	{/if}
	<BrowserFrames />
	<ImageLightbox />
	<LinkMenu />
	<StatusBar />
	<CommandPalette />
	<BranchSwitcher />
	<WorkspacePicker />
	<WorkspaceCreate />
	<RemoteConnect />
	{#if coder.settings !== null}
		<CoderModelSettingsModal
			addKind={coder.settings.addKind}
			initialPage={coder.settings.page}
			onClose={() => (coder.settings = null)}
		/>
	{/if}
	{#if companion.modalOpen}
		<CompanionModal />
	{/if}
	{#if workspace.toast}
		<div class="toast" role="status">{workspace.toast}</div>
	{/if}
{/if}
<PathPicker />
<RemoteStatusOverlay />

<style>
	.app {
		display: flex;
		height: calc(100vh - var(--m-nav-height) - 24px);
		overflow: hidden;
		background: var(--m-bg);
	}
	/* The side panels keep their width while there is room and give way
	   before the editor does, so nothing is pushed off the window. */
	.sidebar,
	.coder {
		flex: 0 1 auto;
		overflow: hidden;
		display: flex;
		flex-direction: column;
		background: var(--m-bg-1);
	}
	.sidebar {
		min-width: 200px;
	}
	.coder {
		min-width: 300px;
	}
	.main {
		flex: 1 1 0;
		min-width: 320px;
		overflow: hidden;
		display: flex;
		flex-direction: column;
		background: var(--m-bg);
	}
	.main.hidden {
		display: none;
	}
	.coder.alone {
		flex: 1 1 0;
	}
	/* Half a small screen: everything gets a little less. */
	@media (max-width: 840px) {
		.sidebar {
			min-width: 140px;
		}
		.coder {
			min-width: 220px;
		}
		.main {
			min-width: 200px;
		}
	}

	.editor-area {
		flex: 1;
		min-height: 0;
		display: flex;
	}
	/* Bottom panel host. Fixed height set via inline style by the
	   resize handler; the inner component owns its own scroll
	   surfaces (tab body, log viewer, etc.) so the host just
	   provides a flexbox slot of the requested size. */
	.bottom-host {
		flex-shrink: 0;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.bottom-host.hidden {
		display: none;
	}

	.pane-divider {
		width: 1px;
		background: var(--m-border);
		flex-shrink: 0;
	}

	.toast {
		position: fixed;
		bottom: 36px;
		right: 16px;
		background: var(--m-bg-2);
		border: 1px solid var(--m-border-strong);
		color: var(--m-fg);
		padding: var(--m-space-2) var(--m-space-3);
		border-radius: var(--m-radius-md);
		box-shadow: var(--m-shadow-pop);
		max-width: 480px;
	}
</style>
