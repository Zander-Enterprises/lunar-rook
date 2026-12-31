// Which media files the chat shows for a turn (ADR 0181, ADR 0185).
// Mirrors desktop `src/lib/turnMedia.ts`; only the row shapes differ.

import type { TranscriptRow } from './app.svelte';

export type MediaKind = 'image' | 'video' | 'audio';

const KINDS: Record<MediaKind, readonly string[]> = {
	image: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'avif', 'bmp'],
	video: ['mp4', 'm4v', 'webm', 'mov'],
	audio: ['mp3', 'wav', 'ogg', 'oga', 'opus', 'm4a', 'flac'],
};

/** Build output and dependencies hold pictures nobody asked for. */
const SKIPPED_FOLDERS = new Set(['node_modules', 'target', '.git', '.venv']);

/** The most files one turn shows. */
const MAX_SHOWN = 12;
/** The most named paths one turn looks up. */
const MAX_LOOKUPS = 60;
/** File times are coarser than message times on some file systems. */
const SLACK_MS = 2000;

/** One user message and everything that answered it. */
export type Turn = {
	rows: TranscriptRow[];
	/** `null` when the loaded history starts mid-turn. */
	startedAt: number | null;
	/** When the next turn started; `null` for the latest one. */
	endsAt: number | null;
};

export type Candidates = {
	/** Paths a successful `write_file` / `edit_file` wrote. */
	written: string[];
	/** Paths the turn names; each still has to prove it changed. */
	named: string[];
	/** Paths a reply already shows with `![](path)`. */
	embedded: string[];
};

export type Lookup = { kind: 'file'; path: string; modifiedMs: number } | { kind: 'missing' } | { kind: 'outside' };

export type TurnFile = {
	path: string;
	kind: MediaKind;
	state: 'ready' | 'missing' | 'outside';
	modifiedMs: number;
};

export function mediaKind(path: string): MediaKind | null {
	const extension = path.slice(path.lastIndexOf('.') + 1).toLowerCase();
	const kinds: MediaKind[] = ['image', 'video', 'audio'];
	return kinds.find((kind) => path.includes('.') && KINDS[kind].includes(extension)) ?? null;
}

export function fileName(path: string): string {
	return path.split('/').pop() || path;
}

/** Cut the transcript at each delivered user message. */
export function splitTurns(rows: readonly TranscriptRow[]): Turn[] {
	const turns: Turn[] = [];
	for (const row of rows) {
		const startsTurn = row.kind === 'user' && !row.queued;
		const current = turns.at(-1);
		if (current !== undefined && !startsTurn) {
			current.rows.push(row);
			continue;
		}
		const startedAt = startsTurn ? (row.at ?? null) : null;
		if (current !== undefined) {
			current.endsAt = startedAt;
		}
		turns.push({ rows: [row], startedAt, endsAt: null });
	}
	return turns;
}

/** The paths a turn wrote, named and embedded, before any file is looked at. */
export function turnCandidates(turn: Turn, root: string): Candidates {
	const written = new Set<string>();
	const named = new Set<string>();
	const embedded = new Set<string>();
	const folders = new Set<string>();
	const name = (text: string) => mediaPaths(text, root).forEach((path) => named.add(path));

	for (const row of turn.rows) {
		if (row.kind === 'assistant') {
			embeddedPaths(row.text).forEach((path) => embedded.add(path));
			name(row.text);
			continue;
		}
		// A result with `images` is already drawn under its tool row.
		if (row.kind !== 'tool' || row.status !== 'done' || row.images.length > 0) {
			continue;
		}
		// The phone keeps arguments and results as text.
		const args = parsed(row.args);
		if (row.name === 'write_file' || row.name === 'edit_file') {
			const path = field(args, 'path');
			if (typeof path === 'string' && mediaKind(path) !== null) {
				written.add(path);
			}
			continue;
		}
		for (const text of [...stringsIn(args), ...stringsIn(parsed(row.result))]) {
			enteredFolders(text).forEach((folder) => folders.add(folder));
			name(text);
		}
	}
	return {
		written: [...written].filter(isShowable),
		named: joinFolders([...named], [...folders]).filter((path) => isShowable(path) && !written.has(path)),
		embedded: [...embedded],
	};
}

/**
 * The files to show under a turn. A written file shows even when it is gone
 * or outside the workspace; a named one only when it changed during the turn.
 * Relative paths are read from `base` (the chat's worktree, or `''`).
 */
