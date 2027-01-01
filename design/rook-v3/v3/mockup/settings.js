// Settings dialog: one vertical section list, sample controls, preview-only state.
const SETTINGS_PAGES = [
	['general', 'General', 'whole app'],
	['appearance', 'Appearance & editor', 'whole app', true],
	['models', 'Models', 'whole app'],
	['jobs', 'Jobs', 'whole app'],
	['accounts', 'Accounts', 'computer'],
	['voice', 'Voice input', 'computer', true],
	['instructions', 'Instructions', 'app and workspace'],
	['memory', 'Memory', 'project'],
	['skills', 'Skills', 'every project'],
	['tools', 'Tools', 'workspace', true],
	['desk', 'Desk', 'notes service'],
	['advanced', 'Advanced', 'whole app'],
];
const cfg = {
	page: 'general',
	applied: {},
	form: {},
	defaults: {},
	message: '',
	failNext: false,
	discard: false,
	confirm: '',
	opener: null,
	models: [
		['Claude · balanced', 'Claude account'],
		['GPT · reasoning', 'ChatGPT account'],
		['Local · compact', 'Ollama server'],
	],
	defaultModel: 'Claude · balanced',
	selectedModel: 'Claude · balanced',
	adding: false,
	modelSearch: '',
	jobs: { Coding: ['Claude · balanced'], Research: ['GPT · reasoning'], '3D modeling': [], Images: [], Visuals: [] },
	accounts: [
		['Claude account', 'Example · subscription sign-in'],
		['ChatGPT account', 'Example · subscription sign-in'],
		['Ollama server', 'Example · http://localhost.invalid'],
	],
	account: null,
	memory: [
		['Zero is a valid sensor reading.', 'atlas-garden'],
		['Keep PR descriptions short.', 'Every project'],
	],
	skills: [
		['systematic-debugging', 'Find the root cause before fixing.', true],
		['writing-plans', 'Write a plan before touching code.', false],
	],
	skillLook: false,
	mcp: [['Example docs server', 'example-docs --stdio', true]],
	integration: '',
};

const opts = (list) => list.map((value) => (Array.isArray(value) ? value : [value, value]));
function cfgValue(key, fallback) {
	cfg.defaults[key] = fallback;
	return key in cfg.form ? cfg.form[key] : key in cfg.applied ? cfg.applied[key] : fallback;
}
function field(label, key, fallback = '', type = 'text', hint = '', choices = []) {
	const value = cfgValue(key, fallback),
		id = 'cfg-' + key.replace(/\W/g, '-'),
		attr = `id="${id}" data-cfg="${escapeHtml(key)}"`;
	let control;
	if (type === 'select') {
		control = `<select ${attr}>${opts(choices)
			.map(([v, l]) => `<option value="${escapeHtml(v)}" ${v === value ? 'selected' : ''}>${escapeHtml(l)}</option>`)
			.join('')}</select>`;
	} else if (type === 'textarea') {
		control = `<textarea ${attr} rows="6" spellcheck="false">${escapeHtml(value)}</textarea>`;
	} else if (type === 'check') {
		return `<div class="field check"><label><input type="checkbox" ${attr} ${value ? 'checked' : ''}>${label}</label>${hint ? `<span class="hint">${hint}</span>` : ''}</div>`;
	} else {
		control = `<input type="${type}" ${attr} value="${escapeHtml(value)}" spellcheck="false" autocomplete="off">`;
	}
	return `<div class="field ${type === 'textarea' ? 'stack' : ''}"><label for="${id}">${label}</label>${control}${hint ? `<span class="hint">${hint}</span>` : ''}</div>`;
}
const section = (title, body) => `<section class="set-section"><h3>${title}</h3>${body}</section>`;
const setRow = (name, detail, actions = '') =>
	`<div class="set-row"><span class="grow"><span class="name">${name}</span>${detail ? `<span class="detail">${detail}</span>` : ''}</span>${actions}</div>`;
const applyBar = (page) =>
	`<div class="row wrap apply-bar">${btn('Apply in preview', 'set-apply:' + page, '', 'primary')}${btn('Reset', 'set-reset:' + page, '', 'outline')}<span class="hint">${dirtyKeys(page).length ? 'Unapplied changes' : 'No changes'}</span></div>`;
