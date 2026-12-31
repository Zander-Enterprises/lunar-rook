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
	expect(verdict(tenQuestions(9))).toContain('saved tokens in 9 of 10');
	expect(verdict(tenQuestions(9, { isCorrect: false }))).toContain('at the price of correct answers');
	expect(verdict(tenQuestions(1))).toContain('does not help');
	expect(verdict(tenQuestions(6))).toContain('no clear saving');
	expect(verdict(tenQuestions(9).slice(0, 4))).toContain('Too few');
});

test('a failed run stays in the report', () => {
	const runs = [...tenQuestions(9), run(1, 'with', 0, { failure: 'took | too long', isCorrect: false })];
	const text = report(runs, { model: 'm', commit: 'c', date: 'd' });
	expect(text).toContain('| Finished | 10 of 11 | 10 of 10 |');
	expect(text).toContain('failed: took \\| too long');
});

test('every question has its own id and a known answer', () => {
	expect(new Set(questions.questions.map((question) => question.id)).size).toBe(10);
	for (const { answer } of questions.questions) {
		expect(answer.length).toBeGreaterThan(0);
		expect(new Set(answer).size).toBe(answer.length);
	}
});
