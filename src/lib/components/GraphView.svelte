<script lang="ts">
	// The code graph as a tab (ADR 0158): a dot for each file, or for each
	// function of one file, and a line where one uses another. Rings mark the
	// files that sessions changed (ADR 0196).
	import { onMount } from 'svelte';
	import type { FileGraph } from '../../../crates/moon-protocol/bindings/FileGraph';
	import type { GraphUpdate } from '../../../crates/moon-protocol/bindings/GraphUpdate';
	import type { ProjectGraph } from '../../../crates/moon-protocol/bindings/ProjectGraph';
	import type { WorkMap } from '../../../crates/moon-protocol/bindings/WorkMap';
	import { coder } from '../coder.svelte';
	import { folderOf, mainFolders, type Folder } from '../graph/folders';
	import { LabelSpace } from '../graph/labels';
	import { GraphLayout } from '../graph/layout';
	import { marksOf, oneAtATime } from '../graph/work';
	import { ipc } from '../ipc';
	import { formatError, type CoderEventEnvelope } from '../protocol';
	import { revealComposer } from '../sessionActions';
	import { workspace } from '../state.svelte';
	import { subscribe } from '../transport';
	import GraphUsagePanel from './GraphUsagePanel.svelte';
	import GraphWork from './GraphWork.svelte';
	import CloseIcon from './icons/CloseIcon.svelte';

	let { folder }: { folder: string } = $props();

	const COLORS = [
		'--m-graph-1',
		'--m-graph-2',
		'--m-graph-3',
		'--m-graph-4',
		'--m-graph-5',
		'--m-graph-6',
		'--m-graph-7',
		'--m-graph-8',
	];
	/** Names on the card before "Show all". */
	const FEW = 6;

	let project = $state.raw<ProjectGraph | null>(null);
	/** The file whose functions are shown, or none for the whole project. */
	let inside = $state.raw<{ file: string; graph: FileGraph } | null>(null);
	let isIndexing = $state(true);
	let error = $state<string | null>(null);
	let query = $state('');
	let hidden = $state.raw<ReadonlySet<number>>(new Set());
	let selected = $state<string | null>(null);
	let hovered = $state<number | null>(null);
	let showsAll = $state(false);

	let work = $state.raw<WorkMap | null>(null);
	let workError = $state<string | null>(null);
	/** The session whose work alone is marked. */
	let chosenId = $state<string | null>(null);
	const chosenWork = $derived(work?.sessions.find(({ session }) => session === chosenId) ?? null);
	const marks = $derived(marksOf(work, chosenWork));

	const layout = new GraphLayout();
	/** Goes up when the dots are others, which `layout` itself doesn't tell. */
	let shownVersion = $state(0);
	let canvas: HTMLCanvasElement | undefined = $state();
	let zoom = 1;
	let offset = { x: 0, y: 0 };
	/** Until the user moves the view, it follows the dots. */
	let isFollowing = true;
	let frame = 0;
	const isCalm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

	const files = $derived(project?.files ?? []);
	const folders = $derived<Folder[]>(mainFolders(files, COLORS.length));
	const groups = $derived(files.map((file) => folderOf(file, folders)));
	const term = $derived(query.trim().toLowerCase());

	const card = $derived.by(() => {
		void shownVersion;
		const at = layout.dots.findIndex((dot) => dot.key === selected);
		const dot = layout.dots[at];
		if (dot === undefined) {
			return null;
		}
		const names = (isIncoming: boolean) => {
			const others = layout.links.flatMap(({ from, to }) => {
				const [own, other] = isIncoming ? [to, from] : [from, to];
				return own === at ? [layout.dots[other]] : [];
			});
			return others.filter((other) => other !== undefined);
		};
		const symbol = inside?.graph.symbols[at];
		return {
			name: dot.name,
			file: inside?.file ?? dot.key,
			line: symbol?.line ?? 1,
			lists: [
				// Within a file, a class is linked to its methods too.
				{ title: inside === null ? 'Used by' : 'Linked from', others: names(true) },
				{ title: inside === null ? 'Uses' : 'Links to', others: names(false) },
			],
		};
	});

	onMount(() => {
		void load();
		void loadWork();
		const stopTurns = subscribe('coder:event', ({ event }: CoderEventEnvelope) => {
			if (['turn_complete', 'aborted', 'error'].includes(event.kind)) {
				void loadWork();
			}
		});
		const stop = subscribe('graph:updated', (update: GraphUpdate) => {
			if (update.folder !== folder) {
				return;
			}
			isIndexing = !update.is_done;
			error = update.error;
			if (update.is_done && update.error === null) {
				void load();
				void loadWork();
			}
		});
		// The colors are read as it is drawn.
		const theme = new MutationObserver(draw);
		theme.observe(document.documentElement, { attributes: true });
		return () => {
			cancelAnimationFrame(frame);
			theme.disconnect();
			void stop.then((unsubscribe) => unsubscribe());
			void stopTurns.then((unsubscribe) => unsubscribe());
		};
	});

	async function load(): Promise<void> {
		try {
			project = await ipc.graph.files(folder);
			isIndexing = false;
			await (inside === null ? showFiles() : showInside(inside.file));
		} catch (err) {
			error = formatError(err);
		}
	}

	const loadWork = oneAtATime(async () => {
		try {
			work = await ipc.graph.work(folder);
			workError = null;
		} catch (err) {
			workError = formatError(err);
		}
	});

	async function openSession(session: string): Promise<void> {
		coder.setPanelVisible(true);
		await coder.openSession(session);
		revealComposer();
	}

	function showFiles(): void {
		inside = null;
		show(
			files.map((file) => ({ key: file, name: file.split('/').at(-1) ?? file })),
			project?.links ?? [],
		);
	}

	async function showInside(file: string): Promise<void> {
		try {
			const graph = await ipc.graph.inside(folder, file);
			if (graph.symbols.length === 0) {
				workspace.flash('No functions were found in that file.');
				return;
			}
			inside = { file, graph };
			show(
				graph.symbols.map(({ name, line }) => ({ key: `${name}:${line}`, name })),
				graph.links,
			);
		} catch (err) {
			error = formatError(err);
		}
	}

	function show(items: { key: string; name: string }[], links: ProjectGraph['links']): void {
		const isOther = !items.some((item) => layout.dots.some((dot) => dot.key === item.key));
		layout.set(items, links);
		hovered = null;
		if (isOther) {
			selected = null;
			isFollowing = true;
			// Most of the way before the first look, so that it doesn't explode open.
			for (let step = 0; step < (isCalm ? 500 : 120); step += 1) {
				layout.step();
			}
		}
		shownVersion += 1;
		run();
	}

	/** Zooms so that all dots are in view. */
	function follow(): void {
		if (canvas === undefined || !isFollowing) {
			return;
		}
		const width = Math.max(1, ...layout.dots.map((dot) => Math.abs(dot.x))) * 2 + 80;
		const height = Math.max(1, ...layout.dots.map((dot) => Math.abs(dot.y))) * 2 + 80;
		offset = { x: 0, y: 0 };
		zoom = Math.min(2, canvas.clientWidth / width, canvas.clientHeight / height);
	}

	function run(): void {
		cancelAnimationFrame(frame);
		if (isCalm && layout.held === null) {
			let steps = 0;
			while (steps < 300 && layout.step()) {
				steps += 1;
			}
			follow();
			draw();
			return;
		}
		const isMoving = layout.step();
		if (layout.held === null) {
			follow();
		}
		draw();
		if (isMoving) {
			frame = requestAnimationFrame(run);
		}
	}

	const isShown = (at: number): boolean => inside !== null || !hidden.has(groups[at] ?? 0);

	function draw(): void {
		const pen = canvas?.getContext('2d');
		if (canvas === undefined || !pen) {
			return;
		}
		const { clientWidth: width, clientHeight: height } = canvas;
		const scale = window.devicePixelRatio;
		if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
			canvas.width = Math.round(width * scale);
			canvas.height = Math.round(height * scale);
		}
		const style = getComputedStyle(canvas);
		const color = (name: string): string => style.getPropertyValue(name).trim();
		const colors = COLORS.map(color);
		const [ink, line, danger] = [color('--m-fg'), color('--m-fg-muted'), color('--m-danger')];
		const x = (at: number): number => width / 2 + offset.x + (layout.dots[at]?.x ?? 0) * zoom;
		const y = (at: number): number => height / 2 + offset.y + (layout.dots[at]?.y ?? 0) * zoom;

		const chosen = selected === null ? -1 : layout.dots.findIndex((dot) => dot.key === selected);
		const focus = hovered ?? (chosen === -1 ? null : chosen);
		const near = focus === null ? undefined : layout.neighbors[focus];
		const isLit = (at: number): boolean => {
			if (focus !== null) {
				return at === focus || near?.has(at) === true;
			}
			const file = layout.dots[at]?.key ?? '';
			if (chosenWork !== null && inside === null && !marks.changed.has(file) && !marks.affected.has(file)) {
				return false;
			}
			return term === '' || layout.dots[at]?.key.toLowerCase().includes(term) === true;
		};

		const isNarrowed = focus !== null || term !== '' || (chosenWork !== null && inside === null);

		pen.setTransform(scale, 0, 0, scale, 0, 0);
		pen.clearRect(0, 0, width, height);
		pen.lineWidth = 1;
		pen.strokeStyle = line;
		for (const { from, to } of layout.links) {
			if (!isShown(from) || !isShown(to)) {
				continue;
			}
			const isFocused = focus !== null && (from === focus || to === focus);
			pen.globalAlpha = isFocused ? 0.9 : isNarrowed ? 0.06 : 0.22;
			pen.beginPath();
			pen.moveTo(x(from), y(from));
			pen.lineTo(x(to), y(to));
			pen.stroke();
		}
		pen.textAlign = 'center';
		pen.font = `11px ${style.fontFamily}`;
		const size = Math.sqrt(Math.min(zoom, 2));
		const named: number[] = [];
		layout.dots.forEach((dot, at) => {
			if (!isShown(at)) {
				return;
			}
			pen.globalAlpha = isLit(at) ? 1 : 0.15;
			pen.fillStyle = (inside === null ? colors[groups[at] ?? 0] : colors[0]) ?? ink;
			pen.beginPath();
			pen.arc(x(at), y(at), dot.radius * size, 0, Math.PI * 2);
			pen.fill();
			if (inside === null && marks.changed.has(dot.key)) {
				pen.lineWidth = 2;
				pen.strokeStyle = marks.shared.has(dot.key) ? danger : ink;
				pen.beginPath();
				pen.arc(x(at), y(at), dot.radius * size + 3, 0, Math.PI * 2);
				pen.stroke();
			}
			if (isNarrowed || inside !== null ? isLit(at) : dot.radius * zoom > 9) {
				named.push(at);
			}
		});
		// The largest first, and none over another.
		const order = (at: number): number => (at === focus ? Infinity : (layout.dots[at]?.radius ?? 0));
		named.sort((one, other) => order(other) - order(one));
		const taken = new LabelSpace();
		pen.fillStyle = ink;
		for (const at of named) {
			const { name, radius } = layout.dots[at] ?? { name: '', radius: 0 };
			const [middle, base] = [x(at), y(at) + radius * size + 12];
			if (taken.take(middle, base, pen.measureText(name).width)) {
				pen.globalAlpha = at === focus ? 1 : 0.8;
				pen.fillText(name, middle, base);
			}
		}
		pen.globalAlpha = 1;
	}

	// Anything that changes only how the dots look.
	$effect(() => {
		void [term, hidden, selected, hovered, marks];
		draw();
	});

	const place = (event: MouseEvent): { x: number; y: number } => {
		const box = canvas?.getBoundingClientRect() ?? { left: 0, top: 0, width: 0, height: 0 };
		return {
			x: (event.clientX - box.left - box.width / 2 - offset.x) / zoom,
			y: (event.clientY - box.top - box.height / 2 - offset.y) / zoom,
		};
	};

	let pressed: { x: number; y: number; hasMoved: boolean } | null = null;

	function press(event: PointerEvent): void {
		const { x, y } = place(event);
		canvas?.setPointerCapture(event.pointerId);
		pressed = { x: event.clientX, y: event.clientY, hasMoved: false };
		layout.held = layout.at(x, y, 6 / zoom, isShown);
	}

	function move(event: PointerEvent): void {
		const { x, y } = place(event);
		if (pressed === null) {
			hovered = layout.at(x, y, 6 / zoom, isShown);
			return;
		}
		const [dx, dy] = [event.clientX - pressed.x, event.clientY - pressed.y];
		// A click shakes a little.
		if (!pressed.hasMoved && Math.hypot(dx, dy) < 4) {
			return;
		}
		const dot = layout.held === null ? undefined : layout.dots[layout.held];
		pressed = { x: event.clientX, y: event.clientY, hasMoved: true };
		isFollowing = false;
		if (dot === undefined) {
			offset = { x: offset.x + dx, y: offset.y + dy };
			draw();
			return;
		}
		dot.x = x;
		dot.y = y;
		run();
	}

	function release(): void {
		const at = layout.held;
		if (pressed !== null && !pressed.hasMoved) {
			selected = at === null ? null : (layout.dots[at]?.key ?? null);
			showsAll = false;
		}
		pressed = null;
		layout.held = null;
	}

	function zoomBy(factor: number, event?: MouseEvent): void {
		const next = Math.max(0.05, Math.min(6, zoom * factor));
		if (event !== undefined && canvas !== undefined) {
			// The place under the pointer stays there.
			const { x, y } = place(event);
			offset = { x: offset.x + x * (zoom - next), y: offset.y + y * (zoom - next) };
		}
		isFollowing = false;
		zoom = next;
		draw();
	}

	function fitAll(): void {
		isFollowing = true;
		follow();
		draw();
	}

	const wheel = (node: HTMLElement) => {
		const turnWheel = (event: WheelEvent) => {
			event.preventDefault();
			zoomBy(event.deltaY < 0 ? 1.15 : 1 / 1.15, event);
		};
		node.addEventListener('wheel', turnWheel, { passive: false });
		const resized = new ResizeObserver(() => {
			follow();
			draw();
		});
		resized.observe(node);
		return () => {
			node.removeEventListener('wheel', turnWheel);
			resized.disconnect();
		};
	};

	function openHovered(): void {
		const file = hovered === null ? undefined : layout.dots[hovered]?.key;
		if (file !== undefined && inside === null) {
			void showInside(file);
		}
	}

	function toggle(group: number): void {
		const next = new Set(hidden);
		if (!next.delete(group)) {
			next.add(group);
		}
		hidden = next;
	}

	const nameOf = (path: string): string => (path === '' ? 'Everything else' : path.split('/').slice(-3, -1).join('/'));
