import { describe, expect, it } from 'vitest';
import { neighbors, sourcePosition } from './codeGraph';

const a = { id: 'a', label: 'init', source_file: 'src/main.rs', source_location: 'L18' };
const b = { ...a, id: 'b', source_file: 'src/other.rs' };

describe('code graph', () => {
	it('follows directed edges by id even for duplicate labels and dangling links', () => {
		const graph = {
			nodes: [a, b],
			links: [
				{ source: 'a', target: 'b', relation: 'calls' },
				{ source: 'b', target: 'a', relation: 'imports_from' },
				{ source: 'x', target: 'a', relation: 'calls' },
			],
		};
		expect(neighbors(graph, 'a')).toEqual({
			incoming: [{ node: b, relation: 'imports from' }],
			outgoing: [{ node: b, relation: 'calls' }],
		});
	});

	it('only jumps to workspace files and translates line numbers', () => {
		expect(sourcePosition(a, ['src/main.rs'])).toEqual({ path: 'src/main.rs', line: 17 });
		expect(sourcePosition({ ...a, source_file: '../private' }, ['src/main.rs'])).toBeNull();
	});
});
