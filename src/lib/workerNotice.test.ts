import { expect, it } from 'vitest';
import { noticeSummary, parseWorkerNotice } from './workerNotice';

it('knows an update about a session from what the user typed', () => {
	const message = 'Worker `terra-models` (sess-terra-models-1-ab) completed a turn. Use `observe_worker` to see it.';
	const notice = parseWorkerNotice(message);
	expect(notice?.name).toBe('terra-models');
	expect(notice && noticeSummary(notice)).toBe('completed a turn');
	expect(parseWorkerNotice('Worker `x` is slow, look at it')).toBeNull();
	expect(parseWorkerNotice('make the models')).toBeNull();
});

it('keeps the reason of an error in the summary line', () => {
	const notice = parseWorkerNotice('Worker `m` (sess-m) stopped with an error and is not working on: HTTP 429');
	expect(notice && noticeSummary(notice)).toBe('stopped with an error and is not working on');
	expect(notice?.text).toContain('HTTP 429');
});
