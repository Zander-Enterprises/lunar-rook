// Asks the same questions with and without the code graph, and reports what
// differs (issue #39). It uses the owner's Claude plan, so it asks first:
//
//   cargo build -p moon-remote
//   node scripts/measure-graph/run.mjs --only transcript-follow --times 1    try one question
//   node scripts/measure-graph/run.mjs                                       all, three times
//
// Each run is a new chat in a copy of the project, with the app's data apart
// from the user's. Runs are one at a time, so that none slows another down.

import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { createInterface as createPrompt } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { withoutSession } from './environment.mjs';
import { compare, readAnswer, report, SIDES } from './score.mjs';

const root = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const { commit, rules, questions } = JSON.parse(readFileSync(new URL('questions.json', import.meta.url), 'utf8'));
const LONGEST_RUN_MS = 10 * 60_000;
const LONGEST_INDEX_MS = 5 * 60_000;

const { values: options } = parseArgs({
	options: {
		model: { type: 'string', default: 'sonnet' },
		only: { type: 'string', multiple: true, default: [] },
		times: { type: 'string', default: '3' },
		out: { type: 'string', default: join(homedir(), '.cache/rook-measure', String(Date.now())) },
		// A model server to try the command with, without using the plan.
		server: { type: 'string' },
		'agreed-runs': { type: 'string' },
	},
});

/** Every run to make. The side that goes first changes, so that neither always
 *  finds the other's prompt in the provider's cache. */
function planned() {
	const unknown = options.only.filter((id) => !questions.some((question) => question.id === id));
	const times = Number(options.times);
	if (unknown.length > 0 || !Number.isInteger(times) || times < 1) {
		throw new Error(`no such question or count: ${unknown.join(', ') || options.times}`);
	}
	const chosen = questions.filter((question) => options.only.length === 0 || options.only.includes(question.id));
	return Array.from({ length: times }, (_, round) =>
		chosen.flatMap((question, at) => {
			const sides = (round + at) % 2 === 0 ? SIDES : SIDES.toReversed();
			return sides.map((side) => ({ question, side, name: `${question.id}-${side}-${round + 1}` }));
		}),
	)
		.flat()
		.map((run, at) => Object.assign(run, { workspace: `m${at + 1}` }));
}

/** The owner's yes, to exactly this number of runs. */
async function isAgreed(count) {
	const cost = options.server ? `on ${options.server}` : `on your Claude plan with the model "${options.model}"`;
	console.log(`${count} runs, one at a time, ${cost}. Results go to ${options.out}`);
	if (options['agreed-runs'] !== undefined) {
		return Number(options['agreed-runs']) === count;
	}
	if (!process.stdin.isTTY) {
		return false;
	}
	const prompt = createPrompt({ input: process.stdin, output: process.stdout });
	const said = await prompt.question(`Type ${count} to start: `);
	prompt.close();
	return said.trim() === String(count);
}

/** Runs a command to its end and gives what it printed. */
function finish(program, args, settings = {}) {
	return new Promise((resolve, reject) => {
		const child = spawn(program, args, { stdio: ['ignore', 'pipe', 'inherit'], ...settings });
		let printed = '';
		child.stdout.on('data', (data) => (printed += data));
		child.on('error', reject);
		child.on('close', (code) => (code === 0 ? resolve(printed) : reject(new Error(`${program} ended with ${code}`))));
	});
}

/** A copy of the project at the commit whose answers are known. */
async function makeProject(folder, side) {
	await finish('git', ['clone', '--quiet', '--shared', '--no-checkout', root, folder]);
	await finish('git', ['-C', folder, 'checkout', '--quiet', '--detach', commit]);
	if (side === 'without') {
		const file = join(folder, 'AGENTS.md');
		const lines = readFileSync(file, 'utf8').split('\n');
		writeFileSync(file, lines.filter((line) => !line.includes('`code_graph`')).join('\n'));
	}
}

/** The app's data, apart from the user's. The runs share it for the sake of
 *  Graphify, which is installed in it once and can't be moved. Chats, notes and
 *  indexes are each project's own, and every run has its own project. */
const appData = join(options.out, 'data');

