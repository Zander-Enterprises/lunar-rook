import { describe, expect, it } from 'vitest';

import { DictatedText, type Edit } from './dictatedText';

/** A draft with a dictation at the `|` in it, and the owner typing around it. */
function setup(marked: string) {
	const at = marked.indexOf('|');
	let draft = marked.replace('|', '');
	const text = new DictatedText(draft, at);
	const apply = ({ from, to, text: added }: Edit) => {
		draft = draft.slice(0, from) + added + draft.slice(to);
	};
	return {
		text,
		draft: () => draft,
		say: (settled: string, tail = '') => {
			const edit = text.revise({ settled, tail });
			if (edit !== null) {
				apply(edit);
			}
			return edit;
		},
		/** Replace the first `old` by `added`, as the owner would. */
		type: (old: string, added: string) => {
			const from = draft.indexOf(old);
			apply({ from, to: from + old.length, text: added, caret: 0 });
			return text.sync(draft, from + added.length);
		},
		remove: () => {
			text.remove().forEach(apply);
		},
	};
}

describe('DictatedText', () => {
	it('puts words at the caret with the spaces they need', () => {
		const middle = setup('before|after');
		expect(middle.say('', 'one')).toEqual({ from: 6, to: 6, text: ' one ', caret: 10 });
		expect(middle.draft()).toBe('before one after');

		const empty = setup('|');
		empty.say('', 'one');
		expect(empty.draft()).toBe('one');

		const spaced = setup('before |.');
		spaced.say('', 'one');
		expect(spaced.draft()).toBe('before one.');
	});

	it('changes only the unfinished words, and only from where they differ', () => {
		const { say, draft } = setup('typed|');
		say('', 'check the zero gates');
		expect(say('', 'check the zero case')).toEqual({ from: 21, to: 26, text: 'case', caret: 25 });
		say('Check the zero case.', 'then');
		say('Check the zero case.', 'then stop');
		say('Check the zero case. Then stop.');
		expect(draft()).toBe('typed Check the zero case. Then stop.');
		expect(say('Check the zero case. Then stop.')).toBeNull();
	});

	it('keeps what the owner types before and after the words', () => {
		const { say, type, draft } = setup('typed|');
		say('', 'one');
		expect(type('typed', 'I typed')).toBe(true);
		expect(type('one', 'one and mine')).toBe(true);

		const after = setup('typed| end');
		after.say('', 'one');
		expect(after.type(' end', ' END')).toBe(true);
		after.say('One.', 'two');
		expect(after.draft()).toBe('typed One. two END');
		expect(draft()).toBe('I typed one and mine');
	});

	it('goes on after text typed at the caret before the first word', () => {
		const { say, draft, type } = setup('a|');
		expect(type('a', 'a b')).toBe(true);
		say('', 'one');
		expect(draft()).toBe('a b one');
	});

	it('leaves settled words alone once the owner has corrected them', () => {
		const { say, type, draft } = setup('|');
		say('Check the zero case.', 'then');
		expect(type('zero', 'first')).toBe(true);
		say('Check the zero case. Then stop.', 'now');
		expect(draft()).toBe('Check the first case. Then stop. now');
	});

	it('never changes unfinished words that the owner changed', () => {
		const { say, type, draft } = setup('|');
		say('Settled.', 'then sotp');
		expect(type('sotp', 'stop')).toBe(false);
		expect(say('Settled. Then something else.')).toBeNull();
		expect(draft()).toBe('Settled. then stop');
	});

	it('takes out the dictated words and nothing else', () => {
		const { say, type, draft, remove } = setup('before|after');
		say('One two three.', 'four');
		type('two', 'MINE');
		type('before', 'Before');
		type('after', 'after that');
		remove();
		expect(draft()).toBe('BeforeMINEafter that');
	});

	it('tells a repeated letter typed before the words from one typed in them', () => {
		const { text, say } = setup('o|');
		say('', 'oo');
		// "o oo" becomes "oo oo": the caret says that the first word grew.
		expect(text.sync('oo oo', 2)).toBe(true);
		expect(text.revise({ settled: '', tail: 'oops' })).toMatchObject({ from: 5, to: 5, text: 'ps' });
	});

	it('forgets words that turned out to be nothing', () => {
		const { say, draft } = setup('typed|');
		say('', 'Thank you.');
		say('');
		expect(draft()).toBe('typed');
	});

	it('does not land inside a word that is being typed', () => {
		const { say, type, draft } = setup('|');
		type('', 'Hel');
		expect(say('', 'one')).toMatchObject({ text: ' one', caret: 3 });
		type('Hel', 'Hello');
		say('One.', 'two');
		expect(draft()).toBe('Hello One. two');
	});

	it('tells what the app adds around the words from a change to them', () => {
		const { text, say } = setup('|');
		say('', 'hello world');
		expect(text.sync('NOTE\n\nhello world')).toBe(true);
		expect(text.sync('NOTE\n\nhello world and word')).toBe(true);
		expect(text.revise({ settled: '', tail: 'hello words' })).toMatchObject({ from: 15, to: 17, text: 'ds' });
		expect(text.remove()).toMatchObject([{ from: 6, to: 17 }]);
	});

	it('counts letters typed against the last unfinished word as a change to it', () => {
		const plural = setup('|');
		plural.say('', 'check the case');
		expect(plural.type('case', 'cases')).toBe(false);
		expect(plural.say('Check the case, then stop.')).toBeNull();
		expect(plural.draft()).toBe('check the cases');

		const joined = setup('|next');
		joined.say('', 'one');
		expect(joined.type('one next', 'onenext')).toBe(false);

		// A new word after it is the owner's own, one letter at a time.
		const apart = setup('|');
		apart.say('', 'one');
		expect(apart.type('one', 'one ')).toBe(true);
		expect(apart.type('one ', 'one m')).toBe(true);
		apart.say('', 'one two');
		expect(apart.draft()).toBe('one two m');
	});

	it('takes both spaces back when the words turned out to be nothing', () => {
		const { say, draft } = setup('before|after');
		say('', 'Thank you.');
		say('');
		expect(draft()).toBe('beforeafter');
		say('', 'one');
		expect(draft()).toBe('before one after');
	});
});
