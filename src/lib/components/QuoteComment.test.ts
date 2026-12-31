// @vitest-environment happy-dom
import { mount, tick, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import QuoteComment from './QuoteComment.svelte';

const onQuote = vi.fn();
let container: HTMLDivElement;
let app: ReturnType<typeof mount>;

beforeEach(async () => {
	container = document.createElement('div');
	container.innerHTML = `
		<div class="reply" id="one"><p>first reply</p><button>Copy</button></div>
		<div class="reply" id="two"><p>second reply</p></div>
		<div class="mine"><p>my words</p></div>`;
	document.body.append(container);
	app = mount(QuoteComment, { target: document.body, props: { container, selector: '.reply', onQuote } });
	await tick();
});

afterEach(async () => {
	await unmount(app);
	document.body.innerHTML = '';
	onQuote.mockReset();
});

async function select(start: string, end = start): Promise<void> {
	const range = document.createRange();
	range.setStart(container.querySelector(start)!, 0);
	const last = container.querySelector(end)!;
	range.setEnd(last, last.childNodes.length);
	const selection = window.getSelection()!;
	selection.removeAllRanges();
	selection.addRange(range);
	document.dispatchEvent(new Event('selectionchange'));
	await tick();
}

const button = () => document.querySelector<HTMLButtonElement>('.quote-comment button');
const box = () => document.querySelector('textarea');

async function press(key: string, shiftKey = false): Promise<void> {
	box()!.dispatchEvent(new KeyboardEvent('keydown', { key, shiftKey, bubbles: true, cancelable: true }));
	await tick();
}

async function openBox(): Promise<void> {
	await select('#one p');
	button()!.click();
	await tick();
}

test('Enter adds the quote and comment, without the reply buttons', async () => {
	await select('#one');
	button()!.click();
	await tick();
	box()!.value = 'why?';
	box()!.dispatchEvent(new Event('input', { bubbles: true }));
	await press('Enter', true);
	expect(onQuote).not.toHaveBeenCalled();
	await press('Enter');
	expect(onQuote).toHaveBeenCalledExactlyOnceWith({ text: 'first reply', comment: 'why?' });
	expect(box()).toBeNull();
});

test('an empty comment is allowed', async () => {
	await openBox();
	await press('Enter');
	expect(onQuote).toHaveBeenCalledExactlyOnceWith({ text: 'first reply', comment: '' });
});

test('Escape cancels and stays inside the box', async () => {
	const outer = vi.fn();
	window.addEventListener('keydown', outer);
	await openBox();
	await press('Escape');
	window.removeEventListener('keydown', outer);
	expect(box()).toBeNull();
	expect(onQuote).not.toHaveBeenCalled();
	expect(outer).not.toHaveBeenCalled();
});

test('the box keeps its quote when the reply is rendered again', async () => {
	await openBox();
	container.querySelector('#one')!.innerHTML = '<p>streamed on</p>';
	window.getSelection()!.removeAllRanges();
	document.dispatchEvent(new Event('selectionchange'));
	document.dispatchEvent(new Event('scroll'));
	await tick();
	await press('Enter');
	expect(onQuote).toHaveBeenCalledExactlyOnceWith({ text: 'first reply', comment: '' });
});

test('a press outside closes the box', async () => {
	await openBox();
	document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
	await tick();
	expect(box()).toBeNull();
});

test('a press outside keeps a comment that has been typed', async () => {
	await openBox();
	box()!.value = 'half a thought';
	box()!.dispatchEvent(new Event('input', { bubbles: true }));
	document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
	await tick();
	expect(box()!.value).toBe('half a thought');
});

test('a triple-click that spills to the start of the next reply still counts', async () => {
	await select('#one p');
	const range = window.getSelection()!.getRangeAt(0);
	range.setEnd(container.querySelector('#two p')!, 0);
	document.dispatchEvent(new Event('selectionchange'));
	await tick();
	button()!.click();
	await tick();
	await press('Enter');
	expect(onQuote).toHaveBeenCalledExactlyOnceWith({ text: 'first reply', comment: '' });
});

test('a selection over a whole reply in between shows nothing', async () => {
	container
		.querySelector('.mine')!
		.insertAdjacentHTML('beforebegin', '<div class="reply" id="three"><p>third</p></div>');
	await select('#one p');
	window.getSelection()!.getRangeAt(0).setEnd(container.querySelector('#three p')!, 0);
	document.dispatchEvent(new Event('selectionchange'));
	await tick();
	expect(button()).toBeNull();
});

test('shows nothing across two replies, outside a reply, or collapsed', async () => {
	await select('#one p', '#two p');
	expect(button()).toBeNull();
	await select('.mine p');
	expect(button()).toBeNull();
	await select('#one p');
	expect(button()).not.toBeNull();
	window.getSelection()!.removeAllRanges();
	document.dispatchEvent(new Event('selectionchange'));
	await tick();
	expect(button()).toBeNull();
});
