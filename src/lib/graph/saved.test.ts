import { expect, test } from 'vitest';
import type { GraphChatUsage } from '../../../crates/moon-protocol/bindings/GraphChatUsage';
import { lookups, readingAvoided, shortCount } from './saved';

const usage: GraphChatUsage = {
	counts: {
		answered: 12,
		empty: 1,
		failed: 1,
		without_used_by: 0,
		answer_tokens: 3100,
		followed: 2,
		searches: 4,
		reads: 9,
	},
	named_tokens: 48_000,
	read_tokens: 9000,
};

test('what was read and what the answers cost are no saving', () => {
	expect(readingAvoided(usage)).toBe(35_900);
	expect(readingAvoided({ ...usage, read_tokens: 48_000 })).toBe(-3100);
	expect(lookups(usage)).toBe(14);
});

test('counts are short and never read as a thousand of the smaller unit', () => {
	expect([0, 870, 999, 1000, 3100, 9940, 9960, 35_900, 999_400, 999_600, 1_200_000].map(shortCount)).toEqual([
		'0',
		'870',
		'999',
		'1.0k',
		'3.1k',
		'9.9k',
		'10k',
		'36k',
		'999k',
		'1.0M',
		'1.2M',
	]);
});
