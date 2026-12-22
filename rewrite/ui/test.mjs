import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createViewer,
  highlightScalars,
  mount,
  routeOf,
  scalarLength,
  syntheticReadPort,
} from './app.js';

const pin = (revision) => ({ version: 1, corpus: 'synthetic', revision });

function allText(item) {
  if (typeof item === 'string' || typeof item === 'number') return String(item);
  if (!item || !Array.isArray(item.children)) return '';
  return item.children.map(allText).join(' ');
}

function allTags(item, out = []) {
  if (!item || typeof item !== 'object') return out;
  if (item.tag) out.push(item.tag);
  for (const child of item.children || []) allTags(child, out);
  return out;
}

function findNode(item, predicate, out = []) {
  if (!item || typeof item !== 'object') return out;
  if (predicate(item)) out.push(item);
  for (const child of item.children || []) findNode(child, predicate, out);
  return out;
}

function markText(tree) {
  const marks = findNode(tree, (item) => item.tag === 'mark');
  return marks.map(allText).join('');
}

function exploreFixture({ at = pin('rev-2'), since = pin('rev-1'), total = 94, matched = 93 } = {}) {
  const documents = Array.from({ length: 10 }, (_, i) => ({
    id: `document:doc-${String(i).padStart(2, '0')}`,
    document: `doc-${String(i).padStart(2, '0')}`,
    origin: `https://example.test/doc-${String(i).padStart(2, '0')}`,
    custody: 'Personal',
    record_hash: String(i).repeat(64).slice(0, 64),
  }));
  return {
    at,
    since,
    total,
    matched,
    missing: 1,
    fields: [{ id: 'field:author', field: 'author', documents: 93 }],
    groups: [{ id: 'group:bucket:bucket-00', value: 'bucket-00', documents: 8 }],
    documents,
    delta: {
      from: pin('rev-1'),
      to: pin('rev-2'),
      added: ['document:doc-93'],
      removed: [],
      changed: ['document:doc-00'],
    },
  };
}

test('routes parse the three views and record-scoped claims', () => {
  assert.equal(routeOf('/map'), 'map');
  assert.equal(routeOf('/explore/'), 'explore');
  assert.equal(routeOf('/claims'), 'claims');
  assert.equal(routeOf('/claims/sep-all/'), 'claims');
  assert.equal(routeOf('/unknown'), null);
});

test('Unicode scalar highlighting uses code points rather than UTF-16 units', () => {
  const text = '𝔘nïcode 😀 note café <b>bold</b> £10';
  const quote = 'note café <b>bold</b> £10';
  const start = scalarLength(text.slice(0, text.indexOf(quote)));
  const end = start + scalarLength(quote);
  const range = highlightScalars(text, start, end);
  assert.equal(range.mark, quote);
  assert.equal(range.before + range.mark + range.after, text);
  assert.notEqual(text.indexOf(quote), start, 'astral prefix makes UTF-16 offset differ');
  assert.throws(() => highlightScalars(text, -1, 2), RangeError);
  assert.throws(() => highlightScalars(text, 0, scalarLength(text) + 1), RangeError);
});

test('explore view shows 93 matches, missing data, scope, dates, media, prior revisions and text safely', async () => {
  const calls = [];
  const read = {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Synthetic <script>alert(1)</script> scope',
        revision: 'rev-2',
        current: pin('rev-2'),
        dates: { from: '2026-01-01', to: '2026-01-31' },
        missing_media: ['Seoul meeting recording (not held)', 'speech model unavailable'],
        revisions: [{ revision: 'rev-1' }],
      };
    },
    async explore(options) {
      calls.push(options);
      return exploreFixture();
    },
  };
  const viewer = createViewer({
    read,
    location: { pathname: '/explore', search: '?contains=candidate&by=bucket&limit=10' },
  });
  await viewer.load();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].contains, 'candidate');
  assert.equal(calls[0].by, 'bucket');
  assert.equal(calls[0].limit, 10);
  const tree = viewer.tree();
  const text = allText(tree);
  assert.match(text, /Scope: Synthetic <script>alert\(1\)<\/script> scope/);
  assert.match(text, /Dates: 2026-01-01 to 2026-01-31/);
  assert.match(text, /Missing media: Seoul meeting recording \(not held\); speech model unavailable/);
  assert.match(text, /Prior revisions: rev-1/);
  assert.match(text, /Total: 94\. Matched: 93\. Missing metadata: 1\. Showing: 10\./);
  assert.match(text, /Showing 10 of 93 matched documents \(limit 10\)/);
  assert.match(text, /Changes since rev-1: added 1, removed 0, changed 1\./);
  assert.match(text, /bucket-00: 8 documents/);
  assert.ok(!allTags(tree).includes('script'), 'untrusted content must stay text');
});

