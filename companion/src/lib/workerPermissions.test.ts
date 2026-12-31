import { describe, expect, it } from 'vitest';
import { touchesWorkerCards, workerAnswer, workerCards, type WorkerPermission } from './workerPermissions';

function waiting(callId: string, session = 'worker'): WorkerPermission {
	return {
		folder: '/project',
		session_id: session,
		title: 'Builder',
		call_id: callId,
		args: {
			questions: [
				{
					id: 'run',
					question: 'Run this?',
					options: [
						{ id: 'yes', label: 'Run it' },
						{ id: 'chat', label: 'Allow every command for this chat' },
					],
				},
			],
		},
		started_at_ms: 1,
	};
}

describe('worker permission cards on the phone', () => {
	it('says a grant is for the worker', () => {
		const [card] = workerCards([waiting('host-command:1')], 'space', '');
		expect(card?.options.map((option) => option.label)).toEqual([
			'Run it',
			"Allow every command for this worker's chat",
		]);
	});

	it('leaves out plain questions', () => {
		expect(workerCards([waiting('call-1')], 'space', '')).toEqual([]);
	});

	it('answers the session and card it was shown for, with the choice alone', () => {
		const cards = workerCards([waiting('host-command:1', 'first'), waiting('host-command:2', 'second')], 'space', 'pc');
		expect(cards[1] && workerAnswer(cards[1], { option: 'yes' })).toEqual({
			folder: '/project',
			session_id: 'second',
			call_id: 'host-command:2',
			response: { answers: [{ question_id: 'run', selected: ['yes'], free_text: '' }] },
		});
		expect(cards[0] && workerAnswer(cards[0], { text: 'not now' }).response.answers).toEqual([
			{ question_id: 'run', selected: [], free_text: 'not now' },
		]);
		expect(cards[0]?.ide).toBe('pc');
	});

	it('looks again when a card opens or settles, not on other tool calls', () => {
		expect(touchesWorkerCards({ kind: 'tool_call', id: 'host-command:1' })).toBe(true);
		expect(touchesWorkerCards({ kind: 'tool_result', id: 'host-command:1' })).toBe(true);
		expect(touchesWorkerCards({ kind: 'tool_call', id: 'call-1' })).toBe(false);
		expect(touchesWorkerCards({ kind: 'assistant_message_delta', id: 'host-command:1' })).toBe(false);
	});
});
