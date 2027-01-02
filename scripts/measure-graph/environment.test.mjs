import { expect, test } from 'vitest';
import { withoutSession } from './environment.mjs';

test('a measurement that an agent starts is not a part of its chat', () => {
	const own = {
		PATH: '/bin',
		CLAUDE_CONFIG_DIR: '/own',
		CLAUDE_CODE_OAUTH_TOKEN: 'fake',
		CLAUDE_CODE_USE_BEDROCK: '0',
	};
	const session = {
		AI_AGENT: 'x',
		CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS: '0',
		CLAUDECODE: '1',
		CLAUDE_EFFORT: 'low',
		CLAUDE_PID: '1',
		CLAUDE_CODE_SESSION_ID: 'x',
		CLAUDE_CODE_MESSAGING_TOKEN: 'fake',
	};
	expect(withoutSession({ ...own, ...session })).toEqual(own);
});
