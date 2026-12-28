// What the app tells a chat about a session it started. It is sent as a
// message, so the model reads it, but the user didn't write it.

export type WorkerNotice = { name: string; text: string };

const NOTICE = /^Worker `([^`]+)` \([^)]*\) ([\s\S]+)$/;

/** `null` for anything else, such as what the user typed. */
export function parseWorkerNotice(message: string): WorkerNotice | null {
	const match = NOTICE.exec(message);
	const [, name, text] = match ?? [];
	return name === undefined || text === undefined ? null : { name, text };
}

/** The part worth a line: its first sentence. */
export function noticeSummary(notice: WorkerNotice): string {
	const end = notice.text.search(/[.:](\s|$)/);
	return end === -1 ? notice.text : notice.text.slice(0, end);
}
