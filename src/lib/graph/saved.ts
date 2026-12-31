// What the code graph spared one chat, estimated (ADR 0174).
import type { GraphChatUsage } from '../../../crates/moon-protocol/bindings/GraphChatUsage';

/** The most reading it can have avoided, in tokens. Below zero, it cost more
 *  than it can have saved. */
export function readingAvoided(usage: GraphChatUsage): number {
	return usage.named_tokens - usage.read_tokens - usage.counts.answer_tokens;
}

export function lookups(usage: GraphChatUsage): number {
	return usage.counts.answered + usage.counts.empty + usage.counts.failed;
}

/** `870`, `3.1k`, `36k`, `1.2M`. */
export function shortCount(count: number): string {
	for (const [size, unit] of [
		[1_000_000, 'M'],
		[1000, 'k'],
	] as const) {
		// What would round up to the next unit is written in it.
		if (count >= size * 0.9995) {
			const scaled = count / size;
			return `${scaled < 9.95 ? scaled.toFixed(1) : Math.round(scaled)}${unit}`;
		}
	}
	return `${count}`;
}
