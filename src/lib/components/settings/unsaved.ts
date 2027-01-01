// Lets a settings page say it holds input that closing would lose.
import { getContext, setContext } from 'svelte';

type Check = () => boolean;

const KEY = Symbol('unsaved settings');

/** For the dialog: returns whether any page holds unsaved input. */
export function trackUnsaved(): Check {
	const checks = new Set<Check>();
	setContext(KEY, checks);
	return () => [...checks].some((check) => check());
}

/** For a page, during setup. Does nothing outside the dialog. */
export function reportUnsaved(check: Check): void {
	getContext<Set<Check> | undefined>(KEY)?.add(check);
}
