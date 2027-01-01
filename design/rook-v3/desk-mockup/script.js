'use strict';
const $ = (s, el = document) => el.querySelector(s);
const icons = {
	rook: '<path d="M4 3h4v4h3V3h4v4h3V3h4v7l-4 4v6h3v3H5v-3h3v-6l-4-4z"/>',
	search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 4 4"/>',
	note: '<path d="M6 3h9l4 4v14H6zM14 3v5h5M9 12h7m-7 4h5"/>',
	folder: '<path d="M3 6h7l2 2h9v12H3z"/>',
	chevron: '<path d="m9 5 7 7-7 7"/>',
	down: '<path d="m5 9 7 7 7-7"/>',
	plus: '<path d="M12 5v14M5 12h14"/>',
	close: '<path d="m6 6 12 12M6 18 18 6"/>',
	sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"/>',
	sync: '<path d="M20 9a8 8 0 0 0-14-3L3 9m0-6v6h6M4 15a8 8 0 0 0 14 3l3-3m0 6v-6h-6"/>',
	split: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M14 4v16"/>',
	expand: '<path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/>',
	collapse: '<path d="M3 8h5V3m13 5h-5V3M8 21v-5H3m13 5v-5h5"/>',
	lock: '<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3m-4 4v3"/>',
	link: '<path d="m9 15 6-6m-5 9-2 2a4 4 0 0 1-6-6l5-5a4 4 0 0 1 6 0m-2-3 2-2a4 4 0 0 1 6 6l-5 5a4 4 0 0 1-6 0"/>',
	star: '<path d="m12 3 3 6 6 1-4.5 4.5 1 6.5-5.5-3-5.5 3 1-6.5L3 10l6-1z"/>',
	inbox: '<path d="m6 4-3 9v7h18v-7l-3-9zM3 13h5l2 3h4l2-3h5"/>',
	book: '<path d="M4 3h15v18H6a2 2 0 0 1 0-4h13M4 3v16M8 7h7"/>',
	archive: '<path d="M4 8h16v13H4zM3 3h18v5H3zm6 10h6"/>',
	laptop: '<rect x="5" y="3" width="14" height="12" rx="1"/><path d="m5 15-3 5h20l-3-5"/>',
	server:
		'<rect x="4" y="3" width="16" height="7" rx="2"/><rect x="4" y="14" width="16" height="7" rx="2"/><path d="M7 6h1m-1 11h1m4-11h5m-5 11h5"/>',
	phone: '<rect x="6" y="2" width="12" height="20" rx="2"/><path d="M10 5h4m-3 14h2"/>',
	arrow: '<path d="M5 12h14m-6-6 6 6-6 6"/>',
	send: '<path d="m4 11 16-7-7 16-2-7zM11 13l9-9"/>',
	check: '<path d="m5 12 4 4L19 6"/>',
	code: '<path d="m8 5-6 7 6 7m8-14 6 7-6 7m-3-15-2 16"/>',
	chat: '<path d="M4 4h16v13H9l-5 4zM8 9h8m-8 4h5"/>',
	branch:
		'<circle cx="6" cy="4" r="2"/><circle cx="6" cy="20" r="2"/><circle cx="18" cy="6" r="2"/><path d="M6 6v12m0-3c0-6 12-1 12-7"/>',
	terminal: '<path d="m4 6 5 6-5 6m9 0h7"/>',
	dots: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
	edit: '<path d="m4 16 12-12 4 4L8 20H4zm10-10 4 4"/>',
	shield: '<path d="m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6zM8 12l3 3 5-6"/>',
	history: '<path d="M3 10a9 9 0 1 1 1 7M3 4v6h6m3-3v6l4 2"/>',
	attach: '<path d="m8 13 7-7a3 3 0 0 1 4 4L9 20a5 5 0 0 1-7-7L13 2m-7 13 8-8"/>',
	settings:
		'<path d="M4 6h16M4 12h16M4 18h16"/><circle cx="8" cy="6" r="2"/><circle cx="16" cy="12" r="2"/><circle cx="10" cy="18" r="2"/>',
};
function icon(name, cls = '') {
	return `<svg class="icon ${cls}" viewBox="0 0 24 24" aria-hidden="true">${icons[name] || icons.note}</svg>`;
}
const esc = (text) =>
	String(text).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const state = {
	view: 'agent',
	note: 'brief',
	sync: 'online',
	search: '',
	collapsed: false,
	file: 'SensorCard.tsx',
	terminal: 'tests',
	attached: false,
	attachedNote: null,
	messages: [],
	draft: '',
	edits: {},
	checks: { 'brief-0': true },
	reviewed: false,
	agentSent: false,
};
const notes = {
	brief: {
		title: 'Atlas — project brief',
		label: 'Project brief',
		category: 'Projects / Atlas',
		date: 'Today, 10:42',
		intro: 'A quiet dashboard for the garden. See what needs attention, then get back outside.',
		excerpt:
			'Missing readings are unknown, not zero. Keep the last known reading visible with its timestamp, and never imply that an offline sensor is healthy.',
		content: `<div class="callout">${icon('note')}<div><strong>Build for a glance, not a deep dive.</strong>The useful answer is “does anything need me?” Everything else can wait.</div></div><h2>The first useful version</h2><p class="muted">Three raised beds, one greenhouse, and a handful of sensors. Atlas brings moisture and temperature into one place without turning a garden into an operations room.</p><h2>Keep the boundaries small</h2><div class="checklist">{{checks}}</div><h2>When a reading is missing</h2><table class="note-table"><thead><tr><th>Signal</th><th>Display</th><th>Meaning</th></tr></thead><tbody><tr><td>Fresh reading</td><td><code>42% moisture</code></td><td>Seen within 15 min</td></tr><tr><td>Stale reading</td><td>Last seen 28 min ago</td><td>Keep its timestamp</td></tr><tr><td>No reading</td><td>Not available</td><td>Unknown, never zero</td></tr></tbody></table>`,
		checks: [
			'Show the garden before individual sensors',
			'Handle missing readings without false alarms',
			'Test a full morning with one sensor offline',
		],
		related: 'decisions',
	},
	decisions: {
		title: 'Small decisions, written down',
		label: 'Decisions',
		category: 'Projects / Atlas',
		date: 'Yesterday, 16:20',
		intro: 'A few durable choices for a deliberately small product.',
		excerpt:
			'Use a calm neutral state for unavailable sensors. Reserve warnings for a known condition that needs attention, not a gap in the data.',
		content: `<h2>Unavailable is a state, not an alarm</h2><p class="muted">A missing value should not become a reassuring green zero. Keep “not available” visible and let the last-seen timestamp do the explaining.</p><div class="callout">${icon('check')}<div><strong>Decision 004 · accepted</strong>Only a fresh reading can produce a moisture recommendation.</div></div><h2>Deliberate constraints</h2><table class="note-table"><thead><tr><th>Choice</th><th>Why</th></tr></thead><tbody><tr><td>One overview</td><td>No chart navigation for a morning check</td></tr><tr><td>Local time</td><td>Match the rhythm of the garden</td></tr><tr><td>Readable labels</td><td>Meaning must not depend on color</td></tr></tbody></table><h2>Revisit later</h2><p class="muted">History can come after the first week of real use. We do not need forecasts to tell us that the greenhouse sensor has stopped reporting.</p>`,
		related: 'brief',
	},
	field: {
		title: 'A morning in the greenhouse',
		label: 'Field notes',
		category: 'Projects / Atlas',
		date: 'May 18, 08:15',
		intro: 'The best interface is the one that makes sense with muddy hands and half a cup of coffee.',
		excerpt:
			'The greenhouse sensor loses contact when the door is closed. A visible last-seen time matters more than a bright status dot.',
		content: `<h2>What happened</h2><p class="muted">The greenhouse sensor stopped reporting for about twenty minutes. The garden was fine; the connection was not. That distinction needs to survive all the way to the overview.</p><div class="callout">${icon('note')}<div><strong>A useful detail</strong>The last known moisture was 42%. Showing “0%” would have sent me back with the watering can.</div></div><h2>Try next</h2><div class="checklist">{{checks}}</div><h2>Questions for the next pass</h2><p class="muted">Can I read the overview at arm’s length? Is the difference between a stale reading and an unavailable reading obvious without a legend?</p>`,
		checks: [
			'Move the receiver closer to the greenhouse',
			'Check contrast in direct sunlight',
			'Write down the last-seen behavior',
		],
		related: 'decisions',
	},
	inbox: {
		title: 'Ideas for the next rainy day',
		label: 'Rainy-day ideas',
		category: 'Inbox',
		date: 'Today, 09:10',
		intro: 'A small holding place. Not everything here needs to become a task.',
		excerpt: 'A weekly snapshot could help us see the garden change without checking a dashboard every day.',
		content: `<h2>Worth keeping</h2><p class="muted">A weekly snapshot of each bed, alongside its typical moisture range. A little more garden journal, a little less monitoring.</p><h2>Not for this version</h2><p class="muted">Automatic watering, push alerts, and weather predictions. Let the first version earn its place before adding more decisions.</p>`,
		related: 'brief',
	},
	library: {
		title: 'Patterns for calm interfaces',
		label: 'Calm interfaces',
		category: 'Library',
		date: 'May 16, 14:30',
		intro: 'Make the exceptional visible. Let the ordinary stay quiet.',
		excerpt:
			'Use hierarchy before color. A clear label and a useful timestamp usually tell the story better than a row of badges.',
		content: `<h2>Useful defaults</h2><p class="muted">Use hierarchy before color. A clear label and a useful timestamp usually tell the story better than a row of badges.</p><div class="callout">${icon('book')}<div><strong>Keep the language close to the work</strong>“Last seen” is more useful here than “connectivity degradation.”</div></div><h2>A test for every new surface</h2><p class="muted">Can someone understand the state without opening another panel? If not, move the explanation closer to the thing it explains.</p>`,
		related: 'decisions',
	},
	journal: {
		title: 'Shipping the small version',
		label: 'May 19 · shipping small',
		category: 'Journal',
		date: 'May 19, 18:10',
		intro: 'Today’s progress: fewer states, better labels, and one less assumption.',
		excerpt:
			'Leaving a reading empty is more honest than inventing a value. That is the main thing I want the first version to get right.',
		content: `<h2>What moved forward</h2><p class="muted">The overview now has a place for a sensor that has never reported. There is no made-up zero, and no alarming red dot. Just a clear explanation.</p><h2>Tomorrow</h2><p class="muted">Review the empty state with a real device switched off. Then stop and use the garden.</p>`,
		related: 'field',
	},
};
const demoCode = [
	`import { formatDistanceToNow } from 'date-fns';`,
	`import type { SensorReading } from './types';`,
	``,
	`type SensorCardProps = {`,
	`  name: string;`,
	`  reading: SensorReading | null;`,
	`};`,
	``,
	`export function SensorCard({`,
	`  name,`,
	`  reading,`,
	`}: SensorCardProps) {`,
	`  const moisture = reading?.moisture ?? null;`,
	`  const hasReading = moisture !== null;`,
	``,
	`  return (`,
	`    <article className="sensor-card">`,
	`      <header>`,
	`        <h2>{name}</h2>`,
	`        <SensorStatus reading={reading} />`,
	`      </header>`,
	``,
	`      <p className="sensor-value">`,
	`        {hasReading ? \`\${moisture}%\` : 'Not available'}`,
	`      </p>`,
	``,
	`      <p className="sensor-timestamp">`,
	`        {reading?.recordedAt`,
	`          ? formatDistanceToNow(reading.recordedAt, {`,
	`              addSuffix: true,`,
	`            })`,
	`          : 'Waiting for the first reading'}`,
	`      </p>`,
	`    </article>`,
	`  );`,
	`}`,
];
// The displayed code is fictional presentation content, not executed application code.
const files = {
	'SensorCard.tsx': demoCode,
	'SensorCard.test.tsx': [
		`import { render, screen } from '@testing-library/react';`,
		`import { SensorCard } from './SensorCard';`,
		``,
		`describe('SensorCard', () => {`,
		`  it('labels an unavailable reading', () => {`,
		`    render(<SensorCard name="Greenhouse" reading={null} />);`,
		`    expect(screen.getByText('Not available')).toBeVisible();`,
		`  });`,
		``,
		`  it('preserves a genuine zero', () => {`,
		`    const reading = { moisture: 0, recordedAt: new Date() };`,
		`    render(<SensorCard name="Bed one" reading={reading} />);`,
		`    expect(screen.getByText('0%')).toBeVisible();`,
		`  });`,
		`});`,
	],
	'types.ts': [
		`export type SensorReading = {`,
		`  moisture: number | null;`,
		`  temperature: number | null;`,
		`  recordedAt: Date;`,
		`};`,
		``,
		`export type Sensor = {`,
		`  id: string;`,
		`  name: string;`,
		`  zone: 'greenhouse' | 'raised-bed';`,
		`  latestReading: SensorReading | null;`,
		`};`,
	],
	'App.tsx': [
		`import { SensorCard } from './components/SensorCard';`,
		`import { useSensors } from './hooks/useSensors';`,
		``,
		`export function App() {`,
		`  const sensors = useSensors();`,
		``,
		`  return (`,
		`    <main aria-label="Garden overview">`,
		`      <h1>A little closer to the garden.</h1>`,
		`      <section className="sensor-grid">`,
		`        {sensors.map(sensor => (`,
		`          <SensorCard`,
		`            key={sensor.id}`,
		`            name={sensor.name}`,
		`            reading={sensor.latestReading}`,
		`          />`,
		`        ))}`,
		`      </section>`,
		`    </main>`,
		`  );`,
		`}`,
	],
};
function highlighted(line) {
	return esc(line)
		.replace(/\b(import|from|type|export|function|const|return|describe|it)\b/g, '<span class="kw">$1</span>')
		.replace(/(&#39;.*?&#39;)/g, '<span class="str">$1</span>')
		.replace(/\b(null|true|false)\b/g, '<span class="kw">$1</span>');
}
function saveLabel() {
	return state.sync === 'offline'
		? 'Saved locally · waiting to sync'
		: state.sync === 'conflict'
			? 'Saved locally · conflict needs review'
			: 'Saved on this device';
}
function syncLabel() {
	return state.sync === 'online' ? 'Desk synced' : state.sync === 'offline' ? 'Desk offline' : 'Desk conflict';
}
function nav() {
	const editor = ['agent', 'review', 'code'].includes(state.view);
	const standalone = state.view === 'standalone';
	return `<header class="global-nav"><div class="brand"><svg viewBox="0 0 27 26" aria-hidden="true">${icons.rook}</svg>${standalone ? 'Desk' : 'Rook'}${standalone ? '<span class="standalone-badge">standalone</span>' : ''}</div><nav class="global-links" aria-label="Workspace">${standalone ? `<button class="active" data-view="standalone">Notes</button><button data-view="connection">Connections</button><button data-view="agent">Back to Rook</button>` : `<button class="${editor ? 'active' : ''}" data-view="agent">${icon('code')} Editor</button><button class="${state.view === 'chat' ? 'active' : ''}" data-view="chat">${icon('chat')} Chat</button><button class="${['desk', 'connection'].includes(state.view) ? 'active' : ''}" data-view="desk">${icon('book')} Desk</button>`}</nav><button class="global-search" data-action="search">${icon('search')}<span>Search files, sessions, notes…</span><kbd>⌘ K</kbd></button><div class="global-end"><button class="sync-control" data-view="connection"><i class="dot ${state.sync !== 'online' ? 'offline' : ''}"></i>${syncLabel()}</button><button class="icon-button" data-action="theme" aria-label="Toggle light or dark theme" title="Toggle theme">${icon('sun')}</button><span class="avatar" aria-label="Fictional workspace profile">A</span></div></header>`;
}
function status() {
	const agent = ['agent', 'review', 'code'].includes(state.view);
	return `<footer class="status-bar"><div class="row"><button data-action="branch" class="status-button">${icon('branch')} atlas / sensor-states</button><span class="row">${icon(agent ? 'check' : 'note')} ${agent ? 'Working tree · 2 changed files' : saveLabel()}</span></div><div class="row"><span>${agent ? 'TypeScript · UTF-8' : 'Local Desk database'} </span><span class="row"><i class="dot ${state.sync !== 'online' ? 'offline' : ''}"></i>${state.sync === 'online' ? 'Synced · just now' : state.sync === 'offline' ? 'Waiting to sync' : 'Review sync conflict'}</span><span class="demo-status">Demo workspace</span></div></footer>`;
}
function fileSidebar() {
	return `<aside class="sidebar code-sidebar agent-files"><div class="sidebar-heading"><div class="row"><span class="workspace-icon">A</span><strong>Atlas</strong></div><button class="icon-button" data-action="project" aria-label="Project details">${icon('dots')}</button></div><div class="project-location">garden-sensor-dashboard</div><button class="task-shortcut" data-view="agent">${icon('chat')}<div>Missing sensor readings<small>Current session</small></div><i class="dot"></i></button><div class="row between explorer-label"><span>Explorer</span><button class="icon-button" data-action="find-file" aria-label="Find a file">${icon('search')}</button></div><div class="tree file-tree"><button data-action="folder">${icon('down')}${icon('folder')} atlas <span class="count">4</span></button><div class="nested"><button data-action="folder">${icon('down')}${icon('folder')} src</button><div class="nested"><button data-action="folder">${icon('down')}${icon('folder')} components</button>${['SensorCard.tsx', 'SensorCard.test.tsx'].map((f, i) => `<button class="file ${state.file === f ? 'selected' : ''}" data-file="${f}"><span class="ts">${i ? 'TS' : 'TSX'}</span>${f}<span class="modified">M</span></button>`).join('')}${['types.ts', 'App.tsx'].map((f) => `<button class="file ${state.file === f ? 'selected' : ''}" data-file="${f}"><span class="ts">TS</span>${f}</button>`).join('')}</div></div></div><div class="section-label">Working changes <span class="count-pill">2</span></div><button class="changes-summary" data-view="review"><span>${icon('branch')} sensor-states</span><span><b>+24</b><i>−6</i></span></button><div class="sidebar-bottom"><button class="desk-shortcut" data-view="code">${icon('book')}<div>Project notes<small>Desk · not shared with agent</small></div>${icon('chevron')}</button><button class="sidebar-settings" data-view="connection">${icon('settings')} Workspace connections</button></div></aside>`;
}
function terminal() {
	return `<div class="terminal agent-terminal"><div class="terminal-nav"><button class="${state.terminal === 'tests' ? 'active' : ''}" data-terminal="tests">Checks <span class="test-count">6</span></button><button class="${state.terminal === 'terminal' ? 'active' : ''}" data-terminal="terminal">Terminal</button><button class="${state.terminal === 'problems' ? 'active' : ''}" data-terminal="problems">Problems <span>0</span></button><span class="terminal-demo">Simulated output</span><button class="icon-button" data-action="test-detail" aria-label="Inspect sample test output">${icon('expand')}</button></div>${state.terminal === 'tests' ? `<div class="test-results"><span class="test-success">${icon('check')} All checks passed</span><span>6 tests in 2 files</span><span class="mono">384 ms</span></div><p><span class="mint">✓</span> SensorCard.test.tsx <span class="muted">— missing, null, zero & fresh readings</span></p><p><span class="mint">✓</span> sensorStatus.test.ts <span class="muted">— stale & unavailable states</span></p>` : state.terminal === 'terminal' ? `<p><span class="mint">atlas</span> <span class="subtle">❯</span> pnpm test --run</p><p>Test Files &nbsp;<span class="mint">2 passed (2)</span></p><p>Tests &nbsp;&nbsp;&nbsp;&nbsp;&nbsp; <span class="mint">6 passed (6)</span> · fictional output only</p>` : `<p>${icon('check')} No problems in this fictional workspace.</p><p class="subtle">No compiler or language server is connected.</p>`}</div>`;
}
function codeEditor(review = false) {
	return `<section class="editor-pane"><div class="editor-tabs"><button class="editor-tab ${state.file === 'SensorCard.tsx' ? 'active' : ''}" data-file="SensorCard.tsx"><span class="ts">TSX</span>SensorCard.tsx <span class="modified">M</span></button><button class="editor-tab second-tab ${state.file === 'SensorCard.test.tsx' ? 'active' : ''}" data-file="SensorCard.test.tsx"><span class="ts">TS</span>SensorCard.test.tsx <span class="modified">M</span></button><button class="icon-button editor-split" data-view="code" aria-label="Open Desk beside code" title="Open Desk beside code">${icon('split')}</button></div><div class="editor-path">src <span>/</span> components <span>/</span> ${esc(state.file)} <span>/</span> <b>${state.file === 'SensorCard.test.tsx' ? 'describe' : state.file === 'types.ts' ? 'SensorReading' : 'SensorCard'}</b><span class="read-only-label">Read-only concept</span></div>${review ? diffView() : `<div class="code-scroll"><ol class="code-list">${(files[state.file] || demoCode).map((l, i) => `<li class="${state.file === 'SensorCard.tsx' && [12, 13, 23, 31].includes(i) ? 'line-changed' : ''}">${highlighted(l.replaceAll('\\`', '`'))}</li>`).join('')}</ol></div>`}${terminal()}</section>`;
}
function diffView() {
	const test = state.file === 'SensorCard.test.tsx';
	return `<div class="diff-summary"><span>${icon('branch')} Proposed changes</span><span><b>+${test ? '18' : '6'}</b><i>−${test ? '0' : '6'}</i></span><button class="link" data-action="diff-help">Unified diff</button></div><div class="code-scroll diff-scroll"><div class="diff-hunk">@@ ${test ? 'new regression coverage' : '12,8 → 12,9'} @@</div>${test ? `<div class="diff-code">${files['SensorCard.test.tsx'].map((l, i) => `<div class="diff-line added"><span>${i + 1}</span><i>+</i><code>${highlighted(l)}</code></div>`).join('')}</div>` : `<div class="diff-code"><div class="diff-line"><span>12</span><i> </i><code>}: SensorCardProps) {</code></div><div class="diff-line removed"><span>13</span><i>−</i><code>  const moisture = reading?.moisture || 0;</code></div><div class="diff-line added"><span>13</span><i>+</i><code>  const moisture = reading?.moisture ?? null;</code></div><div class="diff-line added"><span>14</span><i>+</i><code>  const hasReading = moisture !== null;</code></div><div class="diff-line"><span>15</span><i> </i><code> </code></div><div class="diff-line"><span>16</span><i> </i><code>  return (</code></div><div class="diff-line"><span>17</span><i> </i><code>    &lt;article className="sensor-card"&gt;</code></div><div class="diff-elision">··· 5 unchanged lines</div><div class="diff-line"><span>23</span><i> </i><code>      &lt;p className="sensor-value"&gt;</code></div><div class="diff-line removed"><span>24</span><i>−</i><code>        {moisture}%</code></div><div class="diff-line added"><span>24</span><i>+</i><code>        {hasReading ? \`\${moisture}%\` : 'Not available'}</code></div><div class="diff-line"><span>25</span><i> </i><code>      &lt;/p&gt;</code></div><div class="diff-elision">··· 6 unchanged lines</div><div class="diff-line removed"><span>32</span><i>−</i><code>          : 'Just now'}</code></div><div class="diff-line added"><span>32</span><i>+</i><code>          : 'Waiting for the first reading'}</code></div><div class="diff-line"><span>33</span><i> </i><code>      &lt;/p&gt;</code></div></div>`}<div class="diff-annotation">${icon('chat')}<div><strong>Keep zero and unknown distinct.</strong><p>The nullish fallback preserves a valid 0% reading. Missing data gets its own explicit label.</p></div></div></div>`;
}
function agentPane() {
	return `<aside class="agent-pane"><header class="agent-pane-header"><div class="row">${icon('chat')}<strong>Agent</strong><span class="tag">Build</span></div><div class="row"><button class="icon-button" data-view="chat" aria-label="Expand agent chat">${icon('expand')}</button><button class="icon-button" data-action="session-menu" aria-label="Session options">${icon('dots')}</button></div></header><div class="agent-thread"><div class="agent-session-label"><span>Handle missing sensor readings</span><small>Today, 10:38</small></div><div class="agent-user">Handle missing sensor readings without showing a false zero. Keep the overview calm, and add regression tests.<span>10:38</span></div><div class="agent-reply"><div class="message-author"><span class="speaker">R</span>Rook <span class="subtle">/ agent</span></div><p>I’ll trace how readings reach the card, separate unknown from zero, and cover the edge cases.</p><div class="tool-stack"><button class="tool-call" data-tool="read"><span>${icon('check')}Read sensor components</span><small>3 files ${icon('chevron')}</small></button><button class="tool-call" data-tool="edit"><span>${icon('check')}Update missing-value states</span><small>2 files ${icon('chevron')}</small></button><button class="tool-call" data-tool="test"><span>${icon('check')}Run focused tests</span><small>6 passed ${icon('chevron')}</small></button></div><p>The fallback was treating <code>null</code> as <code>0</code>. Missing readings now say <strong>“Not available”</strong>; a genuine zero stays visible.</p><div class="agent-change-card"><div class="row between"><strong>Ready for your review</strong><span><b>+24</b> <i>−6</i></span></div><button data-file="SensorCard.tsx"><span class="ts">TSX</span> SensorCard.tsx <span>+6 −6</span></button><button data-file="SensorCard.test.tsx"><span class="ts">TS</span> SensorCard.test.tsx <span>+18</span></button><button class="review-action" data-view="review">${icon('branch')} Review 2 changed files ${icon('arrow')}</button></div><div class="agent-check-summary">${icon('check')} 6 tests passed <span>·</span> No new dependencies</div></div>${state.messages.map((m) => `<div class="agent-user">${esc(m.text)}</div><div class="agent-reply"><p>${esc(m.response)}</p></div>`).join('')}</div><div class="agent-composer"><div class="agent-context">${icon('code')} ${esc(state.file)}<button class="icon-button" data-action="attach" aria-label="Review a Desk excerpt to attach" title="Attach optional Desk excerpt">${icon('attach')}</button></div>${state.attached ? attachmentChip() : ''}<textarea id="agent-input" aria-label="Message the demo agent" placeholder="Ask for a change, or review the approach…">${esc(state.draft)}</textarea><footer><button class="model-select" data-action="model">${icon('shield')} Build mode ${icon('down')}</button><button class="send-button" data-action="send-agent" aria-label="Send demo message">${icon('arrow')}</button></footer><div class="demo-caption">Demo only — no model or tool calls</div></div></aside>`;
}
function agentWorkspace() {
	return `<div class="workspace agent-workspace">${fileSidebar()}<main class="coding-main"><div class="task-bar"><div><div class="task-eyebrow"><span class="tag mint">${icon('check')} ${state.reviewed ? 'Reviewed in preview' : 'Ready for review'}</span><span>Atlas / current session</span></div><h1>Handle missing sensor readings</h1><p>Make unknown data explicit. Keep real zero values intact.</p></div><div class="task-actions"><button class="button" data-action="task-plan">${icon('note')} Plan</button><button class="button ${state.view === 'review' ? '' : 'primary'}" data-view="review">${icon('branch')} Review changes <span class="keycap">2</span></button></div></div>${state.view === 'review' ? `<div class="review-context"><span>${icon('shield')} Review the proposal. Nothing is applied to a real project.</span><button class="button ${state.reviewed ? '' : 'primary'}" data-action="mark-reviewed">${icon('check')}${state.reviewed ? 'Reviewed in preview' : 'Mark reviewed'}</button></div>` : ''}<div class="coding-panels">${codeEditor(state.view === 'review')}${agentPane()}</div></main></div>`;
}
function noteButton(id) {
	return `<button class="${state.note === id ? 'selected' : ''}" data-note="${id}">${icon('note')}${esc(notes[id].label)}</button>`;
}
function noteSidebar() {
	const query = state.search.toLowerCase();
	return `<aside class="sidebar"><div class="sidebar-heading"><div class="row"><span class="workspace-icon">${icon('book')}</span><strong>Personal desk</strong></div><button class="icon-button" data-action="new-note" aria-label="Create sample note">${icon('plus')}</button></div><div class="sidebar-search">${icon('search')}<input id="note-search" aria-label="Filter notes" placeholder="Find a note…" value="${esc(state.search)}"></div><div id="note-tree" class="tree">${query ? filteredNotes(query) : noteTree()}</div><div class="sidebar-bottom"><div class="device-card"><div class="row">${icon('laptop')}<span>This PC · local copy</span><i class="dot ${state.sync !== 'online' ? 'offline' : ''}"></i></div><p>Your notes are available offline.</p><button data-view="connection">Desk connections ${icon('chevron')}</button></div></div></aside>`;
}
function noteTree() {
	return `<button data-note="inbox">${icon('inbox')}Inbox <span class="count">1</span></button><button data-action="favorites">${icon('star')}Favorites <span class="count">2</span></button><div class="section-label">Notebooks</div><button data-action="notebooks">${icon('down')}${icon('folder')}Projects</button><div class="nested"><button data-action="atlas-notes">${icon('down')}<span style="color:var(--lav)">${icon('folder')}</span>Atlas <span class="count">3</span></button><div class="nested">${['brief', 'decisions', 'field'].map(noteButton).join('')}</div></div><button data-note="library">${icon('book')}Library</button><button data-note="journal">${icon('history')}Journal</button><button data-action="archive">${icon('archive')}Archive <span class="count">0</span></button>${Object.keys(
		notes,
	)
		.filter((k) => k.startsWith('new'))
		.map(noteButton)
		.join('')}<div class="section-label">Pinned</div>${noteButton('brief')}`;
}
function filteredNotes(query) {
	const result = Object.keys(notes).filter((k) =>
		(notes[k].title + ' ' + notes[k].category).toLowerCase().includes(query),
	);
	return result.length
		? `<div class="search-summary">${result.length} matching notes</div>${result.map(noteButton).join('')}`
		: '<div class="empty">No matching notes.</div>';
}
function noteBody() {
	const n = notes[state.note];
	let content = n.content.replace(
		'{{checks}}',
		(n.checks || [])
			.map(
				(c, i) =>
					`<label class="check-item"><input type="checkbox" data-check="${state.note}-${i}" ${state.checks[state.note + '-' + i] ? 'checked' : ''}><span>${c}</span></label>`,
			)
			.join(''),
	);
	if (state.edits[state.note]) {
		content = `<div class="new-note-text">${esc(state.edits[state.note])}</div>`;
	}
	return `<article class="note-body"><div class="note-eyebrow">${icon('folder')} ${esc(n.category)}</div><h1>${esc(n.title)}</h1><div class="note-meta"><span class="avatar">A</span><span>Alex</span><span>·</span><span>${esc(n.date)}</span><span class="tag">Working note</span></div><p class="intro">${esc(n.intro)}</p>${content}<div class="related"><span class="subtle">Related note</span><button data-note="${n.related || 'brief'}">${icon('link')}${esc(notes[n.related || 'brief'].title)} ${icon('arrow')}</button></div></article>`;
}
function details() {
	return `<aside class="details-panel"><div class="details-title">Details</div><div class="detail-group"><label>Project reference</label><div class="project-reference"><span class="project-mark">A</span><div><strong>Atlas</strong><small>Garden sensor dashboard</small></div></div><button class="file-link" data-view="code">${icon('code')} src / SensorCard.tsx ${icon('arrow')}</button></div><div class="detail-group"><label>Tags</label><span class="tag lav"># atlas</span><span class="tag"># product</span><span class="tag"># working-note</span></div><div class="detail-group"><label>Linked from</label><button class="backlink" data-note="decisions">${icon('link')} Small decisions, written down</button><button class="backlink" data-note="field">${icon('link')} A morning in the greenhouse</button></div><div class="detail-group privacy"><label>Agent access</label><div class="row">${icon('lock')}<strong>Not shared</strong></div><p>Notes stay separate from the agent. Share only an excerpt you choose to attach.</p><button class="button" data-action="attach">${icon('attach')} Review an excerpt</button></div><div class="detail-group"><label>On this device</label><p>${saveLabel()}</p><p class="subtle">${state.sync === 'online' ? 'Synced with Main PC · just now' : 'Changes remain in this local database.'}</p><button class="link" data-view="connection" style="padding:0;font-size:11px">Connection details ${icon('chevron')}</button></div></aside>`;
}
function deskWorkspace() {
	return `${state.view === 'standalone' ? `<div class="standalone-banner"><span>${icon('server')} Standalone Desk on Main PC · continues running when Rook is closed</span><button data-action="phone">Phone web preview ${icon('phone')}</button></div>` : ''}<div class="workspace">${noteSidebar()}<main class="main-note"><div class="note-toolbar"><div class="breadcrumb">${icon('book')}<span>Desk</span>${icon('chevron')}<span class="current">${esc(notes[state.note].label)}</span></div><div class="toolbar-actions"><button data-action="edit-note" aria-label="Edit sample note">${icon('edit')}</button><button data-view="code">${icon('split')}<span class="beside-label">Open beside code</span></button><button class="icon-button" data-action="note-options" aria-label="Note options">${icon('dots')}</button></div></div><div class="note-scroll">${noteBody()}</div></main>${details()}</div>`;
}
function besideWorkspace() {
	return `<div class="workspace">${fileSidebar()}<main class="editor-pane"><div class="beside-task"><span>${icon('chat')} Handle missing sensor readings</span><button data-view="agent">Return to agent ${icon('arrow')}</button></div>${codeEditor()}</main><aside class="beside-note ${state.collapsed ? 'collapsed-note' : ''}">${state.collapsed ? `<button class="icon-button" data-action="collapse-note" aria-label="Expand Desk pane">${icon('split')}</button><span>Desk · ${esc(notes[state.note].label)}</span>` : `<div class="note-toolbar"><div class="row">${icon('book')}<strong>Desk</strong><span class="tag">Not shared</span></div><div class="row"><button class="icon-button" data-action="collapse-note" aria-label="Collapse Desk pane">${icon('collapse')}</button><button class="icon-button" data-view="desk" aria-label="Open full Desk workspace">${icon('expand')}</button></div></div><div class="note-scroll">${noteBody()}</div><div class="beside-context"><span>${icon('lock')} Only context you choose.</span><button class="button" data-action="attach">${icon('attach')} Attach excerpt</button></div>`}</aside></div>`;
}
function attachmentChip() {
	return `<div class="attachment-chip">${icon('note')}${esc(notes[state.attachedNote || state.note].label)} · excerpt<button data-action="remove-attachment" aria-label="Remove attached excerpt">${icon('close')}</button></div>`;
}
function chatWorkspace() {
	return `<div class="workspace"><aside class="sidebar chat-sidebar"><div class="sidebar-heading"><strong>Sessions</strong><button class="icon-button" data-action="new-session" aria-label="New sample session">${icon('plus')}</button></div><div class="section-label">Atlas · today</div><div class="tree"><button class="session selected" data-action="current-session">Handle missing sensor readings<small>2 changed files · ready for review</small></button><button class="session" data-action="past-session">Map the garden overview<small>Earlier · sample session</small></button></div><div class="sidebar-bottom"><div class="device-card"><div class="row">${icon('lock')} Context is explicit</div><p>Desk notes are not read automatically.</p><button data-view="agent">Return to editor ${icon('arrow')}</button></div></div></aside><main class="chat-main"><div class="note-toolbar"><div class="breadcrumb">${icon('chat')}<span class="current">Handle missing sensor readings</span></div><button class="button" data-view="review">${icon('branch')} Review changes</button></div><div class="chat-scroll"><div class="chat-conversation"><div class="chat-intro">${icon('shield')} Demo only — no model call. No notes are read automatically.</div><div class="message user-message"><p>Handle missing sensor readings without showing a false zero. Keep the overview calm, and add regression tests.</p></div><div class="message"><div class="message-author"><span class="speaker">R</span>Rook <span class="subtle">/ demo agent</span></div><p>The proposed change keeps missing values separate from a real 0%. It also labels sensors that have never reported, instead of implying they were seen just now.</p><p>The sample check run covers missing, null, zero, fresh, stale, and unavailable readings. The two changed files are ready for review.</p><button class="button" data-view="review">${icon('branch')} Review 2 changed files <span class="tag mint">6 checks passed</span></button></div><div class="context-suggestion"><div class="row"><span class="subtle">Optional context from Desk</span>${icon('lock')}<span class="subtle">Not shared</span></div><div class="excerpt-card"><header><span class="row">${icon('note')}${esc(notes[state.note].title)}</span><span class="tag">Excerpt</span></header><blockquote>“${esc(notes[state.note].excerpt)}”</blockquote><footer><span>Only sent after you review, attach, and send.</span><button class="button" data-action="attach">${icon('attach')} Attach excerpt</button></footer></div></div>${state.messages.map((m) => `<div class="message user-message"><p>${esc(m.text)}</p>${m.attached ? `<small class="muted">Attached: ${esc(m.attached)} · excerpt only</small>` : ''}</div><div class="message"><div class="message-author"><span class="speaker">R</span>Rook <span class="subtle">/ canned demo response</span></div><p>${esc(m.response)}</p></div>`).join('')}</div></div><div class="composer-area"><div class="composer">${state.attached ? attachmentChip() : ''}<textarea id="chat-input" aria-label="Message the demo agent" placeholder="Ask a follow-up, or add context…">${esc(state.draft)}</textarea><footer><button class="icon-button" data-action="attach" aria-label="Attach optional note excerpt">${icon('attach')}</button><span>Demo session · no network</span><button class="button primary" data-action="send-agent">Send ${icon('arrow')}</button></footer></div><div class="composer-caption">Attachment consent exists only in this prototype.</div></div></main><aside class="details-panel chat-detail"><div class="details-title">Session context</div><div class="detail-group"><label>Project</label><div class="project-reference"><span class="project-mark">A</span><div><strong>Atlas</strong><small>sensor-states</small></div></div></div><div class="detail-group"><label>Changed files</label><button class="backlink" data-file="SensorCard.tsx">${icon('code')}SensorCard.tsx</button><button class="backlink" data-file="SensorCard.test.tsx">${icon('code')}SensorCard.test.tsx</button></div><div class="detail-group privacy"><label>Desk access</label><div class="row">${icon('lock')}Not shared by default</div><p>Browsing a note does not make it agent context. An attachment sends only the reviewed excerpt.</p><button class="button" data-view="desk">Open Desk</button></div></aside></div>`;
}
function connections() {
	return `<div class="workspace"><aside class="sidebar"><div class="sidebar-heading"><strong>Connections</strong></div><div class="tree"><button class="selected" data-view="connection">${icon('sync')}Desk sync</button><button data-view="desk">${icon('book')}Back to notes</button><button data-view="agent">${icon('code')}Back to editor</button></div><div class="sidebar-bottom"><div class="device-card"><div class="row">${icon('shield')}Preview environment</div><p>No credentials, connections, or real databases.</p></div></div></aside><main class="connection-scroll"><div class="connection-content"><div class="connection-title"><div><span class="eyebrow">Desk / connections</span><h1>One notebook. Your own devices.</h1><p>Main PC hosts Desk independently of Rook. Other PCs keep their own local database and exchange changes through Desk sync.</p></div><button class="button" data-view="standalone">Open standalone Desk ${icon('arrow')}</button></div><div class="simulation"><div class="row">${icon('settings')}<span>Simulate this PC</span><span class="tag">Preview only</span></div><div class="segmented" aria-label="Connection simulation">${['online', 'offline', 'conflict'].map((s) => `<button class="${state.sync === s ? 'active' : ''}" data-sync="${s}" aria-pressed="${state.sync === s}">${s[0].toUpperCase() + s.slice(1)}</button>`).join('')}</div></div><div class="topology"><div class="server-card"><div class="row"><span class="device-icon">${icon('server')}</span><div><h3>Main PC / Desk server</h3><small>Hosted service · one database</small></div><span class="tag mint">Available</span></div><p>Runs on its own. Rook does not need to be open.</p><code>desk.home.example <span class="subtle">· fictional address</span></code></div><div class="connection-lines"><span>Desk sync to PCs · web access for phone</span></div><div class="device-grid"><div class="device-node current">${icon('laptop')}<h3>This PC / local copy</h3><p>Rook on this PC<br>Separate local Desk database</p><span class="tag ${state.sync === 'online' ? 'mint' : ''}">${state.sync === 'online' ? 'Synced · works offline' : state.sync === 'offline' ? 'Offline · changes kept locally' : 'Conflict · review needed'}</span></div><div class="device-node">${icon('laptop')}<h3>Other PC / local copy</h3><p>Rook on another PC<br>Its own local Desk database</p><span class="tag">Via Desk sync</span></div><div class="device-node">${icon('phone')}<button class="icon-button" data-action="phone" aria-label="Open phone web preview">${icon('expand')}</button><h3>Phone / web access</h3><p>Browser → hosted Desk<br>Requires a connection to the host</p><span class="tag">Web access · no local sync</span></div></div></div>${state.sync === 'offline' ? `<div class="status-notice"><strong>Saved locally · waiting to sync</strong>You can keep reading and editing notes on this PC. Changes stay in its local database until the simulated connection returns. This does not provide offline phone access.</div>` : state.sync === 'conflict' ? `<div class="status-notice"><div class="row between"><div><strong>Two versions of “Atlas — project brief”</strong>Nothing is overwritten. Compare the proposed conflict states.</div><button class="button" data-action="conflict">Compare versions ${icon('arrow')}</button></div></div>` : ''}<div class="connection-bottom"><section><h3>Local first, not a shared database file.</h3><p>Each Desk instance owns one database. PCs exchange changes via sync; they do not open the same database over a network share.</p><p>Closing Rook stops that embedded local copy, not the independently hosted Desk service on Main PC.</p></section><section><div class="setting-row"><span>Instance</span><span>This PC · embedded Desk</span></div><div class="setting-row"><span>Host</span><code>desk.home.example</code></div><div class="setting-row"><span>Note access for agent</span><span>Explicit excerpt attachment only</span></div><div class="setting-row"><span>Connection state</span><span>Simulated · no setup performed</span></div></section></div></div></main></div>`;
}
function render() {
	const previousThread = $('.agent-thread');
	const previousScroll = previousThread?.scrollTop;
	document
		.querySelectorAll('.scenarios [data-view]')
		.forEach((b) =>
			b.classList.toggle(
				'active',
				b.dataset.view === state.view ||
					(b.dataset.view === 'desk' && ['connection', 'standalone'].includes(state.view)),
			),
		);
	$('#app').innerHTML =
		nav() +
		(['agent', 'review'].includes(state.view)
			? agentWorkspace()
			: state.view === 'code'
				? besideWorkspace()
				: state.view === 'chat'
					? chatWorkspace()
					: state.view === 'connection'
						? connections()
						: deskWorkspace()) +
		status();
	// Open at the latest agent activity; preserve the reader's position during interaction.
	const thread = $('.agent-thread');
	if (thread) {
		thread.scrollTop = previousScroll ?? thread.scrollHeight;
	}
}
function setView(v) {
	state.view = v;
	render();
}
function toast(message) {
	$('#toast').textContent = message;
	$('#toast').classList.add('show');
	clearTimeout(toast.timer);
	toast.timer = setTimeout(() => $('#toast').classList.remove('show'), 3400);
}
let modalReturnFocus = null;
function modal(title, subtitle, body, footer = '', wide = false) {
	const d = $('#dialog');
	modalReturnFocus = document.activeElement;
	d.classList.toggle('wide', wide);
	$('#dialog-content').innerHTML =
		`<header class="dialog-head"><div><h2 id="dialog-title">${title}</h2><p>${subtitle}</p></div><button class="icon-button" data-action="close-dialog" aria-label="Close dialog">${icon('close')}</button></header><div class="dialog-body">${body}</div>${footer ? `<footer class="dialog-footer">${footer}</footer>` : ''}`;
	if (!d.open) {
		d.showModal();
	}
}
function closeModal() {
	$('#dialog').close();
	if (modalReturnFocus?.isConnected) {
		modalReturnFocus.focus();
	}
}
function explain(title, text) {
	modal(
		title,
		'Concept detail · fictional workspace',
		`<p>${text}</p>`,
		`<button class="button" data-action="close-dialog">Got it</button>`,
	);
}
function attachDialog() {
	const n = notes[state.note];
	modal(
		'Choose what the agent sees',
		'Optional context · no automatic note access',
		`<div class="row between"><span class="row">${icon('note')} ${esc(n.title)}</span><span class="tag">Excerpt only</span></div><div class="excerpt-preview">${esc(n.excerpt)}</div><div class="consent-notice">${icon('lock')}<span>Only this excerpt will be attached to your next message. The full note, other notes, tags, and backlinks remain private. Nothing is sent until you press Send.</span></div><p style="margin:17px 0 0;font-size:10px">Demo only — no model call. Consent is held in this page’s memory only.</p>`,
		`<button class="button" data-action="close-dialog">Cancel</button><button class="button primary" data-action="confirm-attach">${icon('attach')}Attach this excerpt</button>`,
	);
}
function designNotes() {
	modal(
		'Rook, with the agent at the center.',
		'Design notes / interaction study 01',
		`<p>The primary loop is task → agent work → inspect code → review changes. Desk is optional context beside that loop, not the organizing center of the IDE.</p><div class="palette">${[
			['#040405', 'Shell'],
			['#101114', 'Work'],
			['#9eeab7', 'Current'],
			['#b9d7ff', 'Focus'],
			['#c1b3ff', 'Notebook'],
		]
			.map(([c, t]) => `<div><div class="swatch" style="background:${c}"></div><small>${t}</small></div>`)
			.join(
				'',
			)}</div><div class="design-section"><h3>Work is visible. Control stays with you.</h3><p>Code and agent activity share the primary workspace. Tool calls expose their sample details, test output is close to the changes, and review is a deliberate action. No real commands run.</p></div><div class="design-section"><h3>Embedded is not dependent.</h3><p>Desk can be a local offline-capable copy in Rook, or an independent hosted service on Main PC. Each instance has its own database and uses sync. Phone access is through the hosted web UI, not native or offline sync.</p></div><div class="design-section"><h3>Context is a choice.</h3><p>Opening a note never grants agent access. Only a reviewed excerpt becomes an attachment, and only Send produces a canned demo response.</p></div><div class="design-section"><h3>Scope of this study</h3><p>Local static HTML, CSS, and JavaScript. Fictional Atlas content, no dependencies or external assets, no model calls or repository edits. All changes reset on reload. Geist and Geist Mono are bundled locally.</p></div>`,
		'',
		true,
	);
}
function phonePreview() {
	modal(
		'Desk in the phone browser',
		'Presentation preview · fictional content',
		`<div class="phone-wrap"><div class="phone-copy"><h3>Your hosted notes.<br>No IDE required.</h3><p>The phone opens the Desk web interface served by Main PC. Rook can be closed on every PC.</p><p>The phone needs to reach that host. This concept does not claim a native app, a local phone database, or offline phone synchronization.</p><span class="tag">Online web access only</span></div><div class="phone-frame"><div class="phone-status"><span>9:41</span><span>Wi-Fi · 100%</span></div><div class="phone-address">${icon('lock')} desk.home.example</div><div class="phone-nav"><span>Desk</span><span class="tag mint">Web</span></div><div class="phone-content"><span class="eyebrow">Projects / Atlas</span><h2>${esc(notes[state.note].title)}</h2><p>${esc(notes[state.note].intro)}</p><div class="callout">Missing readings are unknown, not zero. Keep the last known timestamp.</div><p class="subtle">Connected to Main PC<br>Fictional phone presentation</p></div></div></div>`,
		'',
		true,
	);
}
function searchModal() {
	modal(
		'Go to…',
		'Files, sessions, and fictional notes · ⌘ / Ctrl K',
		`<input id="global-query" class="full" aria-label="Search workspace" placeholder="Search Atlas…" autocomplete="off"><div id="global-results" class="search-results">${searchResults('')}</div>`,
	);
	setTimeout(() => $('#global-query').focus(), 0);
}
function searchResults(q) {
	const results = [
		...Object.keys(files).map((f) => ({ name: f, category: 'Project file', attr: `data-file="${f}"` })),
		{ name: 'Handle missing sensor readings', category: 'Agent session', attr: 'data-view="agent"' },
		...Object.keys(notes).map((k) => ({ name: notes[k].title, category: 'Desk note', attr: `data-note="${k}"` })),
	].filter((r) => r.name.toLowerCase().includes(q.toLowerCase()));
	return (
		results
			.map(
				(r) =>
					`<button ${r.attr} data-search-result="true"><span>${esc(r.name)}</span><small>${r.category}</small></button>`,
			)
			.join('') || '<p class="muted">No results in this fictional workspace.</p>'
	);
}
function sendMessage() {
	const input = $('#agent-input') || $('#chat-input');
	const text = input?.value.trim() || '';
	if (!text && !state.attached) {
		toast('Write a message, or attach an excerpt first.');
		input?.focus();
		return;
	}
	const attached = state.attached ? notes[state.attachedNote].title : null;
	state.messages.push({
		text: text || 'Use this excerpt as context for the review.',
		attached,
		response: attached
			? 'Demo response: the selected excerpt is attached to this message only. Its guidance agrees with the proposed null-safe fallback. No other Desk notes were accessed, and no real code was changed.'
			: 'Demo response: I would check the requested behavior against the proposed diff and add coverage where needed. This is a canned response; no model or tools were called.',
	});
	state.attached = false;
	state.attachedNote = null;
	state.draft = '';
	render();
	const scroll = $('.agent-thread') || $('.chat-scroll');
	if (scroll) {
		scroll.scrollTop = scroll.scrollHeight;
	}
}
const actions = {
	theme: () => {
		document.documentElement.dataset.theme = document.documentElement.dataset.theme === 'light' ? 'dark' : 'light';
	},
	design: designNotes,
	search: searchModal,
	'find-file': searchModal,
	'close-dialog': closeModal,
	attach: attachDialog,
	phone: phonePreview,
	'confirm-attach': () => {
		state.attached = true;
		state.attachedNote = state.note;
		closeModal();
		if (!['chat', 'agent', 'review'].includes(state.view)) {
			state.view = 'chat';
		}
		render();
		toast('Excerpt attached to your draft. Nothing sent.');
	},
	'remove-attachment': () => {
		state.attached = false;
		state.attachedNote = null;
		render();
	},
	'send-agent': sendMessage,
	'collapse-note': () => {
		state.collapsed = !state.collapsed;
		render();
	},
	branch: () =>
		explain(
			'A task-scoped branch',
			'<strong>atlas / sensor-states</strong> is an invented working branch. The preview does not open, create, switch, or modify any real repository.',
		),
	project: () =>
		explain(
			'Atlas',
			'A fictional garden sensor dashboard built with TypeScript. This project exists only as interface content in this prototype.',
		),
	folder: () =>
		explain(
			'Project explorer',
			'This compact preview includes four sample source files. Choose a file to inspect it; filesystem changes and folder operations are outside this design study.',
		),
	model: () =>
		explain(
			'Build mode',
			'The proposed agent can investigate, propose edits, and report checks. In this study there is no model selected, no provider connection, and no permission to run tools. All activity is prewritten fictional content.',
		),
	'session-menu': () =>
		explain(
			'Session controls',
			'Proposed session controls: rename, export a conversation, and archive. This prototype keeps one local, fictional task; it does not save a real session.',
		),
	'task-plan': () =>
		modal(
			'Handle missing sensor readings',
			'Proposed plan · fictional task',
			`<div class="plan-list"><p>${icon('check')} Trace the reading from sensor type to card.</p><p>${icon('check')} Preserve genuine zero values with a nullish fallback.</p><p>${icon('check')} Give unavailable data an honest label and timestamp.</p><p>${icon('check')} Cover the six representative reading states.</p></div><div class="callout">${icon('shield')}<div>All steps and results are simulated for the design. No project files have been edited.</div></div>`,
			`<button class="button primary" data-action="open-review">Review proposal ${icon('arrow')}</button>`,
		),
	'open-review': () => {
		closeModal();
		setView('review');
	},
	'mark-reviewed': () => {
		state.reviewed = !state.reviewed;
		render();
		toast(state.reviewed ? 'Marked reviewed in this preview. No real files were applied.' : 'Review marker cleared.');
	},
	'test-detail': () =>
		modal(
			'Checks / sample output',
			'Simulated test results — no tests were executed',
			`<div class="test-detail-list">${['renders unavailable when reading is missing', 'renders unavailable when moisture is null', 'preserves a genuine zero-percent value', 'formats a fresh reading', 'retains a stale reading and its timestamp', 'labels a sensor that has never reported'].map((t) => `<p class="row">${icon('check')}${t}</p>`).join('')}</div><div class="excerpt-preview mono">Test Files &nbsp; 2 passed (2)<br>Tests &nbsp;&nbsp;&nbsp;&nbsp;&nbsp; 6 passed (6)<br>Duration &nbsp;&nbsp; 384 ms<br><br>Fictional output for interface review.</div>`,
		),
	'diff-help': () =>
		explain(
			'Unified diff',
			'Green lines are additions; red lines are removals. Line numbers and + / − markers keep the comparison readable without relying on color. This is a static proposed diff, not a live repository change.',
		),
	'current-session': () => toast('This is the current fictional session.'),
	'new-session': () =>
		explain(
			'A new session',
			'In the product, this would create a new task with an explicit working directory and context. The design study keeps the Atlas task so the code, review, and conversation stay connected.',
		),
	'past-session': () =>
		explain(
			'Map the garden overview',
			'Earlier sample session: establish a grid of sensor cards grouped by garden zone. No current changes belong to that session. Return to the active task to inspect the proposed missing-reading behavior.',
		),
	favorites: () =>
		modal(
			'Favorites',
			'Pinned fictional notes',
			`<div class="search-results">${['brief', 'decisions'].map((k) => `<button data-note="${k}" data-search-result="true">${esc(notes[k].title)}${icon('star')}</button>`).join('')}</div>`,
		),
	notebooks: () =>
		explain(
			'Notebooks',
			'Projects contains the Atlas notebook. Library and Journal hold supporting reference and daily writing. This is a deliberately small fictional collection.',
		),
	'atlas-notes': () => {
		state.note = 'brief';
		render();
	},
	archive: () =>
		explain(
			'The archive is empty',
			'Archived notes would remain searchable without occupying the active notebook tree. There are no archived notes in this fictional collection.',
		),
	'note-options': () =>
		modal(
			'Note actions',
			'Local preview only',
			`<div class="search-results"><button data-action="edit-note">Edit sample text ${icon('edit')}</button><button data-action="attach">Review an excerpt for the agent ${icon('attach')}</button><button data-view="connection" data-search-result="true">Connection details ${icon('sync')}</button></div>`,
		),
	'new-note': () =>
		modal(
			'Create a sample note',
			'Stored only in this page’s memory',
			`<label class="dialog-label" for="new-title">Title</label><input class="full" id="new-title" placeholder="A thought worth keeping" maxlength="90"><label class="dialog-label" for="new-body">Note</label><textarea id="new-body" placeholder="Write a little context…"></textarea>`,
			`<button class="button" data-action="close-dialog">Cancel</button><button class="button primary" data-action="create-note">Create sample note</button>`,
		),
	'create-note': () => {
		const title = $('#new-title').value.trim();
		if (!title) {
			$('#new-title').focus();
			return;
		}
		const id = 'new' + Date.now();
		const body = $('#new-body').value.trim();
		notes[id] = {
			title,
			label: title,
			category: 'Inbox',
			date: 'Just now',
			intro: 'A new note in this fictional workspace.',
			excerpt: body.slice(0, 400) || 'No excerpt written yet.',
			content: `<div class="new-note-text">${esc(body || 'Your note is ready to edit.')}</div>`,
			related: 'brief',
		};
		state.note = id;
		closeModal();
		setView('desk');
		toast(saveLabel() + ' · prototype memory only');
	},
	'edit-note': () =>
		modal(
			'Edit sample note',
			'Only the prototype is changed; nothing is saved to Desk.',
			`<label class="dialog-label" for="edit-body">${esc(notes[state.note].title)}</label><textarea id="edit-body">${esc(state.edits[state.note] || notes[state.note].excerpt)}</textarea><p>Saving replaces this sample note’s body in the preview. Reloading resets the content.</p>`,
			`<button class="button" data-action="close-dialog">Cancel</button><button class="button primary" data-action="save-note">Save in preview</button>`,
		),
	'save-note': () => {
		state.edits[state.note] = $('#edit-body').value;
		notes[state.note].excerpt = $('#edit-body').value.slice(0, 400);
		closeModal();
		render();
		toast(saveLabel() + ' · prototype memory only');
	},
	conflict: () =>
		modal(
			'Compare the three versions',
			'Proposed conflict UI · no overwrite',
			`<p>Both PCs edited the same passage after the last shared version.</p><div class="conflict-compare"><section><h3>Original</h3><p>Keep a reading visible for 15 minutes.</p></section><section><h3>This device</h3><p>Keep a reading visible for 20 minutes, with its timestamp.</p></section><section><h3>Other device</h3><p>Keep the last reading visible; mark it stale after 15 minutes.</p></section></div><div class="consent-notice">${icon('shield')}<span>Preview only; resolution not applied. Original and competing versions remain available. This dialog cannot overwrite any note.</span></div>`,
			`<button class="button" data-action="close-dialog">Leave unresolved</button><button class="button" data-action="resolution-detail">Preview resolution flow</button>`,
			true,
		),
	'resolution-detail': () =>
		explain(
			'A deliberate resolution step',
			'A full implementation would let a person compose a merged version, inspect the exact result, and confirm before syncing it. That merge is not implemented here. The conflict remains unresolved in this preview.',
		),
};
document.addEventListener('click', (event) => {
	const b = event.target.closest('button');
	if (!b) {
		return;
	}
	if (b.dataset.searchResult) {
		closeModal();
	}
	if (b.dataset.view) {
		setView(b.dataset.view);
		return;
	}
	if (b.dataset.note) {
		state.note = b.dataset.note;
		if (!['desk', 'standalone', 'code'].includes(state.view)) {
			state.view = 'desk';
		}
		render();
		return;
	}
	if (b.dataset.file) {
		state.file = b.dataset.file;
		if (!['agent', 'review', 'code'].includes(state.view)) {
			state.view = 'agent';
		}
		render();
		return;
	}
	if (b.dataset.sync) {
		state.sync = b.dataset.sync;
		render();
		return;
	}
	if (b.dataset.terminal) {
		state.terminal = b.dataset.terminal;
		render();
		return;
	}
	if (b.dataset.tool) {
		const t = b.dataset.tool;
		if (t === 'test') {
			actions['test-detail']();
		} else if (t === 'read') {
			modal(
				'Read sensor components',
				'Simulated agent activity · no file access',
				`<div class="search-results">${['SensorCard.tsx', 'types.ts', 'SensorCard.test.tsx'].map((f) => `<button data-file="${f}" data-search-result="true"><span>${icon('code')} ${f}</span><small>Inspect sample</small></button>`).join('')}</div><p style="margin-top:20px">The sample investigation found a boolean fallback that collapses missing readings and real zero values into the same display.</p>`,
			);
		} else {
			actions['task-plan']();
		}
		return;
	}
	if (b.dataset.action && actions[b.dataset.action]) {
		actions[b.dataset.action]();
	}
});
document.addEventListener('input', (event) => {
	if (event.target.id === 'note-search') {
		state.search = event.target.value;
		$('#note-tree').innerHTML = state.search ? filteredNotes(state.search.toLowerCase()) : noteTree();
	}
	if (event.target.id === 'global-query') {
		$('#global-results').innerHTML = searchResults(event.target.value);
	}
	if (['agent-input', 'chat-input'].includes(event.target.id)) {
		state.draft = event.target.value;
	}
});
document.addEventListener('change', (event) => {
	if (event.target.dataset.check) {
		state.checks[event.target.dataset.check] = event.target.checked;
		toast(saveLabel() + ' · prototype memory only');
	}
});
document.addEventListener('keydown', (event) => {
	if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
		event.preventDefault();
		searchModal();
	}
	if (
		(event.metaKey || event.ctrlKey) &&
		event.key === 'Enter' &&
		['agent-input', 'chat-input'].includes(event.target.id)
	) {
		event.preventDefault();
		sendMessage();
	}
});
$('#dialog').addEventListener('click', (event) => {
	if (event.target === $('#dialog')) {
		const r = $('#dialog').getBoundingClientRect();
		if (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom) {
			closeModal();
		}
	}
});
$('#dialog').addEventListener('close', () => {
	if (modalReturnFocus?.isConnected) {
		modalReturnFocus.focus();
	}
});
render();
