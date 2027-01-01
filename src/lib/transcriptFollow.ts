// Decides when the chat transcript stays on its latest row, and keeps it there.

export const STICKY_BOTTOM_THRESHOLD_PX = 24;

function transcriptSize(el: HTMLElement): string {
	return `${el.clientWidth}x${el.clientHeight}`;
}

function distanceFromEnd(el: HTMLElement): number {
	return el.scrollHeight - el.scrollTop - el.clientHeight;
}

export type TailScroll = {
	/** Pixels between the viewport's bottom edge and the end of the page. */
	distance: number;
	movedUp: boolean;
	/** The transcript changed size since its position was last settled. */
	resized: boolean;
	/** Newer rows are clipped off, so this bottom is not the latest row. */
	detached: boolean;
};

export function followsTail(following: boolean, scroll: TailScroll): boolean {
	if (scroll.detached) {
		return false;
	}
	// A resize re-wraps the page and moves the scroll position without the
	// reader scrolling, so it neither starts nor stops following.
	if (scroll.resized) {
		return following;
	}
	if (scroll.distance <= STICKY_BOTTOM_THRESHOLD_PX) {
		return true;
	}
	if (scroll.movedUp) {
		return false;
	}
	return following;
}

/** Where the transcript was last seen, to tell a reader's scroll from a resize. */
export class TailPosition {
	private scrollTop = 0;
	private size = '';
	/** A resize brought the end near a reader who had scrolled up. */
	private held = false;

	scrolled(el: HTMLElement, following: boolean, detached: boolean): boolean {
		const distance = distanceFromEnd(el);
		const movedUp = el.scrollTop < this.scrollTop;
		const resized = transcriptSize(el) !== this.size;
		this.scrollTop = el.scrollTop;
		this.size = transcriptSize(el);
		const follows = followsTail(following, { distance, movedUp, resized, detached });
		this.hold(el, follows, resized);
		return follows;
	}

	/**
	 * Whether being near the end counts as reading it, when no scroll says so.
	 * `grown` is what the page has just gained below the reader.
	 */
	atTail(el: HTMLElement, grown = 0): boolean {
		return !this.held && distanceFromEnd(el) - grown <= STICKY_BOTTOM_THRESHOLD_PX;
	}

	// Only the reader's own scroll releases the hold.
	private hold(el: HTMLElement, following: boolean, resized: boolean): void {
		if (following || !resized) {
			this.held = false;
		} else if (distanceFromEnd(el) <= STICKY_BOTTOM_THRESHOLD_PX) {
			this.held = true;
		}
	}

	settle(el: HTMLElement, following: boolean): void {
		this.hold(el, following, true);
		// A position not yet seen has a scroll event on the way, which still
		// needs the old size to know a resize caused it.
		if (el.scrollTop === this.scrollTop) {
			this.size = transcriptSize(el);
		}
	}
}

// Watch the transcript and its rows, and return to the end whenever one of
// them changes size while `follows` says so.
export function keepTail(el: HTMLElement, follows: () => boolean, position: TailPosition): () => void {
	const sizes = new ResizeObserver(() => {
		if (follows()) {
			el.scrollTop = el.scrollHeight;
		}
		position.settle(el, follows());
	});
	const watch = () => {
		sizes.disconnect();
		sizes.observe(el);
		for (const child of el.children) {
			sizes.observe(child);
		}
	};
	watch();
	const rows = new MutationObserver(watch);
	rows.observe(el, { childList: true });
	return () => {
		rows.disconnect();
		sizes.disconnect();
	};
}