const dirtyKeys = (page) => Object.keys(cfg.form).filter((key) => !page || key.startsWith(page + '.'));
const confirmRow = (id, text, action) =>
	cfg.confirm === id
		? `<div class="notice">${text}<div class="row">${btn('Remove in preview', action, '', 'outline danger')}${btn('Keep', 'set-confirm:')}</div></div>`
		: '';
const modelNames = () => cfg.models.map((model) => model[0]);

const pageBodies = {
	general() {
		return (
			`<p class="hint">Start here, then open a section for the detail.</p>` +
			setRow('Appearance', `Theme: ${S.theme}`, btn('Edit appearance', 'set-page:appearance', '', 'outline')) +
			setRow(
				'Default chat model',
				escapeHtml(cfg.defaultModel),
				btn('Choose model', 'set-page:models', '', 'outline'),
			) +
			setRow('Voice input', 'Not connected in prototype', btn('Set up voice', 'set-page:voice', '', 'outline')) +
			setRow('Workspace', `Atlas · shell target: ${escapeHtml(S.shell)}`, btn('Change target', 'shell', '', 'outline'))
		);
	},
	appearance() {
		return (
			`<p class="hint">How Rook looks. Theme changes preview at once.</p>` +
			section(
				'Theme',
				`<div class="row wrap" role="group" aria-label="Theme">${['dark', 'light', 'system'].map((t) => btn(t[0].toUpperCase() + t.slice(1), 'set-theme:' + t, '', 'outline', `aria-pressed="${S.theme === t}"`)).join('')}</div>`,
			) +
			section('Text size', setRow('Interface and code', '13px') + setRow('Prose', '14px')) +
			section(
				'Shell layout',
				`<div class="row wrap">${btn('Sidebar', 'toggle-side', 'sidebar', 'outline', `aria-pressed="${S.side}"`)}${btn('Coder', 'toggle-coder', 'panel', 'outline', `aria-pressed="${S.coder}"`)}${btn('Terminal', 'toggle-terminal', 'terminal', 'outline', `aria-pressed="${S.terminal}"`)}${btn('Reset panel widths', 'reset-panels', 'undo', 'outline')}</div>`,
			)
		);
	},
	models() {
		if (cfg.adding) {
			return pageBodies.addModels();
		}
		const account = cfg.models.find((model) => model[0] === cfg.selectedModel)?.[1] || '';
		const name = cfg.selectedModel,
			isDefault = name === cfg.defaultModel;
		return (
			`<p class="hint">These are the models you can switch to in a chat.</p>` +
			`<div class="master"><div class="master-list" role="group" aria-label="Your models">${cfg.models.map(([model, owner]) => btn(`<span class="grow">${escapeHtml(model)}<span class="detail">${escapeHtml(owner)}${model === cfg.defaultModel ? ' · Default' : ''}</span></span>`, 'set-select-model:' + model, '', 'list-row', `aria-pressed="${model === name}"`)).join('')}${btn('Add models', 'set-adding:1', 'plus', 'outline')}</div>` +
			`<div class="master-detail"><h3>${escapeHtml(name)}</h3>${setRow('Account route', escapeHtml(account), btn('Accounts', 'set-page:accounts', '', 'outline'))}` +
			field(
				'Thinking',
				`models.thinking.${name}`,
				"Model's own",
				'select',
				'You can also change it per chat in the model menu.',
				["Model's own", 'low', 'medium', 'high'],
			) +
			field('Context limit (thousands of tokens)', `models.context.${name}`, '', 'number', 'Empty means no limit.') +
			applyBar('models') +
			`<div class="row wrap">${btn('Make default', 'set-default-model', '', 'outline', isDefault ? 'disabled' : '')}${btn('Remove', 'set-confirm:model', 'close', 'danger', isDefault ? 'disabled title="Make another model the default first"' : '')}</div>${isDefault ? '<span class="hint">Make another model the default before removing this one.</span>' : ''}` +
			confirmRow('model', `Remove ${escapeHtml(name)} from the list?`, 'set-remove-model') +
			`</div></div>` +
			section(
				'Canopy',
				field(
					'Canopy model',
					'models.canopy',
					'Use IDE default',
					'select',
					'Applies to the next message in Canopy. Project chats keep their own models.',
					['Use IDE default', ...modelNames()],
				) + applyBar('models'),
			)
		);
	},
	addModels() {
		const offered = [
			['Claude · fast', 'Claude account'],
			['GPT · compact', 'ChatGPT account'],
			['Local · coder', 'Ollama server'],
		];
		const found = offered.filter((model) => model[0].toLowerCase().includes(cfg.modelSearch.toLowerCase()));
		return (
			`<p class="hint">Tick the ones you want in the list. Sample names only.</p><input id="model-search" type="search" placeholder="Search models" aria-label="Search models" value="${escapeHtml(cfg.modelSearch)}">` +
			(found
				.map(
					([model, owner]) =>
						`<div class="set-row"><label class="grow"><input type="checkbox" data-add-model="${model}" data-account="${owner}" ${modelNames().includes(model) ? 'checked' : ''}>${model}</label><span class="detail">${owner}</span></div>`,
				)
				.join('') || `<p class="empty-state">Nothing here matches.</p>`) +
			(cfg.modelSearch && !found.length
				? btn('Add “' + escapeHtml(cfg.modelSearch) + '” by exact name', 'set-add-named', 'plus', 'outline')
				: '') +
			`<div class="row">${btn('Done', 'set-adding:', '', 'primary')}</div>`
		);
	},
	jobs() {
		return (
			`<p class="hint">Who does what. A job goes to its first model that is signed in; the others stand in for it.</p>` +
			field(
				'Manager',
				'jobs.manager',
				cfg.defaultModel,
				'select',
				'New chats start with it. It hands work to the models below.',
				modelNames(),
			) +
			Object.entries(cfg.jobs)
				.map(([job, chosen]) =>
					section(
						job,
						chosen
							.map((model, i) =>
								setRow(
									escapeHtml(model),
									i ? '' : 'Preferred',
									(i ? btn('Prefer', `set-prefer:${job}/${model}`) : '') +
										ib(`Remove ${model} from ${job}`, `set-unjob:${job}/${model}`, 'close'),
								),
							)
							.join('') +
							`<select data-add-job="${job}" aria-label="Add a model for ${job}"><option value="">${chosen.length ? 'Add another…' : 'Automatic. Choose a model…'}</option>${modelNames()
								.filter((m) => !chosen.includes(m))
								.map((m) => `<option>${escapeHtml(m)}</option>`)
								.join('')}</select>`,
					),
				)
				.join('') +
			`<div class="row">${btn('Use the defaults', 'set-jobs-reset', 'undo', 'outline')}</div>` +
			applyBar('jobs')
		);
	},
	accounts() {
		const editing = cfg.account;
		const accountField = (name) => ['accounts', editing, name].join('.');
		return (
			`<p class="hint">Where your models come from. A real account stays in this computer’s keyring; these are examples.</p>` +
			cfg.accounts
				.map(
					([name, detail], i) =>
						setRow(
							escapeHtml(name),
							escapeHtml(detail),
							btn('Edit', 'set-account:' + name, '', 'outline') +
								btn('Sign out', 'set-signout:' + i) +
								ib('Remove ' + name, 'set-confirm:account' + i, 'close'),
						) + confirmRow('account' + i, `Remove ${escapeHtml(name)}?`, 'set-remove-account:' + i),
				)
				.join('') +
			section(
				'Add an account',
				`<div class="row wrap">${['Claude', 'ChatGPT', 'OpenCode', 'Ollama', 'Vercel AI Gateway', 'Hugging Face', 'Another server…'].map((p) => btn(p, 'set-account:+' + p, 'plus', 'outline')).join('')}</div>`,
			) +
			(editing
				? section(
						editing.startsWith('+') ? 'Add ' + escapeHtml(editing.slice(1)) : escapeHtml(editing),
						field('Name', accountField('name'), editing.replace('+', '')) +
							field('Address', accountField('address'), 'https://example.invalid/v1', 'url') +
							field(
								'API key',
								accountField('key'),
								'',
								'password',
								'Disabled: this prototype never takes a credential.',
							) +
							field('Largest request (MB)', accountField('limit'), '', 'number', 'Empty means no limit.') +
							`<div class="row wrap">${btn('Sign in (not available in preview)', 'noop', 'external', 'outline', 'disabled')}${btn('Close form', 'set-account:')}</div>` +
							applyBar('accounts'),
					)
				: '')
		);
	},
	voice() {
		const state =
			voice.permission === 'granted'
				? 'Allowed in this preview (nothing was requested)'
				: voice.permission === 'denied'
					? 'Denied (simulated)'
					: 'Not requested';
		return (
			`<p class="hint">Proposed: transcribe on this computer, straight into the composer draft. Not connected. No audio is recorded here.</p>` +
			section(
				'What Rook does today',
				setRow(
					'Chat mic',
					'Records a clip, then sends it to a cloud service (Hugging Face, whisper-large-v3-turbo). It is not local.',
				) +
					setRow(
						'Rook popup',
						'A separate local Whisper (ggml-base.bin, automatic language) on the system default microphone. Set up by hand with a script; not checked by this preview.',
					),
			) +
			section(
				'Proposed for the chat',
				field(
					'Input device (proposed)',
					'voice.device',
					'System default',
					'select',
					'Today there is no device picker. No devices are read.',
					['System default', 'Headset microphone (sample)'],
				) +
					field(
						'Local transcription model',
						'voice.model',
						'',
						'select',
						'How fast a live local route would be is not measured.',
						[['', 'No local model connected']],
					) +
					setRow(
						'Microphone permission (proposed)',
						state,
						btn('Simulate permission', 'voice-permit:settings', 'mic', 'outline'),
					) +
					applyBar('voice'),
			) +
			section(
				'Try the behaviour',
				`<p class="hint">Plays a fixed sentence into the composer draft. Stop finishes it; nothing is sent.</p><div class="row">${btn('Preview dictation', 'voice-preview', 'play', 'primary')}</div>`,
			)
		);
	},
	instructions() {
		return (
			`<p class="hint">What every chat follows. A project’s own <code>AGENTS.md</code> comes before the base.</p>` +
			section(
				'Base, for every project',
				field(
					'Base instructions',
					'instructions.base',
					'Plan first. Build in small, tested steps.\nAsk before destructive actions.',
					'textarea',
					'Sample text.',
				),
			) +
			section(
				'Added for atlas-garden',
				field(
					'Instructions for this workspace',
					'instructions.workspace',
					'Keep PR descriptions short.',
					'textarea',
					'Scope: this workspace.',
				),
			) +
			applyBar('instructions')
		);
	},
	memory() {
		return (
			`<p class="hint">Begin a message with “Remember that …” to add a note. Later chats of that project know it.</p>` +
			(cfg.memory
				.map(
					([text, project], i) =>
						setRow(escapeHtml(text), escapeHtml(project), ib('Delete: ' + text, 'set-confirm:memory' + i, 'close')) +
						confirmRow('memory' + i, 'Delete this note?', 'set-remove-memory:' + i),
				)
				.join('') || '<p class="empty-state">No notes yet.</p>')
		);
	},
	skills() {
		return (
			`<p class="hint">Instructions for one kind of work. Every agent has the ones that are on, in every project.</p><div class="row">${btn(cfg.skills.every((s) => s[2]) ? 'Turn all off' : 'Turn all on', 'set-skills-all', '', 'outline')}</div>` +
			(cfg.skills
				.map(
					([name, detail, on], i) =>
						`<div class="set-row"><label class="grow"><input type="checkbox" data-skill="${i}" ${on ? 'checked' : ''}><span class="name">${escapeHtml(name)}</span></label>${btn('Details', 'set-confirm:detail' + i)}${ib('Remove ' + name, 'set-confirm:skill' + i, 'close')}</div>${cfg.confirm === 'detail' + i ? `<div class="notice">${escapeHtml(detail)}</div>` : ''}` +
						confirmRow('skill' + i, `Remove ${escapeHtml(name)}?`, 'set-remove-skill:' + i),
				)
				.join('') || '<p class="empty-state">No skills. Add one from a repository.</p>') +
			section(
				'Add from GitHub',
				`<p class="hint">Agents do what a skill says, so add only from people you trust.</p>${field('Repository link', 'skills.link', '', 'url')}<div class="row">${btn('Look for skills', 'set-skill-look', 'search', 'outline')}<span class="hint">Simulated. Nothing is fetched.</span></div>` +
					(cfg.skillLook
						? `<div class="set-row"><span class="grow">sample-skill<span class="detail">1 file · fictional</span></span>${btn('Add selected', 'set-skill-add', '', 'outline')}</div>`
						: ''),
			)
		);
	},
	tools() {
		const panels = {
			web: () =>
				field(
					'Tavily API key',
					'tools.webKey',
					'',
					'password',
					'Disabled: no credential is taken. The real key stays in the keyring.',
				) + `<div class="row">${btn('Clear key', 'noop', '', 'outline', 'disabled')}</div>`,
			slack: () =>
				`<p class="hint">Read-only and per workspace. Agents can search and read, never post. The real token stays in the keyring.</p>${field('User OAuth token', 'tools.slack', '', 'password', 'Disabled in this prototype.')}<div class="row wrap">${btn('Copy the manifest', 'set-manifest', 'copy', 'outline')}${btn('Disconnect', 'noop', '', 'outline', 'disabled')}</div>`,
		};
		return (
			`<p class="hint">What agents can use besides your project.</p>` +
			setRow(
				'Web search (Tavily)',
				'Example · no key',
				btn('Configure', 'set-integration:web', '', 'outline', `aria-expanded="${cfg.integration === 'web'}"`),
			) +
			setRow(
				'Slack (read-only)',
				'Not connected',
				btn('Set up', 'set-integration:slack', '', 'outline', `aria-expanded="${cfg.integration === 'slack'}"`),
			) +
			(panels[cfg.integration]?.() || '') +
			section(
				'MCP servers · enabled for this workspace (atlas-garden)',
				cfg.mcp
					.map(
						([label, command, on], i) =>
							`<div class="set-row"><label class="grow"><input type="checkbox" data-mcp="${i}" ${on ? 'checked' : ''}><span class="grow"><span class="name">${escapeHtml(label)}</span><span class="detail mono">${escapeHtml(command)}</span></span></label>${btn('Edit', 'set-mcp-edit:' + i, '', 'outline')}${ib('Remove ' + label, 'set-confirm:mcp' + i, 'close')}</div>` +
							confirmRow('mcp' + i, 'Remove this server?', 'set-remove-mcp:' + i),
					)
					.join('') +
					field('Label', 'tools.mcpLabel', '') +
					field('Command line', 'tools.mcpCommand', '') +
					`<span class="field-error" id="mcp-error" role="alert"></span><div class="row">${btn(cfg.mcpEditing === undefined ? 'Add server' : 'Save server', 'set-mcp-add', 'plus', 'outline')}<span class="hint">Nothing is launched.</span></div>`,
			)
		);
	},
	desk() {
		return (
			`<p class="hint">Optional notes. A proposed setup, not an active connection.</p>` +
			field('Use Rook’s current theme', 'desk.theme', true, 'check') +
			field(
				'Notes host address',
				'desk.host',
				'https://notes.example.invalid',
				'url',
				'Illustrative only. No request is sent.',
			) +
			section(
				'How it connects',
				setRow('Notes service', 'Hosted on its own, so it runs while Rook is closed. Its machine must still be on.') +
					setRow(
						'Desktop and laptop',
						'Each keeps its own local database and offline copy. They sync through the service; no database is shared.',
					) +
					setRow(
						'Phone web access',
						'Requires the hosted main PC to be running and reachable. No offline phone copy.',
					) +
					setRow('Agent context', 'Notes reach the agent only when you attach them.'),
			) +
			`<div class="row">${btn('Sync preview', 'desk-sync', '', 'outline')}</div>` +
			applyBar('desk')
		);
	},
	advanced() {
		return (
			`<p class="hint">The defaults are fine for most.</p>` +
			section(
				'Delegated work',
				field(
					'Small jobs',
					'advanced.small',
					'Automatic',
					'select',
					'Writes commit messages, branch names, chat titles and summaries.',
					['Automatic', ...modelNames()],
				) +
					field(
						'Sub-agents',
						'advanced.sub',
						'Same as the chat',
						'select',
						'What an agent hands parts of its work to.',
						['Same as the chat', ...modelNames()],
					) +
					field(
						'Keep atlas-garden on its own account',
						'advanced.pin',
						false,
						'check',
						'Changing the default elsewhere then leaves this workspace alone.',
					),
			) +
			section(
				'Context limits',
				cfg.models
					.map(([name]) => field(name + ' (thousands of tokens)', `advanced.limit.${name}`, '', 'number'))
					.join(''),
			) +
			section(
				'Hugging Face',
				field('Bill to', 'advanced.bill', 'Personal (example)', 'select', '', [
					'Personal (example)',
					'Organisation (example)',
				]) +
					field(
						'When a model is overloaded, try',
						'advanced.fallback',
						'',
						'text',
						'As owner/model. Used for the rest of that answer only.',
					),
			) +
			applyBar('advanced') +
			section(
				'Examples',
				`<div class="row wrap">${btn('Trace sync', 'trace-sync', 'cloud', 'outline')}${btn('Permissions example', 'permission', 'host', 'outline')}${btn('Cloud model workspaces', 'detail:Workspaces allowed for cloud models', 'folder', 'outline')}</div>`,
			)
		);
	},
};