test('map edges open a document receipt and highlight its exact span', async () => {
  const text = '𝔘nïcode 😀 note café <b>bold</b> £10';
  const quote = 'café <b>bold</b>';
  const start = scalarLength(text.slice(0, text.indexOf(quote)));
  const end = start + scalarLength(quote);
  const doc = {
    id: 'document:doc-a',
    document: 'doc-a',
    origin: 'https://example.test/<script>alert(1)</script>',
    custody: 'Personal',
    record_hash: 'a'.repeat(64),
    time: null,
    group: 'thread-1',
  };
  let opened = 0;
  const read = {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Map scope',
        revision: 'rev-2',
        current: pin('rev-2'),
        dates: '2026-01-01',
        missing_media: [],
        revisions: [],
      };
    },
    async map() {
      return {
        at: pin('rev-2'),
        since: null,
        documents: [doc],
        groups: [{ id: 'group:thread:thread-1', value: 'thread-1', documents: ['doc-a'] }],
        missing: 1,
        delta: null,
      };
    },
    async openDocument(item) {
      opened += 1;
      return {
        text,
        quote,
        start,
        end,
        origin: item.origin,
        custody: item.custody,
        record_hash: item.record_hash,
        time: item.time,
        group: item.group,
      };
    },
  };
  const viewer = createViewer({ read, location: { pathname: '/map', search: '' } });
  await viewer.load();
  let tree = viewer.tree();
  assert.match(allText(tree), /Missing metadata: 1/);
  assert.match(allText(tree), /doc-a \(date missing\)/);
  const [edge] = findNode(tree, (item) => item.attrs?.['data-document'] === 'doc-a');
  assert.ok(edge, 'map edge button exists');
  await edge.attrs.onclick();
  assert.equal(opened, 1);
  assert.equal(viewer.state.selection.error, null);
  tree = viewer.tree();
  const receiptText = allText(tree);
  assert.match(receiptText, /Exact receipt/);
  assert.match(receiptText, /Origin https:\/\/example\.test\/<script>alert\(1\)<\/script>/);
  assert.match(receiptText, /Date date missing/);
  assert.equal(markText(tree), quote);
  assert.ok(!allTags(tree).includes('script'));
  const [selected] = findNode(tree, (item) => item.attrs?.['data-document'] === 'doc-a');
  assert.equal(selected.attrs['aria-pressed'], 'true');
});

