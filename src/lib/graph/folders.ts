// The folders that give the dots of the code graph their colors.

export type Folder = { path: string; count: number };

/** At most `most` folders to sort `files` into, the largest first. Each file
 *  belongs to the closest one, and the empty path stands for the rest. */
export function mainFolders(files: readonly string[], most: number): Folder[] {
	const groups = new Map<string, readonly string[]>(files.length === 0 ? [] : [['', files]]);
	const whole = new Set<string>();
	while (groups.size < most) {
		// The largest gives its largest folder a color of its own.
		const open = [...groups].filter(([path]) => !whole.has(path));
		const largest = open.toSorted((one, other) => other[1].length - one[1].length)[0];
		if (largest === undefined) {
			break;
		}
		const [path, inside] = largest;
		const below = new Map<string, number>();
		for (const file of inside) {
			const [folder, ...rest] = file.slice(path.length).split('/');
			if (rest.length > 0) {
				const key = `${path}${folder ?? ''}/`;
				below.set(key, (below.get(key) ?? 0) + 1);
			}
		}
		const next = [...below].toSorted((one, other) => other[1] - one[1])[0]?.[0];
		if (next === undefined) {
			whole.add(path);
			continue;
		}
		const left = inside.filter((file) => !file.startsWith(next));
		groups.set(
			next,
			inside.filter((file) => file.startsWith(next)),
		);
		if (left.length === 0) {
			groups.delete(path);
		} else {
			groups.set(path, left);
		}
	}
	return [...groups]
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
