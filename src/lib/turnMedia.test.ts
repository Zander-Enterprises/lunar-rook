import { describe, expect, it } from 'vitest';

import type { CoderRow } from './coder.svelte';
import { mediaKind, mediaPaths, splitTurns, turnCandidates, turnMedia, type Lookup, type Turn } from './turnMedia';

const ROOT = '/home/me/my work/app';

function user(createdAt: number, queued = false): CoderRow {
	return { kind: 'user', id: `u${createdAt}`, text: 'go', images: [], queued, createdAt, fromCoordinator: false };
}

function reply(text: string): CoderRow {
	return { kind: 'assistant', id: `a${text}`, text, thinking: '', thinkingOpen: false, createdAt: 0 };
}

function tool(name: string, args: unknown, result: unknown = {}, isError = false): CoderRow {
	return {
		kind: 'tool',
		id: `t${name}${JSON.stringify(args)}`,
		name,
		args,
		result,
		hasResult: true,
		isError,
		startedAt: 0,
		durationMs: 0,
		bgStatus: null,
	};
}

const turnOf = (rows: CoderRow[], endsAt: number | null = null): Turn => ({ rows, startedAt: 10_000, endsAt });

/** A file system of `path: modified time`; `/tmp` is outside the project. */
function disk(files: Record<string, number>) {
	return async (path: string): Promise<Lookup> => {
		if (path.startsWith('/tmp/')) {
			return { kind: 'outside' };
		}
		const absolute = path.startsWith('/') ? path : `${ROOT}/${path}`;
		const modifiedMs = files[absolute.slice(ROOT.length + 1)];
		return modifiedMs === undefined ? { kind: 'missing' } : { kind: 'file', path: absolute, modifiedMs };
	};
}

async function shown(rows: CoderRow[], files: Record<string, number>, endsAt: number | null = null) {
	const found = await turnMedia(turnOf(rows, endsAt), ROOT, '', disk(files));
	return found.map((file) => [file.path.replace(`${ROOT}/`, ''), file.kind, file.state]);
}

describe('mediaKind', () => {
	it('knows pictures, videos and sound, and nothing that runs', () => {
		expect(mediaKind('/tmp/a.PNG')).toBe('image');
		expect(mediaKind('a.gif')).toBe('image');
		expect(mediaKind('out/my clip.mp4')).toBe('video');
		expect(mediaKind('voice.mp3')).toBe('audio');
		expect(mediaKind('page.html')).toBeNull();
		expect(mediaKind('png')).toBeNull();
	});
});

describe('mediaPaths', () => {
	it('finds paths however they are written, but not addresses or globs', () => {
		expect(mediaPaths('Saved to ./out/clip.mp4.', ROOT)).toContain('out/clip.mp4');
		expect(mediaPaths(`wrote ${ROOT}/out/a.png ok`, ROOT)).toEqual(['out/a.png']);
		expect(mediaPaths('cp x "My Pics/a b.png"', ROOT)).toContain('My Pics/a b.png');
		expect(mediaPaths('see https://e.com/a.png and *.png and main.rs', ROOT)).toEqual([]);
	});
});

describe('splitTurns', () => {
	it('cuts at each delivered user message and dates both ends', () => {
		const turns = splitTurns([reply('old'), user(1), reply('x'), user(2, true), user(3)]);
		expect(turns.map((turn) => [turn.startedAt, turn.endsAt, turn.rows.length])).toEqual([
			[null, 1, 1],
			[1, 3, 3],
			[3, null, 1],
		]);
	});
});

describe('turnCandidates', () => {
	it('ignores failed calls and results already drawn under their row', () => {
		const found = turnCandidates(
			turnOf([
				tool('write_file', { path: 'no.svg' }, {}, true),
				tool('bash', { cmd: 'x > no.png' }, {}, true),
				tool('mcp_call', {}, { path: 'shot.png', images: [] }),
				tool('bash', { cmd: 'ls node_modules/a/logo.png' }),
			]),
			ROOT,
		);
		expect(found).toEqual({ written: [], named: [], embedded: [] });
	});
});

describe('turnMedia', () => {
	it('shows what a command made, not what it only read', async () => {
		const rows = [tool('bash', { cmd: 'ffmpeg -i old.wav out.mp4' }, { stdout: 'read old.png' })];
		const files = { 'old.wav': 5, 'old.png': 5, 'out.mp4': 11_000 };
		expect(await shown(rows, files)).toEqual([['out.mp4', 'video', 'ready']]);
	});

	it('follows cd, and takes a file the reply names if it changed', async () => {
		const rows = [tool('bash', { cmd: 'cd render && ./make.sh' }), reply('Made tone.wav for you.')];
		expect(await shown(rows, { 'render/tone.wav': 11_000 })).toEqual([['render/tone.wav', 'audio', 'ready']]);
	});

	it('shows nothing for a file that is only mentioned', async () => {
		const rows = [reply('See logo.png and nowhere.gif and /tmp/x.png')];
		expect(await shown(rows, { 'logo.png': 5 })).toEqual([]);
	});

	it('leaves a file a later turn rewrote to that turn', async () => {
		const rows = [tool('write_file', { path: 'a.svg' }), tool('bash', { cmd: 'gen b.png' })];
		expect(await shown(rows, { 'a.svg': 30_000, 'b.png': 30_000 }, 20_000)).toEqual([]);
	});

	it('reports a written file that is missing or outside', async () => {
		const rows = [tool('write_file', { path: 'gone.svg' }), tool('write_file', { path: '/tmp/a.svg' })];
		expect(await shown(rows, {})).toEqual([
			['gone.svg', 'image', 'missing'],
			['/tmp/a.svg', 'image', 'outside'],
		]);
	});

	it('shows each file once, and none the reply already embeds', async () => {
		const rows = [
			tool('write_file', { path: 'a.svg' }),
			tool('bash', { cmd: `cat ${ROOT}/a.svg; make b.gif c.png` }, { stdout: './b.gif' }),
			reply('![c](./c.png) and `![b](b.gif)`'),
		];
		const files = { 'a.svg': 11_000, 'b.gif': 11_000, 'c.png': 11_000 };
		expect(await shown(rows, files)).toEqual([
			['a.svg', 'image', 'ready'],
			['b.gif', 'image', 'ready'],
		]);
	});

	it('looks in the chat worktree for relative paths', async () => {
		const found = await turnMedia(
			turnOf([tool('bash', { cmd: 'make a.png' })]),
			ROOT,
			`${ROOT}/.worktrees/x`,
			disk({ 'a.png': 11_000, '.worktrees/x/a.png': 11_000 }),
		);
		expect(found.map((file) => file.path)).toEqual([`${ROOT}/.worktrees/x/a.png`]);
	});

	it('attributes nothing by time when the turn start is not loaded', async () => {
		const turn: Turn = { rows: [tool('bash', { cmd: 'make a.png' })], startedAt: null, endsAt: null };
		expect(await turnMedia(turn, ROOT, '', disk({ 'a.png': 11_000 }))).toEqual([]);
	});
});
