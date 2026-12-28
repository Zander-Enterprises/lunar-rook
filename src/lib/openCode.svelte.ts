// OpenCode's entry in the app switcher (ADR 0156): the chat screen, with the
// chats that run in OpenCode and new ones that will.
import { coder } from './coder.svelte';
import { newestOpenCodeChat, openCodeModel } from './modelList';
import { screen } from './screen.svelte';
import { startNewSession } from './sessionActions';

/** Goes to that screen, on the last chat there or a new one. Without an
 *  account for it, the settings open on adding one. */
export async function showOpenCode(): Promise<void> {
	screen.show('opencode');
	await coder.loadModelSettings();
	if (coder.modelSettings === null || openCodeModel(coder.modelSettings) === null) {
		coder.settingsWanted = 'open_code';
		return;
	}
	const sessions = coder.sessions ?? [];
	if (sessions.some((session) => session.id === coder.current.visibleSessionId && session.open_code)) {
		return;
	}
	const newest = newestOpenCodeChat(sessions);
	await (newest === null ? startNewSession() : coder.openSession(newest));
}
