<script lang="ts">
	// How much this chat used the code graph, next to the plan gauge, and on
	// click what that can have spared it (ADR 0174). Hidden until the first lookup.
	import type { GraphChatUsage } from '../../../crates/moon-protocol/bindings/GraphChatUsage';
	import { coder } from '../coder.svelte';
	import { lookups, readingAvoided, shortCount } from '../graph/saved';
	import { ipc } from '../ipc';
	import { frontendLog } from '../logs.svelte';
	import { formatError } from '../protocol';
	import GraphIcon from './icons/GraphIcon.svelte';
	import UsageGauge from './UsageGauge.svelte';

	/** While a turn runs, lookups come at any time. */
	const EVERY_MS = 3000;

	const chatId = $derived(coder.activeSession?.id ?? null);
	let usage = $state.raw<GraphChatUsage | null>(null);

	async function refresh(id: string): Promise<void> {
		try {
			const next = await ipc.graph.chatUsage(id);
			if (chatId === id) {
				usage = next;
			}
		} catch (err) {
			// The header has no room for an error; the last reading stays.
			frontendLog('moon-ide', 'warn', `the use of the code graph could not be read: ${formatError(err)}`);
		}
	}

	$effect(() => {
		// Another chat's numbers are never shown for this one.
		void chatId;
		usage = null;
	});

	// Runs again as a turn begins and ends, which reads the final numbers.
	$effect(() => {
		const id = chatId;
		if (id === null) {
			return;
		}
		void refresh(id);
		if (!coder.busy) {
			return;
		}
		const timer = setInterval(() => void refresh(id), EVERY_MS);
		return () => clearInterval(timer);
	});

	const asked = $derived(usage === null ? 0 : lookups(usage));
	const avoided = $derived(usage === null ? 0 : readingAvoided(usage));

	function onOpen(): void {
		if (chatId !== null) {
			void refresh(chatId);
		}
	}
</script>

{#snippet row(label: string, value: string)}
	<div class="usage-row">
		<span class="usage-label">{label}</span>
		<span class="usage-left">{value}</span>
	</div>
{/snippet}

{#if usage !== null && asked > 0}
	<UsageGauge
		value={shortCount(asked)}
		tone="muted"
		summary={`Code graph: ${asked} ${asked === 1 ? 'lookup' : 'lookups'} in this chat`}
		label="Code graph use"
		{onOpen}
	>
		{#snippet icon()}<GraphIcon size={13} />{/snippet}
		<div class="usage-head">Code graph, this chat</div>
		<div class="usage-window">
			{@render row('Lookups answered', `${usage.counts.answered} of ${asked}`)}
			{@render row('Size of the answers', `~${shortCount(usage.counts.answer_tokens)} tokens`)}
			{@render row('Files they pointed to', `~${shortCount(usage.named_tokens)} tokens`)}
			{@render row('Read of those files', `~${shortCount(usage.read_tokens)} tokens`)}
		</div>
		<div class="usage-window">
			{@render row('Reading avoided', avoided > 0 ? `up to ~${shortCount(avoided)} tokens` : 'none so far')}
			<div class="usage-note">
				An estimate: it takes every file pointed to as one the agent would have read in full. Reads made with shell
				commands are not seen. Counted since Rook opened this chat.
			</div>
		</div>
	</UsageGauge>
{/if}
