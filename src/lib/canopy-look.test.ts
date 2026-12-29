import { describe, expect, it } from 'vitest';
import { lookRequest } from './canopy-look';

describe('lookRequest', () => {
	it('asks for a look when nothing is typed', () => {
		expect(lookRequest('   ')).toBe('Look at my screen and tell me what you see.');
	});

	it('keeps what the owner typed', () => {
		expect(lookRequest('  what is this error? ')).toBe('what is this error?');
	});
});
