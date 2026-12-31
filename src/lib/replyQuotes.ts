// The `<context>` block at the end of a prompt, and the reply quotes in it.
// Mirrored by `companion/src/lib/replyQuotes.ts`.

export type ReplyQuote = { text: string; comment: string };

/** A quote waiting to be sent. */
export type DraftQuote = ReplyQuote & { id: string };

// Only a block that opens with one of our elements counts, so a `<context>` the user pasted is left alone.
const BLOCK_HEAD = /(?:^|\n\n)<context>\n(?=<(?:reply_quote|code_selection|terminal_output|open_terminals|time)\b)/;
const BLOCK_END = '\n</context>';

// Read from the head of the block only: further down, a captured file or terminal could fake one.
const LEADING_QUOTE = /^<reply_quote>\n<quoted>([^<]*)<\/quoted>(?:\n<comment>([^<]*)<\/comment>)?\n<\/reply_quote>\n?/;

export function draftQuote(quote: ReplyQuote): DraftQuote {
	const id = `quote-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
	return { id, text: quote.text, comment: quote.comment };
}

export function renderReplyQuote(quote: ReplyQuote): string {
	const comment = quote.comment === '' ? '' : `\n<comment>${escapeBody(quote.comment)}</comment>`;
	return `<reply_quote>\n<quoted>${escapeBody(quote.text)}</quoted>${comment}\n</reply_quote>`;
}

/** `text` with its context: quotes lead the block, other elements close it. */
export function composePrompt(text: string, quotes: readonly ReplyQuote[], elements: readonly string[] = []): string {
	const quoted = quotes.map(renderReplyQuote);
	if (quoted.length === 0 && elements.length === 0) {
		return text;
	}
	// A prompt taken back into the composer can already end in a block.
	const head = blockHead(text);
	if (head !== null && text.endsWith(BLOCK_END)) {
		const inner = text.slice(head, -BLOCK_END.length);
		return `${text.slice(0, head)}${[...quoted, inner, ...elements].join('\n')}${BLOCK_END}`;
	}
	const context = `<context>\n${[...quoted, ...elements].join('\n')}${BLOCK_END}`;
	return text.length > 0 ? `${text}\n\n${context}` : context;
}

/** Take the quotes out of a prompt. `prompt` is what is left without them. */
export function extractReplyQuotes(prompt: string): { prompt: string; quotes: ReplyQuote[] } {
	const quotes: ReplyQuote[] = [];
	const head = blockHead(prompt);
	if (head === null || !prompt.trimEnd().endsWith('</context>')) {
		return { prompt, quotes };
	}
	let rest = prompt.slice(head).trimEnd();
	for (let match = rest.match(LEADING_QUOTE); match !== null; match = rest.match(LEADING_QUOTE)) {
		quotes.push({ text: unescapeBody(match[1] ?? ''), comment: unescapeBody(match[2] ?? '') });
		rest = rest.slice(match[0].length);
	}
	if (quotes.length === 0) {
		return { prompt, quotes };
	}
	const opening = prompt.slice(0, head);
	if (rest === '</context>') {
		return { prompt: opening.replace(/(?:\n\n)?<context>\n$/, ''), quotes };
	}
	return { prompt: `${opening}${rest}`, quotes };
}

/** Drop the `<open_terminals>` and `<time>` elements the backend adds
 *  to a prompt's `<context>` block (and the block itself when nothing
 *  else is in it). They describe the moment that prompt was sent, so
 *  a prompt going back into the composer must not carry them: the
 *  backend adds current ones on send when needed. */
export function stripBackendContext(text: string): string {
	return text
		.replace(/\n?<open_terminals>\n[\s\S]*?\n<\/open_terminals>/g, '')
		.replace(/\n?<time>[^\n]*<\/time>/g, '')
		.replace(/(?:\n\n)?<context>\n<\/context>\s*$/, '');
}

/** A sent prompt, split back into what the composer holds. */
export function restorePrompt(sent: string): { prompt: string; quotes: ReplyQuote[] } {
	const { prompt, quotes } = extractReplyQuotes(sent);
	return { prompt: stripBackendContext(prompt), quotes };
}

/** Where the block's first element starts, or `null` without a block. */
function blockHead(text: string): number | null {
	const match = BLOCK_HEAD.exec(text);
	return match === null ? null : match.index + match[0].length;
}

// A quoted `</context>` would otherwise end the block early.
function escapeBody(text: string): string {
	return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
}

function unescapeBody(text: string): string {
	return text.replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');
}
