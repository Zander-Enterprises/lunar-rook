// Runs in every frame of the notes. Trilium's server build copies with
// `document.execCommand('copy')`, which WebKitGTK reports as failed inside
// the sandboxed iframe of the Passwords screen. This hands the text to the
// app to copy instead.
(() => {
	const handler = window.webkit?.messageHandlers?.notesClipboard;
	if (!handler) {
		return;
	}
	// Always called with `.call(this, ...)` below.
	// oxlint-disable-next-line typescript/unbound-method
	const execCommand = Document.prototype.execCommand;
	Document.prototype.execCommand = function (command, ...rest) {
		if (typeof command !== 'string' || command.toLowerCase() !== 'copy') {
			return execCommand.call(this, command, ...rest);
		}
		// Runs in pages embedded in notes too: like a real copy, only on a click.
		if (!navigator.userActivation?.isActive) {
			return execCommand.call(this, command, ...rest);
		}
		// Asks the page's own copy listeners for the text, as a real copy would.
		const data = new DataTransfer();
		this.dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
		const text = data.getData('text/plain');
		// Nothing set by a listener: a plain copy of the selection, which works.
		if (!text) {
			return execCommand.call(this, command, ...rest);
		}
		// A WebKit message handler, not `window.postMessage`: it has no origin.
		// oxlint-disable-next-line unicorn/require-post-message-target-origin
		handler.postMessage(text);
		return true;
	};
})();
