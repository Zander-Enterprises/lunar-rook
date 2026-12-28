<script lang="ts">
	// The line between two panels, and the drag that moves it.
	//
	// The pointer is captured for the whole drag, so crossing the
	// editor, a terminal or a browser tab can't end it or leave it
	// stuck, and no text gets selected on the way.

	type Props = {
		/** What the handle resizes, for screen readers. */
		label: string;
		axis: 'x' | 'y';
		/** `1` when moving right / down grows the panel, `-1` when it shrinks it. */
		direction: 1 | -1;
		/** The panel's size on screen now, in px. */
		size: () => number;
		/** The most it may grow to without squeezing out its neighbour. */
		max: () => number;
		min: number;
		onResize: (px: number) => void;
		/** Double-click. */
		onReset: () => void;
		/** The size is settled: a drag ended, or a key or reset changed it. */
		onDone?: () => void;
	};
	let { label, axis, direction, size, max, min, onResize, onReset, onDone }: Props = $props();

	const KEY_STEP = 16;
	let drag = $state<{ from: number; size: number; max: number } | null>(null);

	const at = (event: PointerEvent): number => (axis === 'x' ? event.clientX : event.clientY);

	function resizeTo(px: number, limit: number): void {
		onResize(Math.round(Math.max(min, Math.min(Math.max(min, limit), px))));
	}

	function start(event: PointerEvent & { currentTarget: HTMLElement }): void {
		if (event.button !== 0) {
			return;
		}
		event.preventDefault();
		event.currentTarget.setPointerCapture(event.pointerId);
		drag = { from: at(event), size: size(), max: max() };
	}

	function move(event: PointerEvent): void {
		if (drag !== null) {
			resizeTo(drag.size + (at(event) - drag.from) * direction, drag.max);
		}
	}

	function onKeyDown(event: KeyboardEvent): void {
		const [back, forward] = axis === 'x' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
		if (event.key !== back && event.key !== forward) {
			return;
		}
		event.preventDefault();
		resizeTo(size() + (event.key === forward ? KEY_STEP : -KEY_STEP) * direction, max());
		onDone?.();
	}

	function end(): void {
		drag = null;
		onDone?.();
	}

	function reset(): void {
		onReset();
		onDone?.();
	}
</script>

<!-- A focusable separator is the ARIA pattern for a splitter. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="handle {axis}"
	class:active={drag !== null}
	role="separator"
	aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
	aria-label={label}
	tabindex="0"
	onpointerdown={start}
	onpointermove={move}
	onlostpointercapture={end}
	ondblclick={reset}
	onkeydown={onKeyDown}
></div>

<style>
	.handle {
		position: relative;
		flex: none;
		background: var(--m-border);
		z-index: 5;
		touch-action: none;
		outline: none;
	}
	.x {
		width: 1px;
		cursor: col-resize;
	}
	.y {
		height: 1px;
		cursor: row-resize;
	}
	/* The line is too thin to grab; this widens the target. */
	.handle::before {
		content: '';
		position: absolute;
		inset: 0 -4px;
	}
	.y::before {
		inset: -4px 0;
	}
	.handle:hover,
	.handle:focus-visible,
	.active {
		background: var(--m-fg-subtle);
	}
</style>
