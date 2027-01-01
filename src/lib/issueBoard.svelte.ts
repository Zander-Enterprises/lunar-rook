// What the Issues board shows and does (ADR 0197, 0198). Rook's core keeps the
// board; this shows it, and a card's move before it is saved.

import { confirm } from '@tauri-apps/plugin-dialog';
import { SvelteMap } from 'svelte/reactivity';
import { ipc } from './ipc';
import { arrange, keyOf, type IssueTrip } from './issues';
import {
	formatError,
	type IssueColumn,
	type IssueList,
	type IssueMove,
	type IssueRow,
	type IssueSpot,
} from './protocol';

/** How often the board asks the core, while it is on screen. */
const REFRESH_MS = 5000;

type Api = Pick<typeof ipc.issues, 'list' | 'move' | 'start' | 'starts'>;
type MayCreate = (repo: string, labels: string[]) => Promise<boolean>;

const askForLabels: MayCreate = (repo, labels) =>
	confirm(
		`Rook keeps a card's column as a label on the issue. ${repo} does not have ${labels.join(', ')} yet. Create them there?`,
		{ title: 'New labels', okLabel: 'Create labels', cancelLabel: 'Cancel' },
	);

export class IssueBoard {
	/** As the core has it. `null` until the first read. */
	list = $state.raw<IssueList | null>(null);
	loading = $state(false);
	loadError = $state('');
	now = $state(Date.now());
	/** Cards whose move is being saved. */
	readonly trips = new SvelteMap<string, IssueTrip>();
	/** Why a card went back, or why no chat started. */
	readonly problems = new SvelteMap<string, string>();

	readonly issues = $derived(arrange(this.list?.issues ?? [], this.trips));

	/** Counts what was asked. An answer from before a change is out of date. */
	#asked = 0;
	#changed = 0;

	constructor(
		private readonly api: Api,
		private readonly mayCreate: MayCreate,
	) {}

	/** Keeps the board up to date until the returned function is called. */
	attach(): () => void {
		this.problems.clear();
		const refresh = () => {
			if (!document.hidden) {
				void this.refresh();
			}
		};
		refresh();
		const timer = window.setInterval(refresh, REFRESH_MS);
		document.addEventListener('visibilitychange', refresh);
		return () => {
			window.clearInterval(timer);
			document.removeEventListener('visibilitychange', refresh);
		};
	}

	async refresh(whole = false): Promise<void> {
		if (this.loading && !whole) {
			return;
		}
		this.loading = true;
		const asked = ++this.#asked;
		try {
			const list = await this.api.list(whole);
			if (asked > this.#changed) {
				this.list = list;
			}
			this.loadError = '';
		} catch (err) {
			this.loadError = formatError(err);
		}
		this.now = Date.now();
		this.loading = false;
	}

	#take(list: IssueList): void {
		this.#changed = ++this.#asked;
		this.list = list;
	}

	find(key: string): IssueRow | undefined {
		return this.issues.find((row) => keyOf(row) === key);
	}

	/** Moves a card. It shows at once, and goes back when the server refuses. */
	move(key: string, column: IssueColumn, spot: IssueSpot = { kind: 'last' }): Promise<void> {
		return this.#travel(key, { column, spot }, (issue, createLabels) =>
			this.api.move({ repo: issue.repo, number: issue.number, column, spot, createLabels }),
		);
	}

	/** Starts a chat on an issue, which puts its card in Working. */
	start(key: string): Promise<void> {
		return this.#travel(key, { column: 'working', spot: { kind: 'first' } }, (issue, createLabels) =>
			this.api.start({ repo: issue.repo, number: issue.number, createLabels }),
		);
	}

	async #travel(
		key: string,
		trip: IssueTrip,
		save: (issue: IssueRow, createLabels: boolean) => Promise<IssueMove>,
	): Promise<void> {
		const issue = this.find(key);
		if (issue === undefined || this.trips.has(key)) {
			return;
		}
		this.problems.delete(key);
		this.trips.set(key, trip);
		try {
			let result = await save(issue, false);
			if (result.kind === 'needs_labels' && (await this.mayCreate(this.nameOf(issue.repo), result.labels))) {
				result = await save(issue, true);
				if (result.kind === 'needs_labels') {
					throw new Error(`The server still lacks ${result.labels.join(', ')}.`);
				}
			}
			if (result.kind === 'moved') {
				this.#take(result.list);
			}
		} catch (err) {
			this.problems.set(key, formatError(err));
			// A refused move can have got halfway.
			void this.refresh(true);
		}
		this.trips.delete(key);
	}

	/** A repository's `owner/name`. */
	nameOf(repo: string): string {
		return this.list?.repos.find((known) => known.id === repo)?.name ?? repo;
	}

	async setStarts(isOn: boolean, limit: number): Promise<void> {
		try {
			this.#take(await this.api.starts(isOn, limit));
		} catch (err) {
			this.loadError = formatError(err);
		}
	}
}

export const issueBoard = new IssueBoard(ipc.issues, askForLabels);
