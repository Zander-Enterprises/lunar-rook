// Install the release build for this user, apart from the build folder, so
// building again never touches the copy that is running.
//
// Usage: bun run build:bin && bun run install:app
// A release has this script beside the program, and `install.sh` runs it.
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
	readFileSync,
	readlinkSync,
	renameSync,
	rmSync,
	symlinkSync,
	writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const PARTS = ['moon-desktop', 'moon-bridge', 'bridge', 'companion', 'notes', 'LICENSE', 'NOTICE'];
/** Older installs kept beside the new one, for copies still running. */
const KEPT = 2;
const VERSION = /^\d{8}T\d{6}$/;

const here = dirname(fileURLToPath(import.meta.url));
const isRelease = existsSync(join(here, 'moon-desktop'));
const built = isRelease ? here : join(dirname(here), 'target/release');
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
addToLauncher();
console.log(`Installed ${target}`);

/** Unless the user has an entry for it, whatever its name. */
function addToLauncher() {
	const program = join(link, 'moon-desktop');
	const share = process.env.XDG_DATA_HOME || join(homedir(), '.local/share');
	const entries = join(share, 'applications');
	mkdirSync(entries, { recursive: true });
	const isThere = readdirSync(entries)
		.filter((name) => name.endsWith('.desktop') && existsSync(join(entries, name)))
		.some((name) => readFileSync(join(entries, name), 'utf8').includes(program));
	if (!isRelease || isThere) {
		return;
	}
	const icons = join(share, 'icons/hicolor/256x256/apps');
	mkdirSync(icons, { recursive: true });
	cpSync(join(built, 'rook-ide.png'), join(icons, 'rook-ide.png'));
	const entry = [
		'[Desktop Entry]',
		'Type=Application',
		'Name=Rook IDE',
		`Exec="${program}"`,
		'Icon=rook-ide',
		'Terminal=false',
		'StartupWMClass=moon-desktop',
		'Categories=Development;IDE;',
	];
	writeFileSync(join(entries, 'rook-ide.desktop'), `${entry.join('\n')}\n`);
}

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
