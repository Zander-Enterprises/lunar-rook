// The code graph's pseudo-tab (ADR 0158). One per project, so one fixed path.

export const GRAPH_PATH = 'graph://project';

export function isGraphPath(path: string): boolean {
	return path === GRAPH_PATH;
}
