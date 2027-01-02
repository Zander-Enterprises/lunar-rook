import { expect, test } from 'vitest';
import questions from './questions.json';
import { compare, median, readAnswer, report, verdict, wins } from './score.mjs';

const run = (question, side, uncached, change = {}) => ({
	question: `q${question}`,
	side,
	uncached,
	tokens: uncached * 2,
	seconds: 9,
	reads: 1,
	searches: 1,
	commands: 2,
	lookups: 0,
	failure: null,
	isCorrect: true,
	missing: [],
	wrong: [],
	...change,
});

/** Ten questions, of which the graph's side is cheaper in `cheaper`. */
function tenQuestions(cheaper, change) {
	const pair = (_, at) => [run(at, 'with', at < cheaper ? 50 : 150, change), run(at, 'without', 100)];
	return Array.from({ length: 10 }, pair).flat();
}

test('the answer is the last line that has one', () => {
	expect(readAnswer('ANSWER: ["old"]\nText.\n**ANSWER:** `["a.rs", "b.rs"]`')).toEqual(['a.rs', 'b.rs']);
	for (const reply of ['', 'a.rs', 'ANSWER: a.rs', 'ANSWER: {"a": 1}', 'ANSWER: [1]']) {
		expect(readAnswer(reply)).toBeNull();
	}
});

test('an answer is judged by what it lacks and what it has too much', () => {
	expect(compare(['./b.rs', 'a.rs', 'a.rs'], ['a.rs', 'b.rs'])).toEqual({ missing: [], wrong: [] });
	expect(compare(['a.rs', 'c.rs'], ['a.rs', 'b.rs'])).toEqual({ missing: ['b.rs'], wrong: ['c.rs'] });
});

test('questions are compared by their medians, without runs that failed', () => {
	expect(median([3, 1, 2])).toBe(2);
	expect(median([4, 1])).toBe(2.5);
	const runs = [run(1, 'with', 9), run(1, 'with', 1, { failure: 'timeout' }), run(1, 'without', 5)];
	expect(wins(runs, 'uncached')).toEqual({ fewer: 0, more: 1, same: 0 });
	expect(wins(runs.slice(0, 2), 'uncached')).toEqual({ fewer: 0, more: 0, same: 0 });
});

test('the verdict says plainly when the graph does not help', () => {
	expect(verdict(tenQuestions(9))).toContain('saved tokens, not counting cache reads, in 9 of 10');
	expect(verdict(tenQuestions(9, { isCorrect: false }))).toContain('fewer correct answers');
	expect(verdict(tenQuestions(1))).toContain('does not help');
	expect(verdict(tenQuestions(6))).toContain('no clear saving');
	expect(verdict(tenQuestions(9).slice(0, 4))).toContain('Too few');
});

test('a difference too small to mean something is no saving', () => {
	// The dry check of 2027-01-01 had 69,849 tokens with the graph and 69,850 without.
	const pair = (_, at) => [
		run(at, 'with', 69_849, { tokens: 219_192 }),
		run(at, 'without', 69_850, { tokens: 133_290 }),
	];
	const runs = Array.from({ length: 10 }, pair).flat();
	expect(wins(runs, 'uncached')).toEqual({ fewer: 0, more: 0, same: 10 });
	expect(verdict(runs)).toContain('no clear saving');
	expect(verdict(runs)).toContain('With cache reads it used fewer tokens in 0 questions and more in 10.');
});

test('two percent is a difference', () => {
	const runs = [run(1, 'with', 98), run(1, 'without', 100)];
	expect(wins(runs, 'uncached')).toEqual({ fewer: 1, more: 0, same: 0 });
});

test('exactly one percent is still the same', () => {
	const runs = [run(1, 'with', 99), run(1, 'without', 100), run(2, 'with', 101), run(2, 'without', 100)];
	expect(wins(runs, 'uncached')).toEqual({ fewer: 0, more: 0, same: 2 });
});

test('a side that used no tokens is the same only against none', () => {
	const runs = [run(1, 'with', 0), run(1, 'without', 0), run(2, 'with', 1), run(2, 'without', 0)];
	expect(wins(runs, 'uncached')).toEqual({ fewer: 0, more: 1, same: 1 });
});

test('an even number of runs is compared by the middle two', () => {
	const runs = [
		...[90, 96, 98, 200].map((uncached) => run(1, 'with', uncached)),
		...[100, 100].map((uncached) => run(1, 'without', uncached)),
	];
	expect(wins(runs, 'uncached')).toEqual({ fewer: 1, more: 0, same: 0 });
});

test('no saving is claimed when all tokens together were more', () => {
	const said = verdict(tenQuestions(10, { tokens: 900 }));
	expect(said).toContain('no clear saving');
	expect(said).not.toContain('saved tokens');
	// Two questions with more and eight the same are enough to withhold it.
	const few = Array.from({ length: 10 }, (_, at) => [
		run(at, 'with', 50, { tokens: at < 2 ? 900 : 200 }),
		run(at, 'without', 100, { tokens: 200 }),
	]).flat();
	expect(wins(few, 'tokens')).toEqual({ fewer: 0, more: 2, same: 8 });
	expect(verdict(few)).toContain('no clear saving');
});

test('fewer correct answers are said whatever the tokens were', () => {
	for (const cheaper of [1, 6, 10]) {
		expect(verdict(tenQuestions(cheaper, { isCorrect: false }))).toContain('fewer correct answers');
		expect(verdict(tenQuestions(cheaper))).not.toContain('fewer correct answers');
	}
});

test('a failed run stays in the report', () => {
	const runs = [...tenQuestions(9), run(1, 'with', 0, { failure: 'took | too long', isCorrect: false })];
	const text = report(runs, { model: 'm', commit: 'c', date: 'd' });
	expect(text).toContain('| Finished | 10 of 11 | 10 of 10 |');
	expect(text).toContain('failed: took \\| too long');
});

test('the report says that shell commands read files too', () => {
	const text = report(tenQuestions(9), { model: 'm', commit: 'c', date: 'd' });
	expect(text).toContain('| Shell commands | 2 (2 to 2) | 2 (2 to 2) |');
	expect(text).toContain('leave out what shell commands read');
	expect(text).toContain('| q0 | with | 50 | 9 | 1 | 2 | 0 | correct |');
});

test('every question has its own id and a known answer', () => {
	expect(new Set(questions.questions.map((question) => question.id)).size).toBe(10);
	for (const { answer } of questions.questions) {
		expect(answer.length).toBeGreaterThan(0);
		expect(new Set(answer).size).toBe(answer.length);
	}
});
