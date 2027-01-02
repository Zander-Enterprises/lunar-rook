// Live words in a draft that the owner edits meanwhile (ADR 0209).
import { describe, expect, it, vi } from 'vitest';

import type { LiveWords } from '../../crates/moon-protocol/bindings/LiveWords';

vi.mock('./ipc', () => ({ ipc: { voice: {} } }));

import { Dictation, type DictationTarget, type Microphone } from './dictation.svelte';

async function recording(before = '') {
	const chat = { draft: before, caret: before.length };
	let onWords: (words: LiveWords) => void = () => {};
	let onChange = () => {};
	let composing = false;
	let stopped: (words: string) => void = () => {};
	let failed: (reason: string) => void = () => {};
	const mic = {
		start: vi.fn<Microphone['start']>(async (handler) => {
			onWords = handler;
		}),
		stop: vi.fn<Microphone['stop']>(
			() =>
				new Promise((resolve, reject) => {
					stopped = resolve;
					failed = reject;
				}),
		),
		cancel: vi.fn<Microphone['cancel']>(async () => {}),
	};
	const report = vi.fn<DictationTarget['report']>();
	const dictation = new Dictation(mic);
	await dictation.start({
		surface: 'panel',
		chat,
		report,
		field: {
			read: () => chat.draft,
			caret: () => chat.caret,
			replace: ({ from, to, text }) => {
				chat.draft = chat.draft.slice(0, from) + text + chat.draft.slice(to);
			},
			composing: () => composing,
			watch: (handler) => {
				onChange = handler;
				return () => {
					onChange = () => {};
				};
			},
		},
	});
	return {
		chat,
		dictation,
		mic,
		report,
		hear: (settled: string, tail = '') => onWords({ settled, tail }),
		type: (old: string, added: string) => {
			const at = chat.draft.indexOf(old);
			chat.draft = chat.draft.replace(old, added);
			chat.caret = at + added.length;
			onChange();
		},
		compose: (value: boolean) => {
			composing = value;
			if (!value) {
				onChange();
			}
		},
		finish: async (words: string) => {
			const finished = dictation.finish();
			stopped(words);
			await finished;
		},
		fail: async (reason: string) => {
			const finished = dictation.finish();
			failed(reason);
			await finished;
		},
	};
}

describe('live words', () => {
	it('appear while recording, and stopping keeps them', async () => {
		const { chat, dictation, hear, finish } = await recording('typed');
		hear('', 'check the gates');
		expect(chat.draft).toBe('typed check the gates');
		hear('Check the case.', 'then');
		expect(chat.draft).toBe('typed Check the case. then');
		await finish('Check the case. Then stop.');
		expect(chat.draft).toBe('typed Check the case. Then stop.');
		expect(dictation.phase).toBe('idle');
	});

	it('leave alone what is typed meanwhile, also when cancelled', async () => {
		const { chat, dictation, mic, hear, type } = await recording('typed');
		hear('One two.', 'three');
		type('typed', 'I typed');
		type('two', 'TWO');
		hear('One two. Three.', 'four');
		expect(chat.draft).toBe('I typed One TWO. Three. four');
		await dictation.cancel();
		expect(chat.draft).toBe('I typedTWO');
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		expect(dictation.phase).toBe('idle');
		hear('One two. Three. Four.');
		expect(chat.draft).toBe('I typedTWO');
	});

	it('stop for good when the owner changes the unfinished ones', async () => {
		const { chat, dictation, mic, report, hear, type } = await recording();
		hear('Settled.', 'then sotp');
		type('sotp', 'stop');
		hear('Settled. Then something else.');
		await vi.waitFor(() => expect(dictation.phase).toBe('idle'));
		expect(chat.draft).toBe('Settled. then stop');
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		expect(report).toHaveBeenCalledWith('Dictation stopped, because you changed its last words.');
	});

	it('stop when the owner changes them while the last ones are worked out', async () => {
		const { chat, dictation, mic, hear, type } = await recording();
		hear('', 'then sotp');
		let stopped: (words: string) => void = () => {};
		mic.stop.mockImplementation(() => new Promise((resolve) => (stopped = resolve)));
		const finished = dictation.finish();
		type('sotp', 'stop');
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		stopped('Then something else.');
		await finished;
		expect(chat.draft).toBe('then stop');
		expect(dictation.phase).toBe('idle');
	});

	it('wait until a composed letter is done', async () => {
		const { chat, hear, compose } = await recording();
		hear('', 'one');
		compose(true);
		hear('', 'one two');
		expect(chat.draft).toBe('one');
		compose(false);
		expect(chat.draft).toBe('one two');
	});

	it('stay when the last pass fails, and say that they may be wrong', async () => {
		const { chat, report, hear, fail } = await recording();
		hear('One.', 'two');
		await fail('no model');
		expect(chat.draft).toBe('One. two');
		expect(report).toHaveBeenCalledWith('Dictation failed, but the words so far are kept: no model');
	});

	it('hold back only the message they are in', async () => {
		const { chat, dictation, report, finish } = await recording();
		expect(dictation.holds({})).toBe(false);
		expect(report).not.toHaveBeenCalled();
		expect(dictation.holds(chat)).toBe(true);
		expect(report).toHaveBeenCalledWith('Stop dictation before sending.');
		await finish('one');
		expect(dictation.holds(chat)).toBe(false);
	});

	it('stay in the draft when their surface goes away', async () => {
		const { chat, dictation, mic, hear } = await recording();
		hear('', 'one');
		dictation.stopListening('panel');
		expect(dictation.phase).toBe('transcribing');
		expect(mic.cancel).not.toHaveBeenCalled();
		expect(chat.draft).toBe('one');
	});

	it('go on when the app adds to the draft, and can still be cancelled', async () => {
		const { chat, dictation, report, hear } = await recording();
		hear('', 'one');
		chat.draft = `A later note\n\n${chat.draft}`;
		chat.caret = chat.draft.length;
		hear('', 'one two');
		expect(chat.draft).toBe('A later note\n\none two');
		await dictation.cancel();
		expect(chat.draft).toBe('A later note\n\n');
		expect(report).not.toHaveBeenCalled();
	});
});
