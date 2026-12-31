// Quotes waiting in a message box that is not the main chat's, one list per conversation.

import { draftQuote, type DraftQuote, type ReplyQuote } from './replyQuotes';

export class QuoteDrafts {
	#byKey = $state<Record<string, DraftQuote[]>>({});

	list(key: string): DraftQuote[] {
		return this.#byKey[key] ?? [];
	}

	add(key: string, quote: ReplyQuote): void {
		this.#byKey[key] = [...this.list(key), draftQuote(quote)];
	}

	/** Drop these quotes, leaving any added since they were read. */
	remove(key: string, quotes: readonly DraftQuote[]): void {
		const gone = new Set(quotes.map((quote) => quote.id));
		this.#byKey[key] = this.list(key).filter((quote) => !gone.has(quote.id));
	}
}
