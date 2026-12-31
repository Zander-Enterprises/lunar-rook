import { describe, expect, it } from 'vitest';
import { asTyped, goalLine, removesGoal } from './goal';
import type { CoderGoal } from './protocol';

const goal = (status: CoderGoal['status'], note = ''): CoderGoal => ({ text: 'ship it', status, note });

describe('goal messages', () => {
	it('are recognised by the rule of the core', () => {
		expect(['/goal stop', '/goal  stop', ' /goal\nstop '].every(removesGoal)).toBe(true);
		expect(['/goal', '/goal stop the leak', 'goal stop'].some(removesGoal)).toBe(false);
	});

	it('come back to the composer as a command', () => {
		const sent = 'Goal: ship it\n\nand test\n\nRook keeps you on this goal. When a turn of yours ends';
		expect(asTyped(sent)).toBe('/goal ship it\n\nand test');
		expect(asTyped('Goal: tidy up')).toBe('Goal: tidy up');
	});
});

describe('the goal line', () => {
	it('shows the goal while it is worked on', () => {
		expect(goalLine(goal('active'))).toEqual({ label: 'Goal', tone: 'accent', detail: 'ship it' });
	});

	it('says what the agent needs or did once it rests', () => {
		expect(goalLine(goal('blocked', 'May I push?')).detail).toBe('May I push?');
		expect(goalLine(goal('done', 'It is out.')).detail).toBe('It is out.');
	});

	it('says how to go on with a goal that stopped', () => {
		expect(goalLine(goal('paused', 'You stopped the agent.')).detail).toContain('Send a message');
		expect(goalLine(goal('stuck', 'A turn failed.')).detail).toContain('Send a message');
	});
});