function renderSettings() {
	const page = SETTINGS_PAGES.find((p) => p[0] === cfg.page),
		pane = $('.set-pane'),
		active = document.activeElement;
	const keep = active?.closest?.('#dialog')
		? { id: active.id, action: active.dataset.action, at: active.selectionStart }
		: null;
	const scroll = pane?.dataset.page === cfg.page ? pane.scrollTop : 0,
		navScroll = $('.set-nav')?.scrollTop || 0;
	$('#dialog').className = 'settings-dialog';
	$('#dialog-content').innerHTML =
		`<header class="set-head"><h2>Settings</h2><span class="spacer"></span>${ib('Close settings', 'close-dialog', 'close')}</header><div class="set-body"><nav class="set-nav" aria-label="Settings sections">${SETTINGS_PAGES.map(([id, label, , gap]) => btn(label, 'set-page:' + id, '', 'set-link' + (gap ? ' group-end' : ''), id === cfg.page ? 'aria-current="page"' : '')).join('')}</nav><section class="set-pane" data-page="${cfg.page}" aria-labelledby="set-title"><h2 id="set-title">${page[1]}</h2>${pageBodies[cfg.page]()}</section></div><footer class="set-foot">${settingsFoot(page)}</footer>`;
	$$('[data-cfg$=".key"],[data-cfg="tools.webKey"],[data-cfg="tools.slack"]').forEach(
		(input) => (input.disabled = true),
	);
	$('.set-pane').scrollTop = scroll;
	$('.set-nav').scrollTop = navScroll;
	const target =
		keep &&
		(keep.id ? $('#' + CSS.escape(keep.id)) : keep.action && $(`#dialog [data-action="${CSS.escape(keep.action)}"]`));
	if (target && !target.disabled) {
		target.focus({ preventScroll: true });
		if (keep.at !== null && keep.at !== undefined) {
			target.setSelectionRange(keep.at, keep.at);
		}
	}
}
function settingsFoot(page) {
	if (cfg.discard) {
		return `<span role="alert" class="gold">Unapplied changes will be lost.</span><span class="spacer"></span>${btn('Discard and close', 'set-discard', '', 'outline danger')}${btn('Keep editing', 'set-keep', '', 'outline')}`;
	}
	return `<span role="status" class="${cfg.message.startsWith('Apply failed') ? 'danger' : 'muted'}">${escapeHtml(cfg.message || 'Applies in Rook to: ' + page[2])}</span>${cfg.message.startsWith('Apply failed') ? btn('Retry', 'set-apply:' + cfg.page, 'refresh', 'outline') : ''}<span class="spacer"></span><span class="quiet">Prototype · resets on refresh</span>`;
}
function openSettings(page = 'general', opener = document.activeElement) {
	if (!$('#dialog').open) {
		cfg.opener = opener?.dataset?.action;
	}
	closeMenu();
	Object.assign(cfg, { page, message: '', discard: false, confirm: '' });
	renderSettings();
	if (!$('#dialog').open) {
		$('#dialog').showModal();
	}
	$('.set-link[aria-current]').focus();
}
// oxlint-disable-next-line no-unused-vars -- called from script.js
const settingsOpen = () => $('#dialog').open && $('#dialog').classList.contains('settings-dialog');
// Closing with unapplied edits asks first.
function closeSettings() {
	if (dirtyKeys().length && !cfg.discard) {
		cfg.discard = true;
		renderSettings();
		$('[data-action="set-keep"]').focus();
		return;
	}
	cfg.form = {};
	cfg.discard = false;
	$('#dialog').close();
}
function applySettings(page) {
	if (cfg.failNext) {
		cfg.failNext = false;
		cfg.message = 'Apply failed (simulated). Your edits are kept.';
		return;
	}
	dirtyKeys(page).forEach((key) => {
		cfg.applied[key] = cfg.form[key];
		delete cfg.form[key];
	});
	cfg.message = 'Applied in preview.';
}
function editMcp() {
	const label = (cfg.form['tools.mcpLabel'] || '').trim(),
		command = (cfg.form['tools.mcpCommand'] || '').trim();
	if (!label || !command) {
		$('#mcp-error').textContent = 'Label and command are required.';
		return false;
	}
	if (cfg.mcpEditing === undefined) {
		cfg.mcp.push([label, command, true]);
	} else {
		cfg.mcp[cfg.mcpEditing] = [label, command, cfg.mcp[cfg.mcpEditing][2]];
	}
	cfg.mcpEditing = undefined;
	delete cfg.form['tools.mcpLabel'];
	delete cfg.form['tools.mcpCommand'];
	return true;
}
const settingsActions = {
	'set-page': (page) => {
		Object.assign(cfg, { page, message: '', confirm: '', adding: false });
	},
	'set-apply': applySettings,
	'set-reset': (page) => {
		dirtyKeys(page).forEach((key) => delete cfg.form[key]);
		cfg.message = 'Unapplied edits reset.';
	},
	'set-confirm': (id) => {
		cfg.confirm = cfg.confirm === id ? '' : id;
	},
	'set-select-model': (name) => {
		cfg.selectedModel = name;
		cfg.confirm = '';
	},
	'set-adding': (on) => {
		cfg.adding = !!on;
	},
	'set-default-model': () => {
		cfg.defaultModel = S.model = cfg.selectedModel;
		renderCoder();
		cfg.message = 'Default applied in preview.';
	},
	'set-remove-model': () => {
		cfg.models = cfg.models.filter((model) => model[0] !== cfg.selectedModel);
		Object.keys(cfg.jobs).forEach((job) => (cfg.jobs[job] = cfg.jobs[job].filter((m) => m !== cfg.selectedModel)));
		if (S.model === cfg.selectedModel) {
			S.model = cfg.defaultModel;
			renderCoder();
		}
		cfg.selectedModel = cfg.defaultModel;
		cfg.confirm = '';
	},
	'set-add-named': () => {
		cfg.models.push([cfg.modelSearch, 'Ollama server']);
		cfg.modelSearch = '';
	},
	'set-prefer': (value) => {
		const [job, model] = value.split('/');
		cfg.jobs[job] = [model, ...cfg.jobs[job].filter((m) => m !== model)];
	},
	'set-unjob': (value) => {
		const [job, model] = value.split('/');
		cfg.jobs[job] = cfg.jobs[job].filter((m) => m !== model);
	},
	'set-jobs-reset': () => {
		Object.keys(cfg.jobs).forEach((job) => (cfg.jobs[job] = []));
		cfg.message = 'Defaults applied in preview.';
	},
	'set-account': (name) => {
		cfg.account = name || null;
	},
	'set-signout': (i) => {
		cfg.accounts[+i][1] = 'Example · signed out';
	},
	'set-remove-account': (i) => {
		cfg.accounts.splice(+i, 1);
		cfg.confirm = '';
	},
	'set-remove-memory': (i) => {
		cfg.memory.splice(+i, 1);
		cfg.confirm = '';
	},
	'set-remove-skill': (i) => {
		cfg.skills.splice(+i, 1);
		cfg.confirm = '';
	},
	'set-skills-all': () => {
		const on = !cfg.skills.every((s) => s[2]);
		cfg.skills.forEach((s) => (s[2] = on));
	},
	'set-skill-look': () => {
		cfg.skillLook = true;
	},
	'set-skill-add': () => {
		cfg.skills.push(['sample-skill', 'A fictional skill.', true]);
		cfg.skillLook = false;
	},
	'set-integration': (name) => {
		cfg.integration = cfg.integration === name ? '' : name;
	},
	'set-manifest': () => {
		cfg.message = 'Manifest copy is simulated; the clipboard is untouched.';
	},
	'set-mcp-edit': (i) => {
		cfg.mcpEditing = +i;
		cfg.form['tools.mcpLabel'] = cfg.mcp[+i][0];
		cfg.form['tools.mcpCommand'] = cfg.mcp[+i][1];
	},
	'set-remove-mcp': (i) => {
		cfg.mcp.splice(+i, 1);
		cfg.confirm = '';
		cfg.mcpEditing = undefined;
	},
};
Object.entries(settingsActions).forEach(
	([key, run]) =>
		(handlers[key] = (value) => {
			run(value);
			renderSettings();
		}),
);
handlers['set-mcp-add'] = () => {
	if (editMcp()) {
		renderSettings();
	}
};
handlers['set-discard'] = () => closeSettings();
handlers['set-keep'] = () => {
	cfg.discard = false;
	renderSettings();
};
handlers.settings = (page, el) => openSettings(page || 'general', el);
handlers['reset-panels'] = () => {
	['--side-width', '--coder-width', '--terminal-height'].forEach((name) =>
		document.documentElement.style.removeProperty(name),
	);
	notify('Panel widths reset.');
};

