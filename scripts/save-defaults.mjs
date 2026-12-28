// Write the models that ship with the app, "Zan's Defaults" (ADR 0152), from
// this user's own settings. Run it before a release:
//
//   bun run save:defaults          show what would change
//   bun run save:defaults --write  and write it
//
// It takes models and the kind of account they run on: no names, ids or keys. A
// server on this PC or a private network is left out, since nobody else has it.
// A job that isn't set in the settings keeps what the file has.

import { readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const file = join(root, 'crates/moon-coder/zans-defaults.json');
const config = process.env.XDG_CONFIG_HOME || join(homedir(), '.config');

const { coder } = JSON.parse(readFileSync(join(config, 'moon-ide/state.json'), 'utf8'));
const before = readFileSync(file, 'utf8');
const shipped = JSON.parse(before);
const leftOut = new Set();

/** Whether anyone else could reach this address. */
function isPublic(url) {
	const { hostname, protocol } = new URL(url);
	const isName = /\.[a-z]{2,}$/.test(hostname);
	return protocol === 'https:' && isName && !/\.(local|internal|lan|home|test|ts\.net)$/.test(hostname);
}

/** A model by the kind of its account, or null where that is private. */
function named(account, model) {
	if (account === undefined || !model) {
		return null;
	}
	// OpenCode runs only with a server of the user's own.
	if (account.kind === 'open_code') {
		leftOut.add(model);
		return null;
	}
	if (account.kind !== 'custom') {
		return { account: account.kind, model };
	}
	if (!isPublic(account.base_url)) {
		leftOut.add(model);
		return null;
	}
	const { origin, pathname } = new URL(account.base_url);
	return { account: 'custom', address: origin + pathname, model };
}

function namedPick(pick) {
	const account = coder.providers.find((p) => pick?.provider.kind === 'user' && p.id === pick.provider.id);
	return named(account, pick?.model);
}

/** Without nulls, and each only once: two sign-ins of a kind are one here. */
function distinct(models) {
	const byText = new Map(models.filter((model) => model !== null).map((model) => [JSON.stringify(model), model]));
	return [...byText.values()];
}

const own = (coder.job_models ?? []).map(({ job, models }) => ({ job, models: distinct(models.map(namedPick)) }));
const models = distinct((coder.model_list ?? []).map(namedPick));
const smallJobs = distinct(coder.providers.map((account) => named(account, account.cheap_model)));
const active = coder.providers.find((account) => account.id === coder.active_provider);

const after = {
	name: shipped.name,
	models: models.length > 0 ? models : shipped.models,
	jobs: [...own, ...shipped.jobs.filter(({ job }) => !own.some((other) => other.job === job))],
	sub_agents: namedPick(active?.subagent_model) ?? shipped.sub_agents,
	small_jobs: smallJobs.length > 0 ? smallJobs : shipped.small_jobs,
};
const text = `${JSON.stringify(after, null, '\t')}\n`;

console.log(text);
if (leftOut.size > 0) {
	console.log(`Left out, only on this PC or its network: ${[...leftOut].join(', ')}`);
}
if (JSON.stringify(shipped) === JSON.stringify(after)) {
	console.log('Nothing changed.');
} else if (process.argv.includes('--write')) {
	writeFileSync(file, text);
	console.log(`Written to ${file}`);
} else {
	console.log('Not written. Add --write to write it.');
}