function makeData() {
	for (const folder of [appData, join(options.out, 'secrets'), join(options.out, 'run')]) {
		mkdirSync(folder, { recursive: true, mode: 0o700 });
	}
}

function environment(side) {
	return {
		...withoutSession(process.env),
		XDG_DATA_HOME: appData,
		XDG_CONFIG_HOME: join(options.out, 'config'),
		XDG_RUNTIME_DIR: join(options.out, 'run'),
		MOON_SECRETS_DIR: join(options.out, 'secrets'),
		RUST_LOG: 'warn',
		ROOK_MEASURE_WITHOUT_GRAPH: side === 'without' ? '1' : '0',
	};
}

function chooseModel() {
	const file = join(options.out, 'config/moon-ide/state.json');
	const state = JSON.parse(readFileSync(file, 'utf8'));
	const provider = {
		id: 'measured',
		label: 'Measured',
		kind: options.server ? 'custom' : 'claude_code',
		base_url: options.server ?? 'claude',
		standard_model: options.model,
		cheap_model: options.model,
		has_api_key: false,
	};
	state.coder = { ...state.coder, active_provider: provider.id, providers: [provider] };
	writeFileSync(file, JSON.stringify(state));
}

/** Rook without a window, and one connection to it as a window makes. */
class Rook {
	#next = 1;
	#calls = new Map();
	onEvent = () => {};

	constructor(program, env, workspace, log) {
		this.server = spawn(program, ['serve', '--workspace', workspace], { env, stdio: ['ignore', 'pipe', 'pipe'] });
		for (const stream of [this.server.stdout, this.server.stderr]) {
			stream.on('data', (data) => writeFileSync(log, data, { flag: 'a' }));
		}
		this.connect = async (socket) => {
			while (!existsSync(socket)) {
				if (this.server.exitCode !== null) {
					throw new Error(`Rook did not start; see ${log}`);
				}
				await new Promise((resolve) => setTimeout(resolve, 100));
			}
			this.window = spawn(program, ['attach', '--workspace', workspace], { env, stdio: ['pipe', 'pipe', 'ignore'] });
			createInterface({ input: this.window.stdout }).on('line', (line) => this.#hear(JSON.parse(line)));
		};
	}

	#hear(frame) {
		if (frame.type === 'event') {
			this.onEvent(frame.event, frame.payload);
			return;
		}
		const call = this.#calls.get(frame.id);
		this.#calls.delete(frame.id);
		if (frame.type === 'error') {
			call?.reject(new Error(JSON.stringify(frame.error)));
			return;
		}
		call?.resolve(frame.result);
	}

	call(method, params = {}) {
		const id = this.#next++;
		return new Promise((resolve, reject) => {
			this.#calls.set(id, { resolve, reject });
			this.window.stdin.write(`${JSON.stringify({ type: 'call', id, method, params })}\n`);
		});
	}

	/** Ends only the two programs that this one started. */
	async close() {
		const ended = [this.window, this.server].filter((child) => child && child.exitCode === null);
		await Promise.all(
			ended.map((child) => {
				const closed = new Promise((resolve) => child.once('close', resolve));
				child.kill('SIGTERM');
				return closed;
			}),
		);
	}
}

function within(promise, ms, what) {
	let timer;
	const late = new Promise((_, reject) => {
		timer = setTimeout(() => reject(new Error(`${what} took longer than ${ms / 1000} seconds`)), ms);
	});
	return Promise.race([promise, late]).finally(() => clearTimeout(timer));
}

/** Sends the question and gathers the turn until it ends. */
async function ask(rook, session, text) {
	const seen = { replies: [], tokens: 0, uncached: 0, commands: 0 };
	const turn = new Promise((resolve, reject) => {
		rook.onEvent = (channel, payload) => {
			if (channel !== 'coder:event' || payload.session_id !== session) {
				return;
			}
			const event = payload.event;
			if (event.kind === 'assistant_message_end') {
				seen.replies.push(event.text);
			} else if (event.kind === 'token_usage' && event.source === 'provider') {
				// Rook also sends estimates of its own, which count nothing.
				seen.tokens += event.total_tokens;
				seen.uncached += event.total_tokens - event.cache_read_tokens;
			} else if (event.kind === 'tool_call' && event.name === 'bash') {
				seen.commands += 1;
			} else if (event.kind === 'tool_call' && event.name === 'ask_user') {
				reject(new Error('it asked the user something'));
			} else if (event.kind === 'error' || event.kind === 'aborted') {
				reject(new Error(event.message ?? 'the turn was stopped'));
			} else if (event.kind === 'turn_complete') {
				resolve();
			}
		};
	});
	const started = performance.now();
	await rook.call('coder_send', { text, images: [], sessionId: session });
	await within(turn, LONGEST_RUN_MS, 'the answer');
	return { ...seen, seconds: (performance.now() - started) / 1000 };
}