export async function turnMedia(
	turn: Turn,
	root: string,
	base: string,
	lookUp: (path: string) => Promise<Lookup>,
): Promise<TurnFile[]> {
	const { written, named, embedded } = turnCandidates(turn, root);
	const at = (path: string) => (base === '' || path.startsWith('/') ? path : `${base}/${path}`);
	const find = (paths: string[]) =>
		Promise.all(paths.map(async (path) => ({ path: at(path), found: await lookUp(at(path)) })));
	const [writes, names, embeds] = await Promise.all([find(written), find(named.slice(0, MAX_LOOKUPS)), find(embedded)]);

	const shown = new Set(embeds.map(({ path, found }) => (found.kind === 'file' ? found.path : path)));
	const files: TurnFile[] = [];
	const add = (path: string, state: TurnFile['state'], modifiedMs: number) => {
		const kind = mediaKind(path);
		if (kind === null || shown.has(path) || files.length === MAX_SHOWN) {
			return;
		}
		shown.add(path);
		files.push({ path, kind, state, modifiedMs });
	};
	for (const { path, found } of writes) {
		if (found.kind !== 'file') {
			add(path, found.kind, 0);
		} else if (!changedAfterTurn(turn, found.modifiedMs)) {
			add(found.path, 'ready', found.modifiedMs);
		}
	}
	for (const { found } of names) {
		if (found.kind === 'file' && changedDuringTurn(turn, found.modifiedMs)) {
			add(found.path, 'ready', found.modifiedMs);
		}
	}
	return files;
}

/** A later turn rewrote it, so it shows there instead. */
function changedAfterTurn(turn: Turn, modifiedMs: number): boolean {
	return turn.endsAt !== null && modifiedMs >= turn.endsAt;
}

function changedDuringTurn(turn: Turn, modifiedMs: number): boolean {
	return turn.startedAt !== null && modifiedMs >= turn.startedAt - SLACK_MS && !changedAfterTurn(turn, modifiedMs);
}

function isShowable(path: string): boolean {
	return !path.split('/').some((part) => SKIPPED_FOLDERS.has(part));
}

/** Media paths in a piece of text. A path with spaces is found where it is
 *  quoted, on a line of its own or inside `root`. */
export function mediaPaths(text: string, root: string): string[] {
	const local = root === '' ? text : text.replaceAll(`${root}/`, './');
	const quoted = [...local.matchAll(/"([^"\n]+)"|'([^'\n]+)'|`([^`\n]+)`/g)].map(
		(match) => match[1] ?? match[2] ?? match[3] ?? '',
	);
	// A whole line is one path only when it starts like one.
	const lines = local.split('\n').filter((line) => /^\s*\.?\//.test(line));
	const words = local.split(/[\s"'`()[\]{}<>|,;=:]+/);
	const paths = [...quoted, ...lines, ...words]
		.map((piece) =>
			piece
				.trim()
				.replace(/\.+$/, '')
				.replace(/^(\.\/)+/, ''),
		)
		// Globs, and what splitting leaves of a web address, are not files.
		.filter((path) => path.length < 1024 && !path.startsWith('//') && !/[*?]|:\/\//.test(path))
		.filter((path) => mediaKind(path) !== null);
	return [...new Set(paths)];
}

/** Local paths a reply draws itself; code spans and fences draw nothing. */
function embeddedPaths(reply: string): string[] {
	const prose = reply.replace(/```[\s\S]*?(```|$)|`[^`\n]*`/g, '');
	const targets = [...prose.matchAll(/!\[[^\]]*\]\(\s*(?:<([^>]+)>|([^)\s]+))/g)];
	return targets
		.map((match) => localMediaPath(match[1] ?? match[2] ?? ''))
		.filter((path): path is string => path !== null && mediaKind(path) !== null);
}

/** The local path a markdown `src` names; `null` for a URL or bad encoding. */
export function localMediaPath(src: string): string | null {
	if (src === '' || src.startsWith('//') || URL.canParse(src)) {
		return null;
	}
	try {
		const path = decodeURIComponent((src.split('#')[0] ?? '').split('?')[0] ?? '').replace(/^\.\//, '');
		return path === '' ? null : path;
	} catch {
		return null;
	}
}

/** The folders a shell command changes into. */
function enteredFolders(command: string): string[] {
	return [...command.matchAll(/(?:^|[;&|(\n])\s*cd\s+(?:"([^"]+)"|'([^']+)'|([^\s;&|)]+))/g)]
		.map((match) => (match[1] ?? match[2] ?? match[3] ?? '').replace(/\/+$/, ''))
		.filter((folder) => folder !== '' && folder !== '.' && folder !== '-');
}

/** Relative paths are also tried in each folder a command went into. */
function joinFolders(paths: string[], folders: string[]): string[] {
	const joined = paths.flatMap((path) =>
		path.startsWith('/') ? [path] : [path, ...folders.map((folder) => `${folder}/${path}`)],
	);
	return [...new Set(joined)];
}

/** The JSON a row's text holds, or the text itself. */
function parsed(text: string): unknown {
	try {
		const value: unknown = JSON.parse(text);
		return value;
	} catch {
		return text;
	}
}

function stringsIn(value: unknown): string[] {
	if (typeof value === 'string') {
		return [value];
	}
	if (typeof value !== 'object' || value === null) {
		return [];
	}
	return Object.values(value).flatMap(stringsIn);
}

function field(value: unknown, key: string): unknown {
	if (typeof value !== 'object' || value === null) {
		return undefined;
	}
	const entry: unknown = Reflect.get(value, key);
	return entry;
}
