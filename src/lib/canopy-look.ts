// What the Look button sends: the owner's own words if there are any, else a plain request.
// The model then calls look_at_screen, and the owner is asked before every look.
export function lookRequest(draft: string): string {
	return draft.trim() || 'Look at my screen and tell me what you see.';
}
