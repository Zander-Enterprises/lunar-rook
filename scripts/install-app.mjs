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
import { execFileSync } from 'node:child_process';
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
const link = join(home, 'current');
mkdirSync(target, { recursive: true });
for (const part of PARTS) {
	const source = sourceOf(part);
	if (!source) {
		continue;
	}
	// Takes no extra space where the disk can share the files.
	cpSync(source, join(target, part), {
		recursive: true,
		verbatimSymlinks: true,
		mode: constants.COPYFILE_FICLONE,
	});
}
if (!existsSync(join(target, 'notes'))) {
	console.log('This install has no Notes screen: run `bun run stage:notes` before installing to add it.');
}

// Renamed over the old link, so there is always one.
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
addAssistantKey();
console.log(`Installed ${target}`);

/** Where a part comes from. Notes are staged apart from the build (ADR 0138), so a
 *  build without them keeps the current install's rather than losing the screen. */
function sourceOf(part) {
	const fresh = join(built, part);
	if (existsSync(fresh)) {
		return fresh;
	}
	const kept = join(link, part);
	return part === 'notes' && existsSync(kept) ? kept : null;
}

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

/** Super+R toggles the Rook popup (ADR 0165), on Omarchy's Hyprland. */
function addAssistantKey() {
	const command = `${join(link, 'moon-desktop')} --assistant`;
	const hypr = join(process.env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'hypr');
	const config = join(hypr, 'hyprland.lua');
	if (!existsSync(config) || !readFileSync(config, 'utf8').includes('default.hypr.omarchy')) {
		console.log(`No Omarchy Hyprland config: bind \`${command}\` to a key to open the Rook popup.`);
		return;
	}
	const ours = join(hypr, 'rook-ide.lua');
	if (!existsSync(ours) && isSuperRTaken()) {
		console.log(`Super+R is already bound: bind \`${command}\` to another key to open the Rook popup.`);
		return;
	}
	const bind = [
		"-- Written by Rook IDE's installer, and again on every install.",
		`o.bind("SUPER + R", "Rook assistant", ${JSON.stringify(command)})`,
		'',
		'-- Omarchy puts a titlebar on every floating window; the popup draws its own grip.',
		'if hl.plugin and hl.plugin.hyprbars then',
		'\thl.window_rule({ match = { class = "^moon-desktop$", title = "^Canopy$" }, ["hyprbars:no_bar"] = true })',
		'end',
	];
	writeFileSync(ours, `${bind.join('\n')}\n`);
	loadFromConfig(config);
	reportConfigErrors();
}

/** pcall keeps Hyprland starting if rook-ide.lua is later removed. */
function loadFromConfig(config) {
	const text = readFileSync(config, 'utf8');
	const load = 'pcall(require, "hypr.rook-ide") -- Rook IDE: Super+R opens the Rook popup';
	if (text.includes('"hypr.rook-ide"')) {
		return;
	}
	const after = 'require("hypr.bindings")\n';
	const updated = text.includes(after) ? text.replace(after, `${after}${load}\n`) : `${text.trimEnd()}\n${load}\n`;
	writeFileSync(config, updated);
}

/** A key the user already bound stays theirs. Outside Hyprland, nothing is bound yet. */
function isSuperRTaken() {
	const SUPER = 64;
	try {
		const binds = JSON.parse(execFileSync('hyprctl', ['binds', '-j'], { encoding: 'utf8' }));
		return binds.some((bind) => bind.modmask === SUPER && bind.key.toUpperCase() === 'R');
	} catch {
		return false;
	}
}

function reportConfigErrors() {
	try {
		execFileSync('hyprctl', ['reload'], { stdio: 'ignore' });
		const errors = execFileSync('hyprctl', ['configerrors'], { encoding: 'utf8' }).trim();
		if (errors) {
			console.error(`Hyprland reports config errors:\n${errors}`);
		}
	} catch {
		// Not inside a Hyprland session; the key works from the next login.
	}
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
