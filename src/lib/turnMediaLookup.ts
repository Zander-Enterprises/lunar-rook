// Looks up a turn's file through the workspace's own file commands, so the
// chat sees only what the workspace may read.

import { ipc } from './ipc';
import type { Lookup } from './turnMedia';

export async function lookUpMedia(path: string, root: string): Promise<Lookup> {
	try {
		const [absolute, stat] = await Promise.all([ipc.fs.absolutePath(path), ipc.fs.stat(path)]);
		if (stat.kind !== 'file') {
			return { kind: 'missing' };
		}
		return { kind: 'file', path: absolute, modifiedMs: stat.mtime_ms ?? 0 };
	} catch (error) {
		return { kind: isOutside(path, root, String(error)) ? 'outside' : 'missing' };
	}
}

/** A file only the container has fails as missing, so the path decides too. */
function isOutside(path: string, root: string, error: string): boolean {
	return error.includes('escapes workspace root') || (path.startsWith('/') && !path.startsWith(`${root}/`));
}