// Keep edits as they are typed, so switching pages never loses them.
function recordSetting(el) {
	const key = el.dataset.cfg,
		value = el.type === 'checkbox' ? el.checked : el.value;
	const stored = key in cfg.applied ? cfg.applied[key] : cfg.defaults[key];
	if (value === stored) {
		delete cfg.form[key];
	} else {
		cfg.form[key] = value;
	}
	const status = $('.apply-bar .hint', el.closest('.set-pane'));
	$$('.apply-bar .hint').forEach(
		(hint) => (hint.textContent = dirtyKeys(key.split('.')[0]).length ? 'Unapplied changes' : 'No changes'),
	);
	return status;
}
document.addEventListener('input', (e) => {
	if (e.target.dataset.cfg) {
		recordSetting(e.target);
	}
	if (e.target.id === 'model-search') {
		cfg.modelSearch = e.target.value;
		renderSettings();
	}
});
document.addEventListener('change', (e) => {
	const el = e.target,
		data = el.dataset;
	if (data.cfg) {
		recordSetting(el);
		return;
	}
	if (data.addModel) {
		if (el.checked) {
			cfg.models.push([data.addModel, data.account]);
		} else if (data.addModel !== cfg.defaultModel) {
			cfg.models = cfg.models.filter((m) => m[0] !== data.addModel);
		}
		renderSettings();
	}
	if (data.addJob && el.value) {
		cfg.jobs[data.addJob].push(el.value);
		renderSettings();
	}
	if (data.skill) {
		cfg.skills[+data.skill][2] = el.checked;
		renderSettings();
	}
	if (data.mcp) {
		cfg.mcp[+data.mcp][2] = el.checked;
		renderSettings();
	}
});
$('#dialog').addEventListener('close', () => {
	if (!$('#dialog').classList.contains('settings-dialog')) {
		return;
	}
	$('#dialog').className = '';
	cfg.form = {};
	cfg.discard = false;
	if (cfg.opener) {
		$(`[data-action="${CSS.escape(cfg.opener)}"]`)?.focus();
	}
});
