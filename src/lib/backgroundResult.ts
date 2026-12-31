// The message background work sends its session when it finishes
// (ADR 0102): a user-role message the backend formats as
// `<background_result kind="…" id="…" status="…" [exit_code="…"]>\n…\n</background_result>`.
// Detected here so the transcript renders it as a result card
// instead of a "you" bubble holding raw tags.

export type BackgroundResultMessage = {
	kind: 'process' | 'subagent';
	id: string;
	status: 'done' | 'error' | 'timed_out' | 'lost';
	/** Processes only; `"unknown"` when the exit code wasn't captured. */
	exitCode: string | null;
	body: string;
};

const STATUSES = ['done', 'error', 'timed_out', 'lost'] as const;

const PATTERN =
	/^<background_result kind="(process|subagent)" id="([^"]*)" status="(done|error|timed_out|lost)"(?: exit_code="([^"]*)")?>\n([\s\S]*)\n<\/background_result>$/;

export function parseBackgroundResult(text: string): BackgroundResultMessage | null {
	const match = PATTERN.exec(text);
	if (match === null) {
		return null;
	}
	const [, kind, id = '', status, exitCode, body = ''] = match;
	return {
		kind: kind === 'process' ? 'process' : 'subagent',
		id,
		status: STATUSES.find((known) => known === status) ?? 'error',
		exitCode: exitCode ?? null,
		body,
	};
}

/** How the background job of a `bash` row stands. */
export type BackgroundStatus =
	| { state: 'running' }
	| { state: 'exited'; exitCode: number | null }
	| { state: 'killed' }
	| { state: 'lost' };

/** The words for it on the row. */
export function describeBackground(status: BackgroundStatus): string {
	if (status.state === 'exited') {
		return `detached · exit ${status.exitCode ?? '?'}`;
	}
	return `detached · ${status.state}`;
}

/** How a job stands once `background_process_exited` told of its end. */
export function endedBackground(end: { killed: boolean; lost: boolean; exit_code: number | null }): BackgroundStatus {
	if (end.lost) {
		return { state: 'lost' };
	}
	return end.killed ? { state: 'killed' } : { state: 'exited', exitCode: end.exit_code };
}
