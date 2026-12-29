// Fetch the newest build that the server made of a branch, and put it where
// `bun run build:bin` would: in `target/release`, for `bun run install:app`.
//
// Usage: node scripts/fetch-app.mjs [branch, or else main]

import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const NAME = 'rook-ide-linux';
const branch = process.argv[2] ?? 'main';
const root = dirname(dirname(fileURLToPath(import.meta.url)));
const target = join(root, 'target/release');

const settings = join(process.env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'forgejo');
const read = (name) => readFileSync(join(settings, name), 'utf8').trim();
const server = read('url').replace(/\/$/, '');
const headers = { Authorization: `token ${read('token')}` };

/** `git@host:owner/name.git` and the like, as `owner/name`. */
const origin = execFileSync('git', ['remote', 'get-url', 'origin'], { cwd: root, encoding: 'utf8' }).trim();
const repository = origin
	.replace(/\.git$/, '')
	.split(/[/:]/)
	.slice(-2)
	.join('/');

async function get(path) {
	const answer = await fetch(`${server}/api/v1/repos/${repository}/actions/${path}`, { headers });
	if (!answer.ok) {
		throw new Error(`${path}: the server answered ${answer.status}`);
	}
	return answer;
}

/** The builds that are done, the newest first, with what each is of. */
async function builds() {
	const artifacts = await (await get('artifacts')).json();
	const list = Array.isArray(artifacts) ? artifacts : artifacts.artifacts;
	return list.filter((made) => made.name === NAME && !made.expired).toSorted((one, other) => other.id - one.id);
}

for (const made of await builds()) {
	const run = await (await get(`runs/${made.run_id}`)).json();
	if (run.prettyref !== branch || run.status !== 'success') {
		continue;
	}
	const folder = mkdtempSync(join(tmpdir(), 'rook-ide-'));
	try {
		const zip = join(folder, 'build.zip');
		writeFileSync(zip, Buffer.from(await (await get(`artifacts/${made.id}/zip`)).arrayBuffer()));
		execFileSync('unzip', ['-q', zip, '-d', folder]);
		mkdirSync(target, { recursive: true });
		rmSync(join(target, 'companion'), { recursive: true, force: true });
		execFileSync('tar', ['--zstd', '-xf', join(folder, `${NAME}.tar.zst`), '-C', target]);
	} finally {
		rmSync(folder, { recursive: true });
	}
	console.log(`Fetched ${branch} at ${readFileSync(join(target, 'COMMIT'), 'utf8').trim()} into ${target}`);
	process.exit(0);
}
console.error(`The server has no finished build of ${branch}.`);
process.exit(1);
