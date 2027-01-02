// One dictation at a time, shared by every chat box's microphone (ADR 0182). Its words
// appear in the draft while the owner speaks (ADR 0209).
import type { LiveWords } from '../../crates/moon-protocol/bindings/LiveWords';
import { DictatedText } from './dictatedText';
import type { DraftField } from './draftField';
import { ipc } from './ipc';
import { formatError } from './protocol';

export type DictationPhase = 'idle' | 'starting' | 'recording' | 'transcribing' | 'cancelling';

export interface Microphone {
	/** `onWords` gets everything heard so far, at each change. */
	start(onWords: (words: LiveWords) => void): Promise<void>;
	stop(): Promise<string>;
	cancel(): Promise<void>;
}

/** Where the words go, fixed when recording starts. */
export interface DictationTarget {
	surface: 'panel' | 'popup' | 'sessions';
	chat: unknown;
	field: DraftField;
	report: (message: string) => void;
}

export class Dictation {
	phase = $state<DictationPhase>('idle');
	target = $state.raw<DictationTarget | null>(null);
	#mic: Microphone;
	#cancelled = false;
	/** The words in the draft; null once nothing may change them any more. */
	#text: DictatedText | null = null;
	/** Words that came while the owner was halfway a letter. */
	#waiting: LiveWords | null = null;
	#unwatch: (() => void) | null = null;

	constructor(mic: Microphone) {
		this.#mic = mic;
	}

	/** The phase as one surface sees it; another surface's dictation reads as idle. */
	phaseFor(surface: DictationTarget['surface']): DictationPhase {
		return this.target?.surface === surface ? this.phase : 'idle';
	}

	/** Says so when this chat's draft can't be sent or parked yet, as its words still change. */
	holds(chat: unknown): boolean {
		if (this.phase === 'idle' || this.target?.chat !== chat) {
			return false;
		}
		this.target?.report('Stop dictation before sending.');
		return true;
	}

	async start(target: DictationTarget): Promise<void> {
		if (this.phase !== 'idle') {
			target.report('Dictation is already running.');
			return;
		}
		this.target = target;
		this.phase = 'starting';
		const text = new DictatedText(target.field.read(), target.field.caret());
		this.#text = text;
		this.#unwatch = target.field.watch(() => this.#ownerEdited());
		try {
			await this.#mic.start((words) => {
				if (this.#text === text) {
					this.#show(words);
				}
			});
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
			this.#show({ settled: words, tail: '' }, true);
			if (words === '') {
				target.report("Didn't hear anything.");
			}
		} catch (err) {
			if (!this.#cancelled) {
				const kept = this.#text?.hasWords ? ', but the words so far are kept' : '';
				target.report(`Dictation failed${kept}: ${formatError(err)}`);
			}
		} finally {
			this.#reset();
		}
	}

	/** Stop and take the dictated words out again. */
	async cancel(): Promise<void> {
		if (this.phase === 'idle' || this.#cancelled) {
			return;
		}
		this.#removeWords();
		await this.#end();
	}

	/** For a surface that is going away: what was said still lands in the draft. */
	stopListening(surface: DictationTarget['surface']): void {
		const phase = this.phaseFor(surface);
		if (phase === 'starting') {
			void this.cancel();
		} else if (phase === 'recording') {
			void this.finish();
		}
	}

	async #end(): Promise<void> {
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

	#show(words: LiveWords, last = false): void {
		const field = this.target?.field;
		if (this.#text === null || field === undefined) {
			return;
		}
		// The last words can't wait: nothing would bring them later.
		if (field.composing() && !last) {
			this.#waiting = words;
			return;
		}
		this.#waiting = null;
		// The owner's edits are in already, so what differs now was changed by the app.
		if (!this.#text.sync(field.read())) {
			this.#stopForEdit();
			return;
		}
		const edit = this.#text.revise(words);
		if (edit !== null) {
			field.replace(edit);
		}
	}

	#ownerEdited(): void {
		const field = this.target?.field;
		if (this.#text === null || field === undefined) {
			return;
		}
		if (!this.#text.sync(field.read(), field.caret())) {
			this.#stopForEdit();
			return;
		}
		if (this.#waiting !== null) {
			this.#show(this.#waiting);
		}
	}

	/** The owner corrected words that could still change: theirs stand, and nothing follows. */
	#stopForEdit(): void {
		this.#text = null;
		if (this.#cancelled) {
			return;
		}
		this.target?.report('Dictation stopped, because you changed its last words.');
		void this.#end();
	}

	#removeWords(): void {
		const field = this.target?.field;
		if (this.#text === null || field === undefined) {
			return;
		}
		this.#text.sync(field.read());
		for (const edit of this.#text.remove()) {
			field.replace(edit);
		}
		this.#text = null;
	}

	async #discard(): Promise<void> {
		try {
			await this.#mic.cancel();
		} catch (err) {
			this.target?.report(`Couldn't cancel dictation: ${formatError(err)}`);
		}
	}

	#reset(): void {
		this.#unwatch?.();
		this.#unwatch = null;
		this.#text = null;
		this.#waiting = null;
		this.phase = 'idle';
		this.target = null;
		this.#cancelled = false;
	}
}

export const dictation = new Dictation(ipc.voice);