test('claims open the exact receipt, verify the quote and refuse tampering', async () => {
  const text = '𝔘nïcode 😀 note café <b>bold</b> £10';
  const quote = 'note café <b>bold</b> £10';
  const start = scalarLength(text.slice(0, text.indexOf(quote)));
  const end = start + scalarLength(quote);
  const claim = {
    id: 'claim:doc-a:record.note',
    fact: { subject: 'record', field: 'record.note', value: 'café <b>bold</b>' },
    citation: {
      at: pin('rev-2'),
      document: 'doc-a',
      record_hash: 'a'.repeat(64),
      start,
      end,
      quote_hash: 'b'.repeat(64),
    },
    quote,
    origin: 'https://example.test/<script>alert(1)</script>',
    custody: 'Personal',
    text_hash: 'c'.repeat(64),
  };
  let tamper = false;
  const read = {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Claims scope',
        revision: 'rev-2',
        current: pin('rev-2'),
        dates: 'not dated',
        missing_media: ['recording missing'],
        revisions: [],
      };
    },
    async claims() {
      return { at: pin('rev-2'), since: null, claims: [claim], delta: null };
    },
    async reopen(citation) {
      assert.deepEqual(citation, claim.citation);
      return {
        quote: tamper ? 'a different quote' : quote,
        text,
        origin: claim.origin,
        custody: claim.custody,
        text_hash: claim.text_hash,
        facts: [claim.fact],
        single_valued: [],
      };
    },
  };
  const viewer = createViewer({ read, location: { pathname: '/claims', search: '' } });
  await viewer.load();
  let tree = viewer.tree();
  const [claimButton] = findNode(tree, (item) => item.attrs?.['data-claim'] === claim.id);
  assert.ok(claimButton);
  await claimButton.attrs.onclick();
  assert.equal(viewer.state.selection.error, null);
  tree = viewer.tree();
  const receiptText = allText(tree);
  assert.match(receiptText, /Claim record\.note record = café <b>bold<\/b>/);
  assert.match(receiptText, /Span 10\.\.35 \(Unicode scalars\)/);
  assert.match(receiptText, /Origin https:\/\/example\.test\/<script>alert\(1\)<\/script>/);
  assert.equal(markText(tree), quote);

  tamper = true;
  await viewer.selectClaim(claim);
  assert.match(viewer.state.selection.error, /does not match/);
  tree = viewer.tree();
  assert.match(allText(tree), /does not match/);
  assert.ok(!allTags(tree).includes('script'));
});

test('refresh after an edit reports the delta and ignores stale async responses', async () => {
  const seen = [];
  let revision = 'rev-1';
  const read = {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Refresh scope',
        revision,
        current: pin(revision),
        dates: '2026-01-01',
        missing_media: [],
        revisions: revision === 'rev-2' ? [{ revision: 'rev-1' }] : [],
      };
    },
    async explore(options) {
      seen.push(options);
      if (revision === 'rev-1') {
        return {
          at: pin('rev-1'),
          since: null,
          total: 1,
          matched: 1,
          missing: 0,
          fields: [],
          groups: [],
          documents: [
            {
              id: 'document:doc-1',
              document: 'doc-1',
              origin: 'https://example.test/1',
              custody: 'Personal',
              record_hash: '1'.repeat(64),
            },
          ],
          delta: null,
        };
      }
      return {
        at: pin('rev-2'),
        since: pin('rev-1'),
        total: 2,
        matched: 2,
        missing: 0,
        fields: [],
        groups: [],
        documents: [
          {
            id: 'document:doc-1',
            document: 'doc-1',
            origin: 'https://example.test/1',
            custody: 'Personal',
            record_hash: '2'.repeat(64),
          },
          {
            id: 'document:doc-2',
            document: 'doc-2',
            origin: 'https://example.test/2',
            custody: 'Personal',
            record_hash: '3'.repeat(64),
          },
        ],
        delta: {
          from: pin('rev-1'),
          to: pin('rev-2'),
          added: ['document:doc-2'],
          removed: [],
          changed: ['document:doc-1'],
        },
      };
    },
  };
  const viewer = createViewer({ read, location: { pathname: '/explore', search: '' } });
  await viewer.load();
  assert.equal(viewer.state.projection.at.revision, 'rev-1');
  revision = 'rev-2';
  await viewer.refresh();
  assert.equal(seen[1].at, null);
  assert.equal(seen[1].since.revision, 'rev-1');
  assert.equal(viewer.state.projection.at.revision, 'rev-2');
  const text = allText(viewer.tree());
  assert.match(text, /Changes since rev-1: added 1, removed 0, changed 1\./);
  assert.match(text, /doc-2/);
  assert.match(text, /Prior revisions: rev-1/);

  // A stale response resolving after a newer one must not replace the view.
  const pending = [];
  const delayed = {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Delayed scope',
        revision: 'rev-3',
        current: pin('rev-3'),
        dates: '2026-01-01',
        missing_media: [],
        revisions: [],
      };
    },
    explore(options) {
      return new Promise((resolve) => pending.push({ options, resolve }));
    },
  };
  const delayedViewer = createViewer({ read: delayed, location: { pathname: '/explore', search: '' } });
  const first = delayedViewer.load();
  const second = delayedViewer.refresh();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(pending.length, 2);
  pending[1].resolve({
    at: pin('rev-2'),
    since: null,
    total: 1,
    matched: 1,
    missing: 0,
    fields: [],
    groups: [],
    documents: [],
    delta: null,
  });
  await second;
  assert.equal(delayedViewer.state.projection.at.revision, 'rev-2');
  pending[0].resolve({
    at: pin('rev-1'),
    since: null,
    total: 1,
    matched: 1,
    missing: 0,
    fields: [],
    groups: [],
    documents: [],
    delta: null,
  });
  await first;
  assert.equal(delayedViewer.state.projection.at.revision, 'rev-2');

  // A pinned old revision is shown as stale with an explicit refresh path.
  const pinned = createViewer({
    read: {
      async describe() {
        return {
          corpus: 'synthetic',
          scope: 'Stale scope',
          revision: 'rev-3',
          current: pin('rev-3'),
          dates: '2026-01-01',
          missing_media: [],
          revisions: [],
        };
      },
      async explore() {
        return {
          at: pin('rev-2'),
          since: null,
          total: 1,
          matched: 1,
          missing: 0,
          fields: [],
          groups: [],
          documents: [],
          delta: null,
        };
      },
    },
    location: { pathname: '/explore', search: '' },
  });
  await pinned.load();
  const staleText = allText(pinned.tree());
  assert.match(staleText, /Stale view: pinned at rev-2; current is rev-3\./);
  assert.match(staleText, /Refresh to current/);
});

