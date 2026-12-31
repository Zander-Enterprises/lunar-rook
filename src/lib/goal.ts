// What the panel says about a chat's goal (ADR 0178).
import type { CoderGoal } from './protocol';

/** The message that takes a chat's goal away. */
export const REMOVE_GOAL = '/goal stop';

/** Whether a message takes the goal away, by the core's own rule. */
export function removesGoal(message: string): boolean {
	return /^\/goal\s+stop$/.test(message.trim());
}

/** A sent message as the user would type it again: the core words a `/goal`
 *  for the agent (`moon_coder::goal::opening`). */
export function asTyped(message: string): string {
	const opening = /^Goal: ([\s\S]*?)\n\nRook keeps you on this goal\. /.exec(message);
	return opening?.[1] === undefined ? message : `/goal ${opening[1]}`;
}

export type GoalLine = { label: string; tone: 'accent' | 'success' | 'warning' | 'neutral'; detail: string };

/** One line for a goal: its state, and the text or the reason that matters. */
export function goalLine(goal: CoderGoal): GoalLine {
	switch (goal.status) {
		case 'active':
			// The note of an active goal says what it waits for.
			return { label: 'Goal', tone: 'accent', detail: goal.note || goal.text };
		case 'paused':
			return { label: 'Goal paused', tone: 'neutral', detail: `${goal.note} Send a message to go on.` };
		case 'blocked':
			return { label: 'Goal needs you', tone: 'warning', detail: goal.note };
		case 'stuck':
			return { label: 'Goal stopped', tone: 'warning', detail: `${goal.note} Send a message to try again.` };
		default:
			return { label: 'Goal met', tone: 'success', detail: goal.note };
	}
}