</script>

<div class="graph">
	{#if project !== null && !project.is_on}
		<div class="start">
			<h2>Code graph</h2>
			<p>See which files of this project use which. Agents can look things up in it too.</p>
			{#if project.obstacle !== null}
				<p role="alert">{project.obstacle}</p>
			{/if}
			{#if error !== null}<p role="alert">{error}</p>{/if}
			<GraphUsagePanel {folder} />
		</div>
	{:else}
		<canvas
			bind:this={canvas}
			class:over={hovered !== null}
			aria-label="Graph of {files.length} files"
			{@attach wheel}
			onpointerdown={press}
			onpointermove={move}
			onpointerup={release}
			onpointercancel={release}
			onpointerleave={() => (hovered = null)}
			ondblclick={openHovered}
		></canvas>

		<div class="side">
			{#if inside !== null}
				<button type="button" onclick={showFiles}>← All files</button>
				<strong title={inside.file}>{inside.file.split('/').at(-1)}</strong>
			{/if}
			<input
				type="search"
				placeholder={inside === null ? 'Find a file' : 'Find a function'}
				aria-label={inside === null ? 'Find a file' : 'Find a function'}
				spellcheck="false"
				bind:value={query}
			/>
			{#if inside === null && folders.length > 1}
				{#each folders as { path, count }, group (path)}
					<button
						type="button"
						class="folder"
						aria-pressed={!hidden.has(group)}
						title="Show or hide the files in {path === '' ? 'other folders' : path}"
						onclick={() => toggle(group)}
					>
						<span class="dot" style:background="var({COLORS[group]})"></span>
						<span class="name">{nameOf(path)}</span>
						<small>{count}</small>
					</button>
				{/each}
			{/if}
			{#if inside === null}
				<GraphWork
					map={work}
					error={workError}
					chosen={chosenId}
					onchoose={(session) => (chosenId = session)}
					onopen={(session) => void openSession(session)}
				/>
			{/if}
			<GraphUsagePanel {folder} />
		</div>

		{#if card !== null}
			<aside aria-label="About {card.name}">
				<header>
					<strong>{card.name}</strong>
					<button type="button" class="icon" aria-label="Close" onclick={() => (selected = null)}>
						<CloseIcon size={13} />
					</button>
				</header>
				<small title={card.file}>{card.file}</small>
				{#each card.lists as { title, others } (title)}
					<h4>{title} · {others.length}</h4>
					{#each showsAll ? others : others.slice(0, FEW) as other (other.key)}
						<button type="button" class="other" title={other.key} onclick={() => (selected = other.key)}>
							{other.name}
						</button>
					{/each}
				{/each}
				{#if !showsAll && card.lists.some(({ others }) => others.length > FEW)}
					<button type="button" onclick={() => (showsAll = true)}>Show all</button>
				{/if}
				<div class="actions">
					{#if inside === null}
						<button type="button" onclick={() => void showInside(card.file)}>Look inside</button>
					{/if}
					<button
						type="button"
						class="primary"
						onclick={() => void workspace.jumpTo(card.file, { line: card.line - 1, character: 0 })}>Open file</button
					>
				</div>
			</aside>
		{/if}

		<div class="foot" role="status">
			{#if error !== null}
				<span role="alert">{error}</span>
			{:else if isIndexing}
				{files.length === 0 ? 'Reading the code. The first time takes a minute or two…' : 'Updating…'}
			{:else if inside === null}
				{files.length.toLocaleString()} files · {(project?.links.length ?? 0).toLocaleString()} connections
			{:else}
				{inside.graph.symbols.length} functions and types
			{/if}
		</div>
		<div class="zoom">
			<button type="button" class="fit" onclick={fitAll}>Fit</button>
			<button type="button" aria-label="Zoom out" onclick={() => zoomBy(0.8)}>−</button>
			<button type="button" aria-label="Zoom in" onclick={() => zoomBy(1.25)}>+</button>
		</div>
	{/if}
</div>

<style>
	.graph {
		--m-graph-1: #9a8ff5;
		--m-graph-2: #62c073;
		--m-graph-3: #ff990a;
		--m-graph-4: #52a8ff;
		--m-graph-5: #f75f8f;
		--m-graph-6: #0ac7b4;
		--m-graph-7: #d6c04a;
		--m-graph-8: #b0b0b0;
		position: relative;
		flex: 1;
		width: 100%;
		height: 100%;
		min-width: 0;
		overflow: hidden;
		font-size: var(--m-text-sm);
	}
	:global(:root.light) .graph {
		--m-graph-1: #6d5fd6;
		--m-graph-2: #2f8a42;
		--m-graph-3: #b86a00;
		--m-graph-4: #1f78d1;
		--m-graph-5: #cf3568;
		--m-graph-6: #078577;
		--m-graph-7: #8a7a10;
		--m-graph-8: #6b6b6b;
	}
	canvas {
		display: block;
		width: 100%;
		height: 100%;
		cursor: grab;
		touch-action: none;
	}
	canvas.over {
		cursor: pointer;
	}
	.start {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--m-space-3);
		max-width: 420px;
		height: 100%;
		margin: 0 auto;
		text-align: center;
	}
	h2,
	h4,
	p {
		margin: 0;
	}
	p,
	small,
	.foot {
		color: var(--m-fg-muted);
	}
	[role='alert'] {
		color: var(--m-danger);
		overflow-wrap: anywhere;
	}
	button {
		border: 0;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
		color: var(--m-fg);
		font: inherit;
		padding: 6px 10px;
		cursor: pointer;
	}
	button:hover {
		background: var(--m-bg-3);
	}
	button:focus-visible,
	input:focus-visible {
		outline: 1px solid var(--m-accent);
	}
	.primary,
	.primary:hover {
		background: var(--m-fg);
		color: var(--m-bg);
	}
	.side {
		position: absolute;
		top: var(--m-space-3);
		left: var(--m-space-3);
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 2px;
		width: 220px;
		max-height: calc(100% - 64px);
		overflow-y: auto;
		pointer-events: none;
	}
	.side > * {
		flex: none;
		pointer-events: auto;
	}
	.side > strong {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		padding: 6px 0;
	}
	input {
		box-sizing: border-box;
		width: 100%;
		margin-bottom: var(--m-space-2);
		padding: 7px 10px;
		border: 0;
		border-radius: var(--m-radius-md);
		background: var(--m-bg-2);
		color: var(--m-fg);
		font: inherit;
	}
	.folder {
		display: flex;
		align-items: center;
		gap: 8px;
		max-width: 100%;
		/* Readable over the dots. */
		background: color-mix(in srgb, var(--m-bg) 75%, transparent);
		padding: 3px 8px;
	}
	.folder[aria-pressed='false'] {
		opacity: 0.45;
	}
	.folder .name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dot {
		flex: none;
		width: 9px;
		height: 9px;
		border-radius: 50%;
	}
	aside {
		position: absolute;
		top: var(--m-space-3);
		right: var(--m-space-3);
		display: flex;
		flex-direction: column;
		align-items: stretch;
		gap: 2px;
		box-sizing: border-box;
		width: 240px;
		max-height: calc(100% - 72px);
		overflow: auto;
		padding: var(--m-space-3);
		border-radius: var(--m-radius-lg);
		background: var(--m-bg-2);
	}
	header {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 8px;
	}
	header strong,
	aside > small {
		overflow-wrap: anywhere;
	}
	h4 {
		margin-top: var(--m-space-2);
		font-weight: 500;
	}
	.other,
	.icon {
		padding: 3px 6px;
		text-align: left;
	}
	.other {
		flex: none;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--m-fg-muted);
	}
	aside button:not(.primary) {
		background: transparent;
	}
	aside button:not(.primary):hover {
		background: var(--m-bg-3);
		color: var(--m-fg);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: var(--m-space-2);
	}
	.foot,
	.zoom {
		position: absolute;
		bottom: var(--m-space-3);
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.foot {
		left: var(--m-space-3);
		right: 140px;
		pointer-events: none;
	}
	.zoom {
		right: var(--m-space-3);
	}
	.zoom button {
		width: 30px;
		padding: 5px 0;
	}
	.zoom .fit {
		width: 40px;
	}
</style>
