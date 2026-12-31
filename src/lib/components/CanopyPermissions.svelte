<script lang="ts">
	// These cards belong to the agents' sessions. Never copy them into the assistant's transcript.
	import { onMount } from 'svelte';
	import type { CanopyCard } from '../../../crates/moon-protocol/bindings/CanopyCard';
	import type { CanopyKind } from '../../../crates/moon-protocol/bindings/CanopyKind';
	import { ipc } from '../ipc';
	import { formatError, type QuestionAnswer } from '../protocol';
	import { subscribe } from '../transport';
	import { workspace } from '../state.svelte';
	import ToolBodyAskUser from './ToolBodyAskUser.svelte';

	const KIND_LABELS: Record<CanopyKind, string> = {
		command: 'Command',
		write: 'File write',
		agent_file: 'Agent file',
		cloud: 'Cloud models',
		folder: 'Folder',
		look: 'Screen look',
		claude_permission: 'Claude Code',
		question: 'Question',
	};

	// `onNotices` reloads on the session list's change notices instead of a timer.
	let { onNotices = false }: { onNotices?: boolean } = $props();

	let cards = $state.raw<CanopyCard[]>([]);
	let selected = $state('');
	let busy = $state(false);
	let settled = $state('');
	let problem = $state('');
	let revision = 0;
	let disposed = false;
	let polling = false;
	let again = false;

	function identity(card: CanopyCard) {
		return JSON.stringify([card.workspace, card.session, card.call_id]);
	}
	const index = $derived(
		Math.max(
			0,
			cards.findIndex((card) => identity(card) === selected),
		),
	);
	const current = $derived(cards[index]);
	const key = $derived(current ? identity(current) : '');

	// Never let a second click answer a different card that moved under the pointer.
	$effect(() => {
		const shown = key;
		settled = '';
		const timer = window.setTimeout(() => (settled = shown), 550);
		return () => window.clearTimeout(timer);
	});

	async function refresh() {
		if (disposed || busy || polling) {
			// A card may have opened since the running load began.
			again ||= polling;
			return;
		}
		const generation = revision;
		polling = true;
		try {
			const pending = await ipc.assistant.permissions({ kind: 'list' });
			if (generation === revision) {
				cards = pending;
				problem = '';
			}
		} catch (err) {
			if (generation === revision) {
				cards = [];
				problem = formatError(err);
			}
		} finally {
			polling = false;
		}
		if (again) {
			again = false;
			await refresh();
		}
	}

	async function decide(card: CanopyCard, answers: QuestionAnswer[]) {
		if (busy || disposed || identity(card) !== key || settled !== key) {
			return;
		}
		busy = true;
		revision++;
		const { workspace: id, session, call_id } = card;
		try {
			await ipc.assistant.permissions({ kind: 'decide', workspace: id, session, call_id, answers });
		} catch (err) {
			workspace.flash(formatError(err));
		} finally {
			cards = cards.filter((item) => identity(item) !== identity(card));
			busy = false;
			void refresh();
		}
	}

	onMount(() => {
		void refresh();
		const timer = onNotices ? undefined : window.setInterval(refresh, 2000);
		const off = onNotices ? subscribe('rook-sessions-changed', () => void refresh()) : undefined;
		return () => {
			disposed = true;
			revision++;
			window.clearInterval(timer);
			void off?.then((stop) => stop());
		};
	});
</script>

{#if problem}
	<div class="problem" role="alert">Couldn’t check local permissions. {problem}</div>
{:else if current}
	{@const card = current}
	{#key key}
		<section aria-label="Agent request">
			<header>
				<span class="dot"></span>
				<strong>{KIND_LABELS[card.kind]}</strong>
				<span class="workspace" title={card.workspace}>{card.workspace_name}</span>
				{#if cards.length > 1}
					<button
						aria-label="Previous request"
						disabled={busy || index === 0}
						onclick={() => (selected = identity(cards[index - 1]!))}>‹</button
					>
					<span class="count">{index + 1} / {cards.length}</span>
					<button
						aria-label="Next request"
						disabled={busy || index === cards.length - 1}
						onclick={() => (selected = identity(cards[index + 1]!))}>›</button
					>
				{/if}
			</header>
			<div class="title" title={card.session}>{card.title || card.session}</div>
			<!-- Clicks wait a moment, so a double click can't answer a card that
			     slid under the pointer. -->
			<div class="ask" inert={busy || settled !== key}>
				<ToolBodyAskUser
					args={{ questions: card.questions }}
					result={undefined}
					hasResult={false}
					callId={card.call_id}
					respond={(answers) => decide(card, answers)}
				/>
			</div>
		</section>
	{/key}
{/if}

<style>
	section,
	.problem {
		border-radius: 20px;
		border: 1px solid #41434b;
		background: #08090d;
		padding: 12px 16px;
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: 8px;
		max-height: 380px;
	}
	.problem {
		max-height: 72px;
		overflow: auto;
		color: var(--m-danger);
	}
	header {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.dot {
		flex: none;
		height: 6px;
		width: 6px;
		background: #ffd494;
		border-radius: 50%;
	}
	strong {
		font-weight: 530;
		white-space: nowrap;
	}
	.workspace {
		flex: 1;
		color: var(--m-fg-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ask {
		overflow: auto;
		scrollbar-width: thin;
	}
	.title {
		font-size: 16px;
		font-weight: 530;
	}
	.count {
		font:
			12px/1.5 RookMono,
			monospace;
		letter-spacing: normal;
		color: #cbd3e1;
	}
	button {
		color: var(--m-fg);
		background: transparent;
		font: inherit;
		padding: 5px 15px;
		border-radius: 999px;
		border: 1px solid #484b53;
		cursor: pointer;
	}
	header button {
		padding: 0;
		height: 25px;
		width: 25px;
		font-size: 18px;
		line-height: 1;
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	button:hover:enabled {
		border-color: var(--m-accent);
		background: #22252c;
	}
	button:focus-visible {
		outline: 2px solid var(--m-accent);
		outline-offset: 2px;
	}
</style>
