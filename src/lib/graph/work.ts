// Which dots of the code graph the sessions' work marks (ADR 0196).

import type { SessionWork } from '../../../crates/moon-protocol/bindings/SessionWork';
import type { WorkMap } from '../../../crates/moon-protocol/bindings/WorkMap';

export type Marks = {
	changed: ReadonlySet<string>;
	/** Changed by more than one session. */
	shared: ReadonlySet<string>;
	/** Files that use what the chosen session changed. */
	affected: ReadonlySet<string>;
};

/** The marks of one session, or of all when none is chosen. */
export function marksOf(map: WorkMap | null, chosen: SessionWork | null): Marks {
	const works = chosen === null ? (map?.sessions ?? []) : [chosen];
	return {
		changed: new Set(works.flatMap((work) => work.changed)),
		shared: new Set(works.flatMap((work) => work.same_files_as.flatMap(({ files }) => files))),
		affected: new Set(chosen?.affects),
	};
}

const MOST_NAMED = 3;

/** The names of a few files, without their folders. */
export function namesOf(files: readonly string[]): string {
	const names = files.slice(0, MOST_NAMED).map((file) => file.split('/').at(-1) ?? file);
	const more = files.length - names.length;
	return more > 0 ? `${names.join(', ')} and ${more} more` : names.join(', ');
}

/** Runs `load` one at a time. Calls while it runs become one more. */
export function oneAtATime(load: () => Promise<void>): () => Promise<void> {
	let isRunning = false;
	let isWanted = false;
	return async () => {
		isWanted = true;
		if (isRunning) {
			return;
		}
		isRunning = true;
		try {
			while (isWanted) {
				isWanted = false;
				await load();
			}
		} finally {
			isRunning = false;
		}
	};
}