test('mount renders untrusted text as text nodes and synthetic port works explicitly', async () => {
  class FakeText {
    constructor(value) {
      this.textContent = value;
    }
  }
  class FakeElement {
    constructor(tag) {
      this.tagName = tag;
      this.children = [];
      this.attrs = {};
      this.listeners = {};
      this.value = '';
      this.checked = false;
      this.hidden = false;
      this.disabled = false;
    }
    appendChild(child) {
      this.children.push(child);
      return child;
    }
    replaceChildren(...children) {
      this.children = children;
    }
    setAttribute(key, value) {
      this.attrs[key] = String(value);
    }
    getAttribute(key) {
      return this.attrs[key] ?? null;
    }
    removeAttribute(key) {
      delete this.attrs[key];
    }
    addEventListener(name, handler) {
      this.listeners[name] = handler;
    }
  }
  const fakeDocument = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (value) => new FakeText(value),
  };
  const viewer = createViewer({
    read: {
      async describe() {
        return {
          corpus: 'synthetic',
          scope: 'Scope <script>alert(1)</script>',
          revision: 'rev-1',
          current: pin('rev-1'),
          dates: '2026-01-01',
          missing_media: [],
          revisions: [],
        };
      },
      async explore() {
        return {
          at: pin('rev-1'),
          since: null,
          total: 0,
          matched: 0,
          missing: 0,
          fields: [],
          groups: [],
          documents: [],
          delta: null,
        };
      },
    },
    location: { pathname: '/explore', search: '' },
  });
  const root = new FakeElement('main');
  mount(viewer, root, fakeDocument);
  await viewer.load();
  const tags = [];
  const texts = [];
  const walk = (item) => {
    if (item instanceof FakeText) texts.push(item.textContent);
    if (item instanceof FakeElement) {
      tags.push(item.tagName);
      item.children.forEach(walk);
    }
  };
  walk(root);
  assert.ok(!tags.includes('script'));
  assert.ok(texts.some((value) => value.includes('Scope: Scope <script>alert(1)</script>')));
  const buttons = [];
  const collectButtons = (item) => {
    if (item instanceof FakeElement) {
      if (item.tagName === 'button') buttons.push(item);
      item.children.forEach(collectButtons);
    }
  };
  collectButtons(root);
  assert.ok(buttons.some((button) => typeof button.listeners.click === 'function'));

  const synthetic = createViewer({
    read: syntheticReadPort(),
    location: { pathname: '/claims', search: '' },
  });
  await synthetic.load();
  await synthetic.selectClaim(synthetic.state.projection.claims[0]);
  assert.equal(synthetic.state.selection.error, null);
  assert.equal(markText(synthetic.tree()), 'note café <b>bold</b> £10');
});
