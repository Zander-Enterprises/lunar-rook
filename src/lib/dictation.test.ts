import { describe, expect, it, vi } from 'vitest';

vi.mock('./ipc', () => ({ ipc: { voice: {} } }));

import { Dictation, mergeWords, type DictationTarget, type Microphone } from './dictation.svelte';

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((yes, no) => {
		resolve = yes;
		reject = no;
	});
	return { promise, resolve, reject };
}

function setup() {
	const starting = deferred<void>();
	const stopping = deferred<string>();
	const mic = {
		start: vi.fn<Microphone['start']>(() => starting.promise),
		stop: vi.fn<Microphone['stop']>(() => stopping.promise),
		cancel: vi.fn<Microphone['cancel']>(async () => {}),
	};
	const chat = { draft: 'typed before' };
	const report = vi.fn<DictationTarget['report']>();
	const target: DictationTarget = {
		surface: 'panel',
		chat,
		add: (words) => {
			chat.draft = mergeWords(chat.draft, words);
		},
		report,
	};
	return { dictation: new Dictation(mic), mic, starting, stopping, chat, target, report };
}

describe('mergeWords', () => {
	it('keeps the draft and adds one space where needed', () => {
		expect(mergeWords('', 'hello')).toBe('hello');
		expect(mergeWords('fix this', 'please')).toBe('fix this please');
		expect(mergeWords('line\n', 'next')).toBe('line\nnext');
		expect(mergeWords('kept ', '')).toBe('kept ');
	});
});

describe('Dictation', () => {
	it('adds the words to the chat where it began, after what was typed meanwhile', async () => {
		const { dictation, starting, stopping, chat, target } = setup();
		const started = dictation.start(target);
		expect(dictation.phase).toBe('starting');
		starting.resolve();
		await started;
		expect(dictation.phase).toBe('recording');
		chat.draft += ' and during';
		const finished = dictation.finish();
		expect(dictation.phase).toBe('transcribing');
		stopping.resolve('spoken');
		await finished;
		expect(chat.draft).toBe('typed before and during spoken');
		expect(dictation.phase).toBe('idle');
		expect(dictation.target).toBeNull();
	});

	it('keeps the first target while one dictation is running', async () => {
		const { dictation, mic, starting, target } = setup();
		const started = dictation.start(target);
		const other: DictationTarget = { surface: 'popup', chat: {}, add: vi.fn(), report: vi.fn() };
		await dictation.start(other);
		expect(other.report).toHaveBeenCalled();
		expect(dictation.phaseFor('popup')).toBe('idle');
		starting.resolve();
		await started;
		expect(mic.start).toHaveBeenCalledTimes(1);
		expect(dictation.target?.chat).toBe(target.chat);
	});

	it('cancels while starting, once the microphone is up', async () => {
		const { dictation, mic, starting, target, report } = setup();
		const started = dictation.start(target);
		await dictation.cancel();
		expect(dictation.phase).toBe('cancelling');
		starting.resolve();
		await started;
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		expect(dictation.phase).toBe('idle');
		expect(report).not.toHaveBeenCalled();
	});

	it('cancels while recording', async () => {
		const { dictation, mic, starting, chat, target } = setup();
		starting.resolve();
		await dictation.start(target);
		await dictation.cancel();
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		expect(mic.stop).not.toHaveBeenCalled();
		expect(dictation.phase).toBe('idle');
		expect(chat.draft).toBe('typed before');
	});

	it('drops words that arrive after a cancel while transcribing', async () => {
		const { dictation, mic, starting, stopping, chat, target, report } = setup();
		starting.resolve();
		await dictation.start(target);
		const finished = dictation.finish();
		await dictation.cancel();
		expect(mic.cancel).toHaveBeenCalledTimes(1);
		expect(dictation.phase).toBe('cancelling');
		stopping.resolve('too late');
		await finished;
		expect(chat.draft).toBe('typed before');
		expect(dictation.phase).toBe('idle');
		expect(report).not.toHaveBeenCalled();
	});

	it('reports a failed start and returns to idle', async () => {
		const { dictation, starting, target, report } = setup();
		const started = dictation.start(target);
		starting.reject('no recorder found');
		await started;
		expect(report).toHaveBeenCalledWith("Couldn't start dictation: no recorder found");
		expect(dictation.phase).toBe('idle');
	});

	it('reports a failed or silent transcription without touching the draft', async () => {
		const failed = setup();
		failed.starting.resolve();
		await failed.dictation.start(failed.target);
		failed.stopping.reject('model missing');
		await failed.dictation.finish();
		expect(failed.report).toHaveBeenCalledWith('Dictation failed: model missing');
		expect(failed.chat.draft).toBe('typed before');
		expect(failed.dictation.phase).toBe('idle');

		const silent = setup();
		silent.starting.resolve();
		await silent.dictation.start(silent.target);
		silent.stopping.resolve('');
		await silent.dictation.finish();
		expect(silent.report).toHaveBeenCalledWith("Didn't hear anything.");
		expect(silent.chat.draft).toBe('typed before');
	});

	it('stops listening for a closing surface but lets a transcription land', async () => {
		const { dictation, mic, starting, stopping, chat, target } = setup();
		starting.resolve();
		await dictation.start(target);
		dictation.stopListening('popup');
		expect(mic.cancel).not.toHaveBeenCalled();
		const finished = dictation.finish();
		dictation.stopListening('panel');
		stopping.resolve('spoken');
		await finished;
		expect(chat.draft).toBe('typed before spoken');
	});
});
