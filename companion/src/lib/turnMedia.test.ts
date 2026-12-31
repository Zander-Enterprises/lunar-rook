import { describe, expect, it } from 'vitest';
import type { TranscriptRow } from './app.svelte';
import { downloadMedia, MediaCache, type MediaChunk } from './mediaLoad';
import { findReplyMedia } from './replyMedia';
import { splitTurns, turnMedia, type Lookup } from './turnMedia';

function user(at: number): TranscriptRow {
	return { kind: 'user', id: `u${at}`, text: 'draw', queued: false, fromCoordinator: false, images: [], at };
}

function reply(text: string): TranscriptRow {
	return { kind: 'assistant', id: `a${text}`, text, thinking: '' };
}

function tool(name: string, args: object, result: object): TranscriptRow {
	return {
		kind: 'tool',
		id: `t${JSON.stringify(args)}`,
		name,
		args: JSON.stringify(args),
		result: JSON.stringify(result),
		images: [],
		status: 'done',
		bgStatus: null,
	};
}

/** A folder holding files with these modification times. */
function folder(times: Record<string, number>): (path: string) => Promise<Lookup> {
	return async (path) => {
		const modifiedMs = times[path];
		if (modifiedMs === undefined) {
			return { kind: 'missing' };
		}
		return { kind: 'file', path: `/project/${path}`, modifiedMs };
	};
}

async function shown(rows: TranscriptRow[], times: Record<string, number>): Promise<string[][]> {
	const turns = splitTurns(rows);
	const files = await Promise.all(turns.map((turn) => turnMedia(turn, '/project', '', folder(times))));
	return files.map((turn) => turn.map((file) => file.path));
}

describe('a turn’s media on the phone', () => {
	it('shows what a command and a write made, once each', async () => {
		const rows = [
			user(10_000),
			tool('bash', { command: 'render out.mp4' }, { stdout: 'wrote out.mp4' }),
			tool('write_file', { path: 'logo.svg' }, {}),
			reply('Made out.mp4 and logo.svg'),
		];
		expect(await shown(rows, { 'out.mp4': 11_000, 'logo.svg': 11_000 })).toEqual([
			['/project/logo.svg', '/project/out.mp4'],
		]);
	});

	it('leaves out files that were only read, and leaves a rewritten one to the later turn', async () => {
		const rows = [user(10_000), reply('Made chart.png from old.png'), user(20_000), reply('Redrew chart.png')];
		expect(await shown(rows, { 'chart.png': 21_000, 'old.png': 1_000 })).toEqual([[], ['/project/chart.png']]);
	});

	it('leaves out what the reply draws itself or a tool row already shows', async () => {
		const screenshot = tool('bash', { command: 'open seen.png' }, {});
		if (screenshot.kind === 'tool') {
			screenshot.images = [{ dataUrl: 'data:image/png;base64,AA==', mime: 'image/png' }];
		}
		const rows = [user(10_000), screenshot, reply('Here: ![a](made.png)')];
		expect(await shown(rows, { 'made.png': 11_000, 'seen.png': 11_000 })).toEqual([[]]);
	});

	it('looks for an embedded file from the worktree, then the folder root', async () => {
		const lookUp = folder({ 'tree/a.png': 1, 'b.png': 1 });
		expect(await findReplyMedia('a.png', 'tree', lookUp)).toMatchObject({ path: '/project/tree/a.png' });
		expect(await findReplyMedia('/b.png', 'tree', lookUp)).toMatchObject({ path: '/project/b.png' });
		expect(await findReplyMedia('gone.mp4', '', lookUp)).toMatchObject({ kind: 'video', state: 'missing' });
	});
});

/** A file served three bytes at a time. */
function served(text: string, modifiedAt: (offset: number) => number = () => 1) {
	return async (offset: number): Promise<MediaChunk> => ({
		size: text.length,
		modified_ms: modifiedAt(offset),
		data: btoa(text.slice(offset, offset + 3)),
	});
}

describe('fetching media on the phone', () => {
	it('joins the chunks of a file', async () => {
		const source = await downloadMedia('a.svg', served('<svg></svg>'));
		expect(source).toEqual({ kind: 'ready', url: `data:image/svg+xml;base64,${btoa('<svg></svg>')}` });
	});

	it('says when a file is too large', async () => {
		const source = await downloadMedia('a.mp4', async () => ({ size: 99, modified_ms: 1, data: null }));
		expect(source).toEqual({ kind: 'too_large', size: 99 });
	});

	it('refuses a file that changes while it loads', async () => {
		await expect(
			downloadMedia(
				'a.svg',
				served('abcdefgh', (offset) => offset),
			),
		).rejects.toThrow('changed');
	});

	it('fetches a file once, and again after a failure', async () => {
		const cache = new MediaCache();
		let calls = 0;
		const failing = async (): Promise<MediaChunk> => {
			calls += 1;
			throw new Error('offline');
		};
		await expect(cache.load('key', 'a.svg', failing)).rejects.toThrow('offline');
		await cache.load('key', 'a.svg', served('ab'));
		await cache.load('key', 'a.svg', failing);
		expect(calls).toBe(1);
		expect(cache.peek('key')?.kind).toBe('ready');
	});
});
