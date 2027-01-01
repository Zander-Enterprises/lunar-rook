// The session lists that Canopy and the Sessions page show, kept fresh by
// change notices (ADR 0179).
import { ipc } from './ipc';
import { formatError } from './protocol';
import { hostReloader, needsRetry, type Machine } from './rook-assistant';
import { workspace } from './state.svelte';
import { subscribe } from './transport';

const RETRY_MS = 5000;

type Options = {
	/** Whether only the open workspaces of this PC are listed. */
	isLocalOnly: () => boolean;
	/** Loads wait while this holds, as they do while the window is hidden. */
	blocked?: () => boolean;
};

// A window has one watch. Each waits for the one before it, so that a list that
// just closed can't replace the watch of the one that opened.
let lastWatch: Promise<unknown> = Promise.resolve();

function inTurn<Result>(start: () => Promise<Result>): Promise<Result> {
	const started = lastWatch.then(start);
	lastWatch = started.catch(() => {});
	return started;
}

export function sessionListing({ isLocalOnly, blocked = () => false }: Options) {
	let machines = $state.raw<Machine[]>([]);
	let refreshing = $state(false);
	let disposed = false;
	let retryTimer: number | undefined;

	// Loads the named hosts, plus any not listed yet.
	async function load(changed: Set<string | null> | null) {
		refreshing = true;
		try {
			const catalog = isLocalOnly() ? [] : await ipc.workspaces.catalog();
			const hosts = [...new Set([null, ...catalog.flatMap((m) => (m.remote ? [m.remote.host] : []))])];
			const stale = hosts.filter((host) => !changed || changed.has(host) || !machines.some((m) => m.host === host));
			machines = hosts.map((host) => machines.find((m) => m.host === host) ?? { host, spaces: [] });
			await Promise.all(stale.map((host) => loadHost(host)));
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			refreshing = false;
		}
		window.clearTimeout(retryTimer);
		if (!disposed && needsRetry(machines)) {
			retryTimer = window.setTimeout(() => void reloader.changed(null), RETRY_MS);
		}
	}

	async function loadHost(host: string | null) {
		let loaded: Machine;
		try {
			loaded = { host, spaces: await ipc.assistant.run(host, { kind: 'list' }) };
		} catch (err) {
			loaded = { host, spaces: [], error: formatError(err) };
		}
		// A new array, so that readers of the list see the change.
		machines = machines.map((machine) => (machine.host === host ? loaded : machine));
	}

	// The list reloads on change notices, and on a timer only while a list is
	// missing.
	const reloader = hostReloader(load, () => disposed || document.hidden || blocked());

	// Listen first, then subscribe, so no notice is lost. Returns what ends both.
	async function watchNotices() {
		const off = await subscribe('rook-sessions-changed', (host: string | null) => {
			if (host === null || !isLocalOnly()) {
				void reloader.changed(host);
			}
		});
		try {
			const view = await inTurn(async () => (disposed ? null : await ipc.assistant.watch(isLocalOnly())));
			return () => {
				off();
				if (view !== null) {
					void ipc.assistant.unwatch(view);
				}
			};
		} catch (err) {
			off();
			workspace.flash(formatError(err));
			return () => {};
		}
	}

	return {
		get machines() {
			return machines;
		},
		get refreshing() {
			return refreshing;
		},
		reload: () => reloader.all(),
		flush: () => reloader.flush(),
		/** Follows changes until the returned function is called. */
		watch() {
			const watching = watchNotices();
			const shown = () => void reloader.flush();
			document.addEventListener('visibilitychange', shown);
			return () => {
				disposed = true;
				window.clearTimeout(retryTimer);
				document.removeEventListener('visibilitychange', shown);
				void watching.then((stop) => stop());
			};
		},
	};
}