/** Where Rook listens for windows. The system allows a socket 107 bytes. */
function socketOf(workspace) {
	const socket = join(appData, 'moon-ide/workspaces', workspace, 'run/instance.sock');
	if (Buffer.byteLength(socket) > 107) {
		throw new Error(`choose a shorter folder with --out: ${socket}`);
	}
	return socket;
}

async function measure({ question, side, name, workspace }) {
	const home = join(options.out, name);
	const project = join(home, 'project');
	const env = environment(side);
	const program = join(root, 'target/debug/moon-remote');
	const socket = socketOf(workspace);
	mkdirSync(home, { recursive: true });
	await makeProject(project, side);
	await finish(program, ['workspace-add', '--name', workspace, '--folder', project], { env });
	chooseModel();

	const rook = new Rook(program, env, workspace, join(home, 'rook.log'));
	try {
		await rook.connect(socket);
		// Both sides wait for the index, so that its making slows neither.
		const graph = await within(rook.call('graph_files', { path: project }), LONGEST_INDEX_MS, 'the index');
		if (graph.obstacle !== null || graph.files.length === 0) {
			throw new Error(`no index: ${graph.obstacle ?? 'it is empty'}`);
		}
		const session = (await rook.call('coder_new_session')).id;
		const turn = await ask(rook, session, `${question.ask}\n\n${rules}`);
		const counts = await rook.call('graph_usage', { path: project });
		return { ...turn, counts };
	} finally {
		await rook.close();
		// Sixty copies of the project are more than is worth keeping.
		rmSync(project, { recursive: true });
	}
}

/** A run that fails is a result too, and is kept. */
async function measured(run) {
	const about = { question: run.question.id, side: run.side };
	const nothing = {
		tokens: 0,
		uncached: 0,
		seconds: 0,
		reads: 0,
		searches: 0,
		commands: 0,
		lookups: 0,
		missing: [],
		wrong: [],
	};
	try {
		const { counts, replies, tokens, uncached, seconds, commands } = await measure(run);
		const lookups = counts.answered + counts.empty + counts.failed;
		if (run.side === 'without' && lookups > 0) {
			throw new Error('it used the graph that was to be hidden');
		}
		const answer = readAnswer(replies.at(-1) ?? '');
		const { missing, wrong } = compare(answer ?? [], run.question.answer);
		const isCorrect = answer !== null && missing.length === 0 && wrong.length === 0;
		const numbers = { tokens, uncached, seconds, reads: counts.reads, searches: counts.searches, commands, lookups };
		return { ...about, ...numbers, failure: null, isCorrect, missing, wrong, answer };
	} catch (err) {
		return { ...about, ...nothing, failure: err.message, isCorrect: false, answer: null };
	}
}

const runs = planned();
if (!(await isAgreed(runs.length))) {
	console.log('Nothing was started.');
	process.exit(1);
}
makeData();
const results = [];
for (const run of runs) {
	const result = await measured(run);
	results.push(result);
	const state = result.failure ?? (result.isCorrect ? 'correct' : 'not correct');
	console.log(`${results.length}/${runs.length} ${run.name}: ${state}, ${Math.round(result.seconds)} s`);
	// Written each time, so that stopping early keeps what there is.
	const about = { model: options.model, commit: commit.slice(0, 8), date: new Date().toISOString().slice(0, 10) };
	writeFileSync(join(options.out, 'results.json'), `${JSON.stringify({ about, results }, null, '\t')}\n`);
	writeFileSync(join(options.out, 'report.md'), report(results, about));
}
console.log(`Report: ${join(options.out, 'report.md')}`);
