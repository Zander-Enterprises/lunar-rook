// What the measured chats may see of the shell that the measurement started in.

const SET_BY_A_SESSION =
	/^(AI_AGENT|CLAUDECODE|CLAUDE_EFFORT|CLAUDE_PID|CLAUDE_CODE_(CHILD|EMIT|ENTRYPOINT|EXECPATH|MCP_AUTO_BACKGROUND_MS|MESSAGING|PERSONS|SESSION|STARTER)(_.*)?)$/;

/** `env` without what Claude Code and Rook set for a chat's own commands. With
 *  it, a measurement started by an agent would be that chat's child, at its
 *  effort. What the user sets, such as a sign-in, stays. */
export function withoutSession(env) {
	return Object.fromEntries(Object.entries(env).filter(([name]) => !SET_BY_A_SESSION.test(name)));
}
