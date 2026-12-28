// Put the Trilium fork's built server next to the program, for the Notes
// screen (ADR 0138).
//
// Usage: node scripts/stage-notes.mjs [path to the fork] [--debug]
//
// The fork must be built with its own Node first; in its `apps/server`:
// `pnpm package`. It is not part of this repository: 290 MB, its own
// license (AGPL-3.0), and its own releases.

import { constants, cpSync, existsSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const args = process.argv.slice(2);
const profile = args.includes('--debug') ? 'debug' : 'release';
const fork = resolve(args.find((arg) => !arg.startsWith('--')) ?? join(homedir(), 'Documents/Projects/Trilium'));
const built = join(fork, 'apps/server/dist');
const target = join(dirname(dirname(fileURLToPath(import.meta.url))), 'target', profile, 'notes');

for (const needed of ['main.mjs', 'node/bin/node']) {
	if (!existsSync(join(built, needed))) {
		console.error(`${join(built, needed)} is missing. Build the fork first: pnpm package, in its apps/server.`);
		process.exit(1);
	}
}

rmSync(target, { recursive: true, force: true });
cpSync(built, target, {
	recursive: true,
	verbatimSymlinks: true,
	// Takes no extra space where the disk can share the files.
	mode: constants.COPYFILE_FICLONE,
	// Type declarations and tests are for building it, not for running it;
	// our own test run would pick the tests up.
	filter: (path) => !/\.d\.ts(\.map)?$|\.(spec|test)\.[cm]?[jt]sx?$|\.tsbuildinfo$/.test(path),
});
console.log(`Staged notes from ${built} into ${target}`);
