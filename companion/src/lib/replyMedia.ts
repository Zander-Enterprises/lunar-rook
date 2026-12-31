// Which file a reply's `![](path)` means. Mirrors desktop `resolveCoderMedia`
// in `src/lib/markdown.ts`, without its reads from outside the workspace.

import { mediaKind, type Lookup, type TurnFile } from './turnMedia';

export async function findReplyMedia(
	path: string,
	base: string,
	lookUp: (path: string) => Promise<Lookup>,
): Promise<TurnFile> {
	const at = base === '' || path.startsWith('/') ? path : `${base}/${path}`;
	let found = await lookUp(at);
	// A leading `/` is also tried from the folder's root.
	if (found.kind !== 'file' && path.startsWith('/')) {
		const fromRoot = await lookUp(path.replace(/^\/+/, ''));
		found = fromRoot.kind === 'file' ? fromRoot : found;
	}
	const kind = mediaKind(path) ?? 'image';
	if (found.kind === 'file') {
		return { path: found.path, kind, state: 'ready', modifiedMs: found.modifiedMs };
	}
	return { path, kind, state: found.kind, modifiedMs: 0 };
}
