// The next commit's editor tab. Tabs are per project, so one fixed path.

export const COMPOSE_PATH = 'compose://commit';

export function isComposePath(path: string): boolean {
	return path === COMPOSE_PATH;
}
