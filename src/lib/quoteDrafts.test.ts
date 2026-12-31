import { expect, it } from 'vitest';

import { QuoteDrafts } from './quoteDrafts.svelte';

it('keeps quotes per conversation and removes only the ones sent', () => {
	const drafts = new QuoteDrafts();
	drafts.add('one', { text: 'a', comment: '' });
	drafts.add('two', { text: 'b', comment: '' });
	const sent = drafts.list('one');
	drafts.add('one', { text: 'c', comment: 'added while sending' });
	drafts.remove('one', sent);
	expect(drafts.list('one').map((quote) => quote.text)).toEqual(['c']);
	expect(drafts.list('two').map((quote) => quote.text)).toEqual(['b']);
});
