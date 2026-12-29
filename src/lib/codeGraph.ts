import type { CodeGraph } from '../../crates/moon-protocol/bindings/CodeGraph';
import type { CodeNode } from '../../crates/moon-protocol/bindings/CodeNode';

export function neighbors(graph: CodeGraph, id: string) {
	const nodes = new Map(graph.nodes.map((node) => [node.id, node]));
	const incoming: { node: CodeNode; relation: string }[] = [];
	const outgoing: typeof incoming = [];
	for (const link of graph.links) {
		if (link.source !== id && link.target !== id) {
			continue;
		}
		const out = link.source === id;
		const node = nodes.get(out ? link.target : link.source);
		if (node && node.id !== id) {
			(out ? outgoing : incoming).push({ node, relation: link.relation.replaceAll('_', ' ') });
		}
	}
	return { incoming, outgoing };
}

export function sourcePosition(node: CodeNode, paths: readonly string[]) {
	const path = node.source_file;
	if (!path || !paths.includes(path)) {
		return null;
	}
	const line = Number(/^L(\d+)/.exec(node.source_location ?? '')?.[1] ?? 1);
	return { path, line: Math.max(0, line - 1) };
}
