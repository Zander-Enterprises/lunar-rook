// Which part of a draft is dictated, so that live words replace and remove only themselves (ADR 0209).
import type { LiveWords } from '../../crates/moon-protocol/bindings/LiveWords';

type Range = [start: number, end: number];

/** Replaces `from`..`to` of the draft; a caret at `to` ends up at `caret`. */
export interface Edit {
	from: number;
	to: number;
	text: string;
	caret: number;
}

/** Shift ranges across an edit. Text typed inside a range is the owner's, so it splits the range. */
function shiftRanges(ranges: Range[], from: number, to: number, length: number): Range[] {
	const delta = length - (to - from);
	return ranges.flatMap(([start, end]): Range[] => {
		if (end <= from) {
			return [[start, end]];
		}
		if (start >= to) {
			return [[start + delta, end + delta]];
		}
		const kept: Range[] = [];
		if (start < from) {
			kept.push([start, from]);
		}
		if (end > to) {
			kept.push([from + length, end + delta]);
		}
		return kept;
	});
}

function addRange(ranges: Range[], added: Range): Range[] {
	const merged: Range[] = [];
	for (const [start, end] of [...ranges, added].toSorted((one, other) => one[0] - other[0])) {
		const last = merged.at(-1);
		if (last !== undefined && start <= last[1]) {
			last[1] = Math.max(last[1], end);
		} else if (end > start) {
			merged.push([start, end]);
		}
	}
	return merged;
}

/**
 * The one edit that turns `before` into `after`. The owner's ends at the caret, which tells
 * repeated letters apart; without a caret the app made it, mostly in front of or behind the rest.
 */
function findEdit(before: string, after: string, caret?: number): { from: number; to: number; length: number } {
	if (caret === undefined && after.startsWith(before)) {
		return { from: before.length, to: before.length, length: after.length - before.length };
	}
	const limit = Math.min(before.length, after.length);
	const suffixLimit = Math.min(limit, after.length - (caret ?? 0));
	let suffix = 0;
	while (suffix < suffixLimit && before.at(-1 - suffix) === after.at(-1 - suffix)) {
		suffix++;
	}
	let prefix = 0;
	while (prefix < limit - suffix && before[prefix] === after[prefix]) {
		prefix++;
	}
	return { from: prefix, to: before.length - suffix, length: after.length - suffix - prefix };
}

/** One dictation's words in one draft. */
export class DictatedText {
	#draft: string;
	#owned: Range[] = [];
	/** The unfinished words; null once the owner changed them. */
	#tail: Range | null;
	#settled = '';
	/** The owner is typing where the next words go. */
	#typing = false;

	/** Words go in at `caret`. */
	constructor(draft: string, caret: number) {
		this.#draft = draft;
		this.#tail = [caret, caret];
	}

	get hasWords(): boolean {
		return this.#owned.length > 0;
	}

	/** Take in what the owner changed, up to `caret`, or the app. False once that touched the unfinished words. */
	sync(draft: string, caret?: number): boolean {
		if (draft === this.#draft) {
			return this.#tail !== null;
		}
		const { from, to, length } = findEdit(this.#draft, draft, caret);
		this.#draft = draft;
		this.#owned = shiftRanges(this.#owned, from, to, length);
		if (this.#tail === null) {
			return false;
		}
		const [start, end] = this.#tail;
		// A letter against the last word corrects it, as much as one inside it.
		const joined = start < end && from === end && /\S/.test(draft.charAt(end));
		if (joined || (from < end && to > start)) {
			this.#tail = null;
			return false;
		}
		if (to <= start) {
			const delta = length - (to - from);
			this.#tail = [start + delta, end + delta];
			this.#typing = caret !== undefined && start === end && to === start;
		}
		return true;
	}

	/** The edit that shows these words, or null when they are there already. */
	revise(words: LiveWords): Edit | null {
		if (this.#tail === null) {
			return null;
		}
		const [start, end] = this.#tail;
		const added = words.settled.slice(this.#settled.length);
		const gap = words.settled !== '' && words.tail !== '' && !words.tail.startsWith(' ') ? ' ' : '';
		const spoken = added + gap + words.tail;
		// Until something is settled the space before the words goes with them.
		const lead = this.#settled === '' && spoken !== '' && /\S$/.test(this.#draft.slice(0, start)) ? ' ' : '';
		const trail = !this.hasWords && spoken !== '' && /^[^\s.,;:!?)]/.test(this.#draft.slice(end)) ? ' ' : '';
		const text = lead + spoken + trail;

		this.#settled = words.settled;
		const settledEnd = words.settled === '' ? start : start + lead.length + added.length;
		this.#tail = [settledEnd, start + lead.length + spoken.length];

		// Without any words the space added after them goes too.
		const nothing = words.settled === '' && spoken === '';
		const to = nothing && this.#owned.some(([from, until]) => from <= end && end < until) ? end + 1 : end;
		// Leave the words that stay the same alone.
		const old = this.#draft.slice(start, to);
		let same = 0;
		while (same < old.length && same < text.length && old[same] === text[same]) {
			same++;
		}
		if (same === old.length && same === text.length) {
			return null;
		}
		const from = start + same;
		// A word being typed stays in one piece: the caret waits before the dictated ones.
		const caret = this.#typing ? start : start + text.length - trail.length;
		this.#typing = false;
		const edit = { from, to, text: text.slice(same), caret };
		this.#apply(edit);
		this.#owned = addRange(this.#owned, [from, from + edit.text.length]);
		return edit;
	}

	/** The edits, in order, that take out what is still dictated and nothing else. */
	remove(): Edit[] {
		const edits = this.#owned.toReversed().map(([from, to]) => ({ from, to, text: '', caret: from }));
		for (const edit of edits) {
			this.#apply(edit);
		}
		this.#tail = null;
		return edits;
	}

	#apply({ from, to, text }: Edit): void {
		this.#draft = this.#draft.slice(0, from) + text + this.#draft.slice(to);
		this.#owned = shiftRanges(this.#owned, from, to, text.length);
	}
}
