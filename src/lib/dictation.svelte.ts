// One dictation at a time, shared by every chat box's microphone (ADR 0182).
import { ipc } from './ipc';
import { formatError } from './protocol';

export type DictationPhase = 'idle' | 'starting' | 'recording' | 'transcribing' | 'cancelling';

export interface Microphone {
	start(): Promise<void>;
	stop(): Promise<string>;
	cancel(): Promise<void>;
}

/** Where the words go, fixed when recording starts. */
export interface DictationTarget {
	surface: 'panel' | 'popup' | 'sessions';
	chat: unknown;
	add: (words: string) => void;
	report: (message: string) => void;
}

/** Append dictated words to a draft, keeping what is already there. */
export function mergeWords(draft: string, words: string): string {
	if (words === '') {
		return draft;
	}
	if (draft === '' || /\s$/.test(draft)) {
		return draft + words;
	}
	return `${draft} ${words}`;
}

export class Dictation {
	phase = $state<DictationPhase>('idle');
	target = $state.raw<DictationTarget | null>(null);
	#mic: Microphone;
	#cancelled = false;

	constructor(mic: Microphone) {
		this.#mic = mic;
	}

	/** The phase as one surface sees it; another surface's dictation reads as idle. */
	phaseFor(surface: DictationTarget['surface']): DictationPhase {
		return this.target?.surface === surface ? this.phase : 'idle';
	}

	async start(target: DictationTarget): Promise<void> {
		if (this.phase !== 'idle') {
			target.report('Dictation is already running.');
			return;
		}
		this.target = target;
		this.phase = 'starting';
		try {
			await this.#mic.start();
		} catch (err) {
			if (!this.#cancelled) {
				target.report(`Couldn't start dictation: ${formatError(err)}`);
			}
			this.#reset();
			return;
		}
		if (this.#cancelled) {
			await this.#discard();
			this.#reset();
			return;
		}
		this.phase = 'recording';
	}

	async finish(): Promise<void> {
		const target = this.target;
		if (this.phase !== 'recording' || target === null) {
			return;
		}
		this.phase = 'transcribing';
		try {
			const words = await this.#mic.stop();
			if (this.#cancelled) {
				return;
			}
			if (words === '') {
				target.report("Didn't hear anything.");
				return;
			}
			target.add(words);
		} catch (err) {
			if (!this.#cancelled) {
				target.report(`Dictation failed: ${formatError(err)}`);
			}
		} finally {
			this.#reset();
		}
	}

	async cancel(): Promise<void> {
		if (this.phase === 'idle' || this.#cancelled) {
			return;
		}
		const phase = this.phase;
		this.#cancelled = true;
		this.phase = 'cancelling';
		// `start` and `finish` clean up themselves once their call returns.
		if (phase === 'starting') {
			return;
		}
		await this.#discard();
		if (phase === 'recording') {
			this.#reset();
		}
	}

	/** For a surface that is going away: a transcription under way still lands. */
	stopListening(surface: DictationTarget['surface']): void {
		const phase = this.phaseFor(surface);
		if (phase === 'starting' || phase === 'recording') {
			void this.cancel();
		}
	}

	async #discard(): Promise<void> {
		try {
			await this.#mic.cancel();
		} catch (err) {
			this.target?.report(`Couldn't cancel dictation: ${formatError(err)}`);
		}
	}

	#reset(): void {
		this.phase = 'idle';
		this.target = null;
		this.#cancelled = false;
	}
}

export const dictation = new Dictation(ipc.voice);
