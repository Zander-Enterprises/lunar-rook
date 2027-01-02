// Judges the runs of the code graph measurement and writes its report.

export const SIDES = ['with', 'without'];

const MEASURES = [
	['tokens', 'Tokens, all'],
	['uncached', 'Tokens, without cache reads'],
	['seconds', 'Seconds'],
	['reads', 'Files read'],
	['searches', 'Searches'],
	['commands', 'Shell commands'],
	['lookups', 'Graph lookups'],
];

/** The answer in a reply's last `ANSWER:` line. `null` without a usable one. */
export function readAnswer(reply) {
	const line = reply.split('\n').findLast((text) => text.includes('ANSWER:'));
	const list = line?.slice(line.indexOf('ANSWER:') + 'ANSWER:'.length).replace(/[`*]/g, '');
	try {
		const answer = JSON.parse(list);
		return Array.isArray(answer) && answer.every((item) => typeof item === 'string') ? answer : null;
	} catch {
		return null;
	}
}

/** What an answer lacks and what it has too much. Both empty is correct. */
export function compare(answer, expected) {
	const given = new Set(answer.map((item) => item.trim().replace(/^\.\//, '')));
	return {
		missing: expected.filter((item) => !given.has(item)),
		wrong: [...given].filter((item) => !expected.includes(item)),
	};
}

export function median(numbers) {
	const sorted = numbers.toSorted((one, other) => one - other);
	const middle = sorted.length >> 1;
	return sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

const isFinished = (run) => run.failure === null;
const shown = (number) => Math.round(number).toLocaleString('en-US');

function spread(runs, measure) {
	const numbers = runs.map((run) => run[measure]);
	if (numbers.length === 0) {
		return 'none';
	}
	return `${shown(median(numbers))} (${shown(Math.min(...numbers))} to ${shown(Math.max(...numbers))})`;
}

/** Medians closer than this part of each other count as the same. */
const TOO_CLOSE = 0.01;

/** In how many questions the graph's side had the lower median. */
export function wins(runs, measure) {
	const count = { fewer: 0, more: 0, same: 0 };
	for (const question of new Set(runs.map((run) => run.question))) {
		const [graph, none] = SIDES.map((side) =>
			runs
				.filter((run) => run.question === question && run.side === side && isFinished(run))
				.map((run) => run[measure]),
		);
		if (graph.length === 0 || none.length === 0) {
			continue;
		}
		const difference = median(graph) - median(none);
		if (Math.abs(difference) <= median(none) * TOO_CLOSE) {
			count.same += 1;
			continue;
		}
		count[difference < 0 ? 'fewer' : 'more'] += 1;
	}
	return count;
}

/** The result in plain words. A few questions more or less can be chance. */
export function verdict(runs) {
	const tokens = wins(runs, 'uncached');
	const compared = tokens.fewer + tokens.more + tokens.same;
	const [graph, none] = SIDES.map((side) => runs.filter((run) => run.side === side && run.isCorrect).length);
	if (compared < 5) {
		return 'Too few questions were compared to say whether the graph helps.';
	}
	const all = wins(runs, 'tokens');
	const isWorse = graph < none ? ' The graph gave fewer correct answers.' : '';
	const details = `Correct answers: ${graph} with the graph, ${none} without.${isWorse} With cache reads it used fewer tokens in ${all.fewer} questions and more in ${all.more}.`;
	if (tokens.fewer >= compared * 0.8 && all.fewer >= all.more) {
		return `The graph saved tokens, not counting cache reads, in ${tokens.fewer} of ${compared} questions. ${details}`;
	}
	if (tokens.more >= compared * 0.8) {
		return `The graph does not help: it cost more tokens, not counting cache reads, in ${tokens.more} of ${compared} questions. ${details}`;
	}
	return `The graph shows no clear saving: not counting cache reads, fewer tokens in ${tokens.fewer} of ${compared} questions, more in ${tokens.more}, about the same in ${tokens.same}. ${details}`;
}

function outcome(run) {
	if (!isFinished(run)) {
		return `failed: ${run.failure}`;
	}
	if (run.isCorrect) {
		return 'correct';
	}
	const parts = [
		['missing', run.missing],
		['wrong', run.wrong],
	];
	const said = parts.filter(([, items]) => items.length > 0).map(([label, items]) => `${label} ${items.join(', ')}`);
	return said.join('; ');
}

export function report(runs, about) {
	const bySide = SIDES.map((side) => runs.filter((run) => run.side === side));
	const finished = bySide.map((side) => side.filter(isFinished));
	const row = (...cells) => `| ${cells.join(' | ')} |`;
	return [
		'# What the code graph saves',
		'',
		verdict(runs),
		'',
		`Model \`${about.model}\`, commit \`${about.commit}\`, ${about.date}, ${runs.length} runs. Each number is the median, and the least and most in brackets, of the runs that finished.`,
		'',
		row('', 'With the graph', 'Without'),
		row('---', '---', '---'),
		row('Finished', ...bySide.map((side, at) => `${finished[at].length} of ${side.length}`)),
		row('Correct', ...bySide.map((side) => `${side.filter((run) => run.isCorrect).length} of ${side.length}`)),
		...MEASURES.map(([measure, label]) => row(label, ...finished.map((side) => spread(side, measure)))),
		'',
		'Files read and searches leave out what shell commands read and searched. Shell commands leave out those of sub-agents.',
		'',
		'## Every run',
		'',
		row('Question', 'Side', 'Tokens without cache reads', 'Seconds', 'Read', 'Commands', 'Lookups', 'Outcome'),
		row('---', '---', '---', '---', '---', '---', '---', '---'),
		...runs.map((run) =>
			row(
				run.question,
				run.side,
				shown(run.uncached),
				shown(run.seconds),
				run.reads,
				run.commands,
				run.lookups,
				outcome(run).replaceAll('|', '\\|').replaceAll('\n', ' '),
			),
		),
		'',
	].join('\n');
}
