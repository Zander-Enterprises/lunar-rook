// Runs inside the notes. Trilium's server build shows a web view note in an
// iframe, which most sites refuse. This empties those iframes and tells the
// app where they are, so it can lay a real web view there (ADR 0138).
(() => {
	const FRAMES = 'iframe.note-detail-web-view-content';
	// Menus and dialogs that may open over a page. A native view covers
	// everything the notes draw, so it has to step aside for them.
	const POPUPS = '.dropdown-menu, .popover, .modal, [role="dialog"], [role="menu"]';
	const GRID = 6;

	const pages = new Map();
	let nextId = 1;
	let sent = '';
	let frame = 0;

	function adopt(element) {
		if (pages.has(element) || !/^https?:/.test(element.src)) {
			return;
		}
		// A shared note of this very app stays in its sandboxed iframe.
		if (new URL(element.src).origin === location.origin) {
			return;
		}
		pages.set(element, { id: nextId, url: element.src });
		nextId += 1;
		element.src = 'about:blank';
		// Its white would show whenever the real page steps aside.
		element.style.opacity = '0';
	}

	// The part of the page its scrolling parents leave visible.
	function visibleBox(element) {
		const box = element.getBoundingClientRect();
		let { left, top, right, bottom } = box;
		for (let parent = element.parentElement; parent; parent = parent.parentElement) {
			if (getComputedStyle(parent).overflow === 'visible') {
				continue;
			}
			const outer = parent.getBoundingClientRect();
			left = Math.max(left, outer.left);
			top = Math.max(top, outer.top);
			right = Math.min(right, outer.right);
			bottom = Math.min(bottom, outer.bottom);
		}
		return {
			x: Math.round(left),
			y: Math.round(top),
			width: Math.round(right - left),
			height: Math.round(bottom - top),
		};
	}

	// By position: a menu may overlap only an edge, between the points
	// `isCovered` looks at.
	function isUnderPopup(element, box) {
		return [...document.querySelectorAll(POPUPS)].some((popup) => {
			if (popup.contains(element) || !popup.checkVisibility({ visibilityProperty: true })) {
				return false;
			}
			const over = popup.getBoundingClientRect();
			return (
				over.left < box.x + box.width && over.right > box.x && over.top < box.y + box.height && over.bottom > box.y
			);
		});
	}

	function isCovered(element, box) {
		if (isUnderPopup(element, box)) {
			return true;
		}
		const home = element.closest('.note-split') ?? element.parentElement;
		for (let i = 0; i < GRID * GRID; i += 1) {
			const x = box.x + ((i % GRID) + 0.5) * (box.width / GRID);
			const y = box.y + (Math.floor(i / GRID) + 0.5) * (box.height / GRID);
			const top = document.elementFromPoint(x, y);
			if (top === null || top === element || top.closest('.tooltip')) {
				continue;
			}
			if (!home.contains(top)) {
				return true;
			}
		}
		return false;
	}

	function describe([element, { id, url }]) {
		const box = visibleBox(element);
		const shown = box.width > 0 && box.height > 0 && !isCovered(element, box);
		return { id, url, shown, ...box };
	}

	function update() {
		frame = 0;
		document.querySelectorAll(FRAMES).forEach(adopt);
		for (const element of pages.keys()) {
			if (!element.isConnected) {
				pages.delete(element);
			}
		}
		const message = JSON.stringify([...pages].map(describe));
		if (message !== sent) {
			sent = message;
			// oxlint-disable-next-line unicorn/require-post-message-target-origin -- WebKit's own channel takes only the message.
			window.webkit.messageHandlers.webPages.postMessage(message);
		}
	}

	function schedule() {
		frame ||= requestAnimationFrame(update);
	}

	// A click in a page makes its pane the active one, as Trilium does for
	// its iframe when the window loses focus to it.
	document.addEventListener('lunar-page-focus', (event) => {
		const found = [...pages].find(([, page]) => page.id === event.detail);
		if (found) {
			found[0].focus();
			window.dispatchEvent(new Event('blur'));
		}
	});

	new MutationObserver(schedule).observe(document.documentElement, {
		childList: true,
		subtree: true,
		attributes: true,
		attributeFilter: ['class', 'style'],
	});
	window.addEventListener('resize', schedule);
	document.addEventListener('scroll', schedule, true);
	document.addEventListener('transitionend', schedule, true);
	// Layout can move without any of these.
	setInterval(() => {
		if (pages.size > 0) {
			schedule();
		}
	}, 500);
	schedule();
})();
