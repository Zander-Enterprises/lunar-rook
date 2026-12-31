// Read the text selected inside one quotable reply.
// Mirrored by `companion/src/lib/quoteSelection.ts`.

export type QuoteSelection = { text: string; range: Range };

/** The current selection, when it lies inside one `selector` element of `container`. */
export function readQuoteSelection(container: Element | undefined, selector: string): QuoteSelection | null {
	const selection = window.getSelection();
	if (!container || !selection || selection.isCollapsed || selection.rangeCount === 0) {
		return null;
	}
	const range = selection.getRangeAt(0).cloneRange();
	const quotable = quotableAround(range.startContainer, selector);
	if (!quotable || !container.contains(quotable)) {
		return null;
	}
	trimSpilledEnd(range, quotable, container, selector);
	if (quotable !== quotableAround(range.endContainer, selector)) {
		return null;
	}
	const text = selectedText(range);
	return text === '' ? null : { text, range };
}

function quotableAround(node: Node, selector: string): Element | null {
	const element = node instanceof Element ? node : node.parentElement;
	return element?.closest(selector) ?? null;
}

/** The selected text without the reply's own buttons. */
function selectedText(range: Range): string {
	const fragment = range.cloneContents();
	for (const button of fragment.querySelectorAll('button')) {
		button.remove();
	}
	return (fragment.textContent ?? '').trim();
}

/** Triple-clicking a last paragraph ends the range at the very start of
 *  whatever follows. Pull such an end back into the quotable element. */
function trimSpilledEnd(range: Range, quotable: Element, container: Element, selector: string): void {
	if (range.endOffset !== 0 || quotable.contains(range.endContainer)) {
		return;
	}
	const next = quotableAround(range.endContainer, selector);
	const others = [...container.querySelectorAll(selector)].filter(
		(element) => element !== quotable && element !== next,
	);
	if (others.some((element) => range.intersectsNode(element))) {
		return;
	}
	range.setEnd(quotable, quotable.childNodes.length);
}
