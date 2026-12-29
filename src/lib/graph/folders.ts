// The folders that give the dots of the code graph their colors.

export type Folder = { path: string; count: number };

const folderAt = (file: string, below: string): string => {
	const rest = file.slice(below.length).split('/');
	return rest.length > 1 ? `${below}${rest[0] ?? ''}/` : below;
};

/** At most `most` folders that hold all of `files`, the largest first. Starts
 *  at the top and opens the largest one as long as there is room, so that a
 *  project with everything in `src/` still gets several. */
export function mainFolders(files: readonly string[], most: number): Folder[] {
	let folders = new Map<string, string[]>([['', [...files]]]);
	const whole = new Set<string>();
	for (;;) {
		const open = [...folders].filter(([path]) => !whole.has(path));
		const largest = open.toSorted((one, other) => other[1].length - one[1].length)[0];
		if (largest === undefined) {
			break;
		}
		const [path, inside] = largest;
		const parts = new Map<string, string[]>();
		for (const file of inside) {
			const part = folderAt(file, path);
			parts.set(part, [...(parts.get(part) ?? []), file]);
		}
		const isDivided = parts.size > 1 || !parts.has(path);
		if (!isDivided || folders.size - 1 + parts.size > most) {
			whole.add(path);
			continue;
		}
		folders = new Map([...folders].filter(([other]) => other !== path));
		for (const [part, held] of parts) {
			folders.set(part, held);
		}
		// Its own files, which no folder below it holds.
		whole.add(path);
	}
	return [...folders]
		.map(([path, inside]) => ({ path, count: inside.length }))
		.toSorted((one, other) => other.count - one.count || one.path.localeCompare(other.path));
}

/** The place in `folders` of the one that holds `file`: the closest. */
export function folderOf(file: string, folders: readonly Folder[]): number {
	let found = 0;
	let longest = -1;
	folders.forEach(({ path }, at) => {
		if (file.startsWith(path) && path.length > longest) {
			longest = path.length;
			found = at;
		}
	});
	return found;
}
