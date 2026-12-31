// Fetches a turn's media over the bridge, one chunk at a time (ADR 0185).

/** Reply of `workspace_media_stat`; mirror of `MediaStat` in `crates/moon-protocol`. */
export type MediaStat =
	| { kind: 'file'; path: string; modified_ms: number; size: number }
	| { kind: 'missing' }
	| { kind: 'outside' };

/** Mirror of `MediaChunk` in `crates/moon-protocol`. `data` is `null` when the file is too large. */
export type MediaChunk = { size: number; modified_ms: number; data: string | null };

export type MediaSource = { kind: 'ready'; url: string } | { kind: 'too_large'; size: number };

type ReadChunk = (offset: number) => Promise<MediaChunk>;

const TYPES: Record<string, string> = {
	png: 'image/png',
	jpg: 'image/jpeg',
	jpeg: 'image/jpeg',
	gif: 'image/gif',
	webp: 'image/webp',
	svg: 'image/svg+xml',
	avif: 'image/avif',
	bmp: 'image/bmp',
	mp4: 'video/mp4',
	m4v: 'video/mp4',
	webm: 'video/webm',
	mov: 'video/quicktime',
	mp3: 'audio/mpeg',
	wav: 'audio/wav',
	ogg: 'audio/ogg',
	oga: 'audio/ogg',
	opus: 'audio/ogg',
	m4a: 'audio/mp4',
	flac: 'audio/flac',
};

/** Read a whole file and make a URL an `<img>` or player can show. */
export async function downloadMedia(path: string, readChunk: ReadChunk): Promise<MediaSource> {
	const first = await readChunk(0);
	if (first.data === null) {
		return { kind: 'too_large', size: first.size };
	}
	const parts = [decode(first.data)];
	let received = parts[0]?.length ?? 0;
	while (received < first.size) {
		const chunk = await readChunk(received);
		const bytes = nextBytes(first, chunk);
		parts.push(bytes);
		received += bytes.length;
	}
	return { kind: 'ready', url: urlFor(path, parts) };
}

/** A file rewritten mid-download would splice two files together. */
function nextBytes(first: MediaChunk, chunk: MediaChunk): Uint8Array<ArrayBuffer> {
	const changed = chunk.size !== first.size || chunk.modified_ms !== first.modified_ms;
	const bytes = changed || chunk.data === null ? null : decode(chunk.data);
	if (bytes === null || bytes.length === 0) {
		throw new Error('the file changed while it was loading');
	}
	return bytes;
}

function decode(data: string): Uint8Array<ArrayBuffer> {
	return Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
}

function urlFor(path: string, parts: Uint8Array<ArrayBuffer>[]): string {
	const type = TYPES[path.slice(path.lastIndexOf('.') + 1).toLowerCase()] ?? 'application/octet-stream';
	// A `blob:` SVG opened on its own would run scripts as the companion; a `data:` one can't.
	if (type !== 'image/svg+xml') {
		return URL.createObjectURL(new Blob(parts, { type }));
	}
	const binary = parts.map((part) => Array.from(part, (byte) => String.fromCharCode(byte)).join('')).join('');
	return `data:${type};base64,${btoa(binary)}`;
}

/** Downloaded media of the open chat. Downloads run one after another. */
export class MediaCache {
	#sources = new Map<string, MediaSource>();
	#loading = new Map<string, Promise<MediaSource>>();
	#queue: Promise<unknown> = Promise.resolve();
	#generation = 0;

	peek(key: string): MediaSource | null {
		return this.#sources.get(key) ?? null;
	}

	load(key: string, path: string, readChunk: ReadChunk): Promise<MediaSource> {
		const known = this.#sources.get(key);
		if (known !== undefined) {
			return Promise.resolve(known);
		}
		const running = this.#loading.get(key);
		if (running !== undefined) {
			return running;
		}
		const generation = this.#generation;
		const read: ReadChunk = (offset) => {
			this.#stopIfCleared(generation);
			return readChunk(offset);
		};
		const download = this.#queue.then(() => this.#run(generation, key, path, read));
		this.#queue = download.catch(() => {});
		this.#loading.set(key, download);
		return download;
	}

	// A finished or failed download is forgotten, so a failure can be tried again.
	async #run(generation: number, key: string, path: string, read: ReadChunk): Promise<MediaSource> {
		try {
			const source = await downloadMedia(path, read);
			this.#keep(generation, key, source);
			return source;
		} finally {
			if (generation === this.#generation) {
				this.#loading.delete(key);
			}
		}
	}

	clear(): void {
		this.#generation += 1;
		for (const source of this.#sources.values()) {
			release(source);
		}
		this.#sources.clear();
		this.#loading.clear();
		this.#queue = Promise.resolve();
	}

	#keep(generation: number, key: string, source: MediaSource): void {
		if (generation !== this.#generation) {
			release(source);
		}
		this.#stopIfCleared(generation);
		this.#sources.set(key, source);
	}

	#stopIfCleared(generation: number): void {
		if (generation !== this.#generation) {
			throw new Error('the chat was closed');
		}
	}
}

function release(source: MediaSource): void {
	if (source.kind === 'ready' && source.url.startsWith('blob:')) {
		URL.revokeObjectURL(source.url);
	}
}
