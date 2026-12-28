// Install the release build for this user, apart from the build folder, so
// building again never touches the copy that is running.
//
// Usage: bun run build:bin && bun run install:app
//
// Each install gets a folder of its own under ~/.local/lib/lunar-rook, and
// `current` points at the newest. A running copy keeps its own files; it is
// the next start that is new.

import {
	constants,
	cpSync,
	existsSync,
	mkdirSync,
	readdirSync,
	readlinkSync,
	renameSync,
	rmSync,
	symlinkSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const PARTS = ['moon-desktop', 'moon-bridge', 'bridge', 'companion', 'notes', 'LICENSE', 'NOTICE'];
/** Older installs kept beside the new one, for copies still running. */
const KEPT = 2;
const VERSION = /^\d{8}T\d{6}$/;

const built = join(dirname(dirname(fileURLToPath(import.meta.url))), 'target/release');
const home = join(homedir(), '.local/lib/lunar-rook');

if (!existsSync(join(built, 'moon-desktop'))) {
	console.error('Nothing to install. Run `bun run build:bin` first.');
	process.exit(1);
}

const version = new Date().toISOString().replace(/[-:]|\..*/g, '');
const target = join(home, version);
mkdirSync(target, { recursive: true });
for (const part of PARTS.filter((name) => existsSync(join(built, name)))) {
	// Takes no extra space where the disk can share the files.
	cpSync(join(built, part), join(target, part), {
		recursive: true,
		verbatimSymlinks: true,
		mode: constants.COPYFILE_FICLONE,
	});
}

// Renamed over the old link, so there is always one.
const link = join(home, 'current');
symlinkSync(version, `${link}.new`);
renameSync(`${link}.new`, link);

const inUse = versionsInUse();
const older = readdirSync(home)
	.filter((name) => VERSION.test(name) && name !== version)
	.toSorted()
	.toReversed();
for (const name of older.slice(KEPT).filter((old) => !inUse.has(old))) {
	rmSync(join(home, name), { recursive: true });
}
console.log(`Installed ${target}`);

/** Installs a running program was started from. */
function versionsInUse() {
	const found = new Set();
	for (const pid of readdirSync('/proc').filter((name) => /^\d+$/.test(name))) {
		try {
			const exe = readlinkSync(`/proc/${pid}/exe`);
			if (exe.startsWith(`${home}/`)) {
				found.add(exe.slice(home.length + 1).split('/')[0]);
			}
		} catch {
			// Another user's process, or one that just ended.
		}
	}
	return found;
}
