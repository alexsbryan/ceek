// Small accessible local viewer for the /map, /explore and /claims views.
//
// The viewer receives an injected read port. Until the HTTP host is wired,
// callers pass synthetic responses with this shape:
//
//   read.describe() -> { corpus, scope, revision, current?, dates?,
//                        missing_media?, revisions? }
//   read.map({ at, since, group_by, time_by }) -> MapProjection
//   read.explore({ at, since, fields, contains, by, limit }) -> ExploreProjection
//   read.claims({ at, since }) -> ClaimProjection
//   read.reopen(citation) -> Passage with quote, origin, custody, text_hash
//   read.openDocument(document) -> receipt with text or quote and metadata
//
// All untrusted content becomes text nodes. Citation offsets are Unicode
// scalar offsets, so highlighting uses code-point slicing rather than UTF-16
// string indices.

export function routeOf(pathname = '/') {
  const clean = String(pathname).split('?')[0].replace(/\/+$/, '') || '/';
  if (clean === '/map' || clean.endsWith('/map')) return 'map';
  if (clean === '/explore' || clean.endsWith('/explore')) return 'explore';
  if (clean === '/claims' || clean.includes('/claims/')) return 'claims';
  return null;
}

export function scalarLength(value) {
  return Array.from(String(value)).length;
}

export function highlightScalars(text, start, end) {
  const source = String(text);
  const chars = Array.from(source);
  if (
    !Number.isInteger(start) ||
    !Number.isInteger(end) ||
    start < 0 ||
    end < start ||
    end > chars.length
  ) {
    throw new RangeError(`invalid Unicode scalar range ${start}..${end} for ${chars.length} scalars`);
  }
  return {
    before: chars.slice(0, start).join(''),
    mark: chars.slice(start, end).join(''),
    after: chars.slice(end).join(''),
  };
}

function node(tag, attrs, ...children) {
  const flat = [];
  const add = (child) => {
    if (child === null || child === undefined || child === false) return;
    if (Array.isArray(child)) {
      child.forEach(add);
      return;
    }
    flat.push(child);
  };
  children.forEach(add);
  return { tag, attrs: attrs || {}, children: flat };
}

function text(value) {
  return String(value);
}

function formatDates(describe, projection) {
  const dates = describe && describe.dates;
  if (typeof dates === 'string' && dates.trim()) return dates;
  if (dates && !Array.isArray(dates) && typeof dates === 'object') {
    const from = dates.from ?? 'not reported';
    const to = dates.to ?? 'not reported';
    return `${from} to ${to}`;
  }
  if (Array.isArray(dates) && dates.length) return dates.join(', ');
  const times = (projection?.documents || [])
    .map((doc) => doc.time)
    .filter((value) => typeof value === 'string' && value.trim());
  if (times.length) {
    const sorted = [...times].sort();
    return sorted[0] === sorted[sorted.length - 1]
      ? sorted[0]
      : `${sorted[0]} to ${sorted[sorted.length - 1]}`;
  }
  return 'not reported';
}

function formatMissingMedia(describe, projection) {
  const media = describe?.missing_media ?? projection?.missing_media;
  if (Array.isArray(media)) return media.length ? media.join('; ') : 'none named';
  if (typeof media === 'string' && media.trim()) return media;
  return 'not reported';
}

function formatPriorRevisions(describe, projection) {
  const found = [];
  const push = (value) => {
    if (!value) return;
    const revision = typeof value === 'string' ? value : value.revision;
    if (typeof revision === 'string' && revision && !found.includes(revision)) {
      found.push(revision);
    }
  };
  if (Array.isArray(describe?.revisions)) describe.revisions.forEach(push);
  push(projection?.since);
  push(projection?.delta?.from);
  return found.length ? found.join(', ') : 'none reported';
}

function currentRevision(describe) {
  const current = describe?.current;
  if (typeof current === 'string') return current;
  if (current && typeof current.revision === 'string') return current.revision;
  return typeof describe?.revision === 'string' ? describe.revision : null;
}

function staleMessage(projection, describe) {
  const at = projection?.at?.revision;
  const current = currentRevision(describe);
  if (typeof at === 'string' && typeof current === 'string' && at !== current) {
    return `Stale view: pinned at ${at}; current is ${current}. Refresh to see edits.`;
  }
  return null;
}

function deltaNode(delta) {
  if (!delta) return null;
  const added = delta.added || [];
  const removed = delta.removed || [];
  const changed = delta.changed || [];
  return node(
    'div',
    { class: 'delta', role: 'status' },
    node(
      'p',
      null,
      `Changes since ${delta.from?.revision ?? 'prior revision'}: added ${added.length}, removed ${removed.length}, changed ${changed.length}.`,
    ),
    added.length ? node('p', { class: 'ids' }, `Added: ${added.join(', ')}`) : null,
    removed.length ? node('p', { class: 'ids' }, `Removed: ${removed.join(', ')}`) : null,
    changed.length ? node('p', { class: 'ids' }, `Changed: ${changed.join(', ')}`) : null,
  );
}

function receiptQuoteNodes(selection) {
  const receipt = selection.receipt;
  const item = selection.item;
  const start = selection.kind === 'claim' ? item.citation.start : receipt.start ?? item?.start;
  const end = selection.kind === 'claim' ? item.citation.end : receipt.end ?? item?.end;
  if (typeof receipt.text === 'string' && Number.isInteger(start) && Number.isInteger(end)) {
    const range = highlightScalars(receipt.text, start, end);
    return node(
      'blockquote',
      { class: 'quote', cite: receipt.origin ?? item?.origin ?? null },
      node('span', null, range.before),
      node('mark', null, range.mark),
      node('span', null, range.after),
    );
  }
  const quote = typeof receipt.quote === 'string' ? receipt.quote : item?.quote;
  if (typeof quote === 'string') {
    return node('blockquote', { class: 'quote' }, node('mark', null, quote));
  }
  return node('p', { class: 'note' }, 'No quote in receipt.');
}

export function createViewer({ read, location = { pathname: '/map', search: '' } } = {}) {
  const view = routeOf(location.pathname);
  const params = new URLSearchParams(location.search || '');
  const parsedLimit = Number.parseInt(params.get('limit') || '10', 10);
  const filters = {
    contains: params.get('contains') || '',
    by: params.get('by') || '',
    timeBy: params.get('time_by') || '',
    limit: Number.isInteger(parsedLimit) && parsedLimit > 0 ? parsedLimit : 10,
    fields: {},
  };
  for (const [key, value] of params) {
    if (key.startsWith('field.')) filters.fields[key.slice(6)] = value;
  }

  const state = {
    view,
    loading: false,
    error: view
      ? null
      : `Unknown view ${location.pathname}; choose /map, /explore or /claims.`,
    describe: null,
    projection: null,
    since: null,
    pinnedAt: null,
    stale: null,
    selection: null,
    filters,
  };

  let loadToken = 0;
  let selectionToken = 0;

  const viewer = {
    state,
    onRender: null,
    async load({ since = state.since, pin = state.pinnedAt } = {}) {
      if (!state.view) {
        notify();
        return;
      }
      if (!read) {
        state.error = 'No read port injected: provide a read port or use ?synthetic=1 explicitly.';
        notify();
        return;
      }
      const method = state.view;
      if (typeof read[method] !== 'function') {
        state.error = `Read port has no ${method} method.`;
        notify();
        return;
      }
      const mine = ++loadToken;
      state.loading = true;
      state.error = null;
      notify();
      try {
        const describe =
          typeof read.describe === 'function' ? await read.describe() : null;
        let options;
        if (method === 'map') {
          options = {
            at: pin,
            since,
            group_by: state.filters.by || null,
            time_by: state.filters.timeBy || null,
          };
        } else if (method === 'explore') {
          options = {
            at: pin,
            since,
            fields: state.filters.fields,
            contains: state.filters.contains || null,
            by: state.filters.by || null,
            limit: state.filters.limit,
          };
        } else {
          options = { at: pin, since };
        }
        const projection = await read[method](options);
        if (mine !== loadToken) return;
        if (!projection || !projection.at || typeof projection.at.revision !== 'string') {
          throw new Error(`${method} response has no pinned revision`);
        }
        state.describe = describe;
        state.projection = projection;
        state.since = projection.since ?? projection.delta?.from ?? null;
        state.stale = staleMessage(projection, describe);
        state.loading = false;
      } catch (error) {
        if (mine !== loadToken) return;
        state.loading = false;
        state.error = error && error.message ? error.message : String(error);
      }
      notify();
    },
    async refresh() {
      const old = state.projection?.at ?? null;
      state.pinnedAt = null;
      state.since = old;
      state.selection = null;
      await viewer.load({ since: old, pin: null });
    },
    async viewAt(revision) {
      const at = state.projection?.at;
      if (!at) return;
      const pin = { ...at, revision };
      state.pinnedAt = pin;
      state.since = null;
      state.selection = null;
      await viewer.load({ since: null, pin });
    },
    async applyFilters() {
      state.pinnedAt = null;
      state.since = null;
      await viewer.load({ since: null, pin: null });
    },
    setFilters(partial) {
      Object.assign(state.filters, partial || {});
    },
    async selectClaim(claim) {
      const mine = ++selectionToken;
      state.selection = { kind: 'claim', item: claim, loading: true, receipt: null, error: null };
      notify();
      try {
        if (!read || typeof read.reopen !== 'function') {
          throw new Error('Read port has no reopen method.');
        }
        const receipt = await read.reopen(claim.citation);
        if (mine !== selectionToken) return;
        if (!receipt || typeof receipt.quote !== 'string') {
          throw new Error('reopen response has no quote.');
        }
        if (receipt.quote !== claim.quote) {
          throw new Error('receipt quote does not match the claim.');
        }
        if (typeof receipt.text === 'string') {
          const range = highlightScalars(
            receipt.text,
            claim.citation.start,
            claim.citation.end,
          );
          if (range.mark !== receipt.quote) {
            throw new Error('highlighted span does not match the receipt quote.');
          }
        }
        state.selection = {
          kind: 'claim',
          item: claim,
          loading: false,
          receipt,
          error: null,
        };
      } catch (error) {
        if (mine !== selectionToken) return;
        state.selection = {
          kind: 'claim',
          item: claim,
          loading: false,
          receipt: null,
          error: error && error.message ? error.message : String(error),
        };
      }
      notify();
    },
    async openDocument(document) {
      const mine = ++selectionToken;
      state.selection = {
        kind: 'document',
        item: document,
        loading: true,
        receipt: null,
        error: null,
      };
      notify();
      try {
        if (!read || typeof read.openDocument !== 'function') {
          throw new Error('Read port has no openDocument method.');
        }
        const receipt = await read.openDocument(document);
        if (mine !== selectionToken) return;
        if (
          !receipt ||
          (typeof receipt.text !== 'string' && typeof receipt.quote !== 'string')
        ) {
          throw new Error('document receipt has no text or quote.');
        }
        if (typeof receipt.text === 'string' && Number.isInteger(receipt.start) && Number.isInteger(receipt.end)) {
          const range = highlightScalars(receipt.text, receipt.start, receipt.end);
          if (typeof receipt.quote === 'string' && range.mark !== receipt.quote) {
            throw new Error('highlighted span does not match the document receipt.');
          }
        }
        state.selection = {
          kind: 'document',
          item: document,
          loading: false,
          receipt,
          error: null,
        };
      } catch (error) {
        if (mine !== selectionToken) return;
        state.selection = {
          kind: 'document',
          item: document,
          loading: false,
          receipt: null,
          error: error && error.message ? error.message : String(error),
        };
      }
      notify();
    },
    tree() {
      return buildTree(viewer);
    },
  };

  function notify() {
    if (viewer.onRender) viewer.onRender();
  }

  return viewer;
}

function buildMeta(viewer) {
  const { state } = viewer;
  const describe = state.describe;
  const projection = state.projection;
  const at = projection?.at;
  const scope =
    typeof describe?.scope === 'string' && describe.scope.trim()
      ? describe.scope
      : 'not reported';
  const corpus = at?.corpus ?? describe?.corpus ?? 'not reported';
  const revision = at?.revision ?? describe?.revision ?? 'not reported';
  const dates = formatDates(describe, projection);
  const media = formatMissingMedia(describe, projection);
  const priors = formatPriorRevisions(describe, projection);
  const missing = projection?.missing;
  return node(
    'section',
    { class: 'meta', 'aria-label': 'Scope and record' },
    node('h1', null, `${state.view ? state.view[0].toUpperCase() + state.view.slice(1) : 'Pages'} view`),
    node('p', { 'data-field': 'scope' }, `Scope: ${scope}`),
    node('p', { 'data-field': 'revision' }, `Record: ${corpus}@${revision}`),
    node('p', { 'data-field': 'dates' }, `Dates: ${dates}`),
    node('p', { 'data-field': 'missing-media' }, `Missing media: ${media}`),
    node('p', { 'data-field': 'prior-revisions' }, `Prior revisions: ${priors}`),
    missing === undefined
      ? null
      : node('p', { 'data-field': 'missing-metadata' }, `Missing metadata: ${missing}`),
  );
}

function buildReceipt(viewer) {
  const selection = viewer.state.selection;
  if (!selection) {
    return node(
      'aside',
      { class: 'receipt', 'aria-label': 'Exact receipt', 'aria-live': 'polite' },
      node('h2', null, 'Exact receipt'),
      node('p', { class: 'note' }, 'Select a claim or a map edge to open its exact receipt.'),
    );
  }
  if (selection.loading) {
    return node(
      'aside',
      { class: 'receipt', 'aria-label': 'Exact receipt', 'aria-live': 'polite' },
      node('h2', null, 'Exact receipt'),
      node('p', { role: 'status' }, 'Opening exact receipt…'),
    );
  }
  if (selection.error) {
    return node(
      'aside',
      { class: 'receipt', 'aria-label': 'Exact receipt', 'aria-live': 'polite' },
      node('h2', null, 'Exact receipt'),
      node('p', { role: 'alert', class: 'error' }, selection.error),
    );
  }
  const receipt = selection.receipt;
  const item = selection.item;
  const details = [];
  if (selection.kind === 'claim') {
    const citation = item.citation;
    details.push(`Claim: ${item.fact.field} ${item.fact.subject} = ${item.fact.value}`);
    details.push(`Pinned: ${citation.at.corpus}@${citation.at.revision}`);
    details.push(`Document: ${citation.document}`);
    details.push(`Record hash: ${citation.record_hash}`);
    details.push(`Span: ${citation.start}..${citation.end} (Unicode scalars)`);
    details.push(`Quote hash: ${citation.quote_hash}`);
    details.push(`Origin: ${receipt.origin ?? item.origin}`);
    details.push(`Custody: ${receipt.custody ?? item.custody}`);
    details.push(`Text hash: ${receipt.text_hash ?? item.text_hash}`);
  } else {
    details.push(`Document: ${item.document ?? item.id}`);
    details.push(`Origin: ${receipt.origin ?? item.origin}`);
    details.push(`Custody: ${receipt.custody ?? item.custody}`);
    details.push(`Date: ${receipt.time ?? item.time ?? 'date missing'}`);
    details.push(`Group: ${receipt.group ?? item.group ?? 'group missing'}`);
    details.push(`Record hash: ${receipt.record_hash ?? item.record_hash}`);
    if (Number.isInteger(receipt.start) && Number.isInteger(receipt.end)) {
      details.push(`Span: ${receipt.start}..${receipt.end} (Unicode scalars)`);
    }
  }
  return node(
    'aside',
    { class: 'receipt', 'aria-label': 'Exact receipt', 'aria-live': 'polite' },
    node('h2', null, 'Exact receipt'),
    node(
      'dl',
      { class: 'details' },
      details.flatMap((line) => {
        const split = line.indexOf(': ');
        return split > 0
          ? [node('dt', null, line.slice(0, split)), node('dd', null, line.slice(split + 2))]
          : [node('dd', null, line)];
      }),
    ),
    receiptQuoteNodes(selection),
  );
}

function buildMapView(viewer, projection) {
  const { state } = viewer;
  const documents = projection.documents || [];
  const groups = projection.groups || [];
  const selectedId = state.selection?.item?.id;
  const docFor = (id) =>
    documents.find(
      (doc) => doc.document === id || doc.id === id || doc.id === `document:${id}`,
    );
  const documentButton = (doc, label) =>
    node(
      'button',
      {
        type: 'button',
        'data-document': doc.document,
        'aria-pressed': selectedId === doc.id ? 'true' : 'false',
        onclick: () => viewer.openDocument(doc),
      },
      label,
    );
  return node(
    'section',
    { class: 'view-body', 'aria-labelledby': 'map-heading' },
    node('h2', { id: 'map-heading' }, 'Map'),
    node(
      'p',
      null,
      `Documents: ${documents.length}. Groups: ${groups.length}. Missing metadata: ${projection.missing ?? 0}.`,
    ),
    groups.length
      ? node(
          'div',
          { class: 'groups' },
          groups.map((group) =>
            node(
              'section',
              { class: 'group', 'aria-label': `Group ${group.value}` },
              node('h3', null, `${group.value} (${group.documents.length})`),
              node(
                'ul',
                null,
                group.documents.map((id) => {
                  const doc = docFor(id);
                  return node(
                    'li',
                    null,
                    doc
                      ? documentButton(
                          doc,
                          `Open receipt for ${id}${doc.time ? ` on ${doc.time}` : ' (date missing)'}`,
                        )
                      : node('span', { class: 'note' }, `${id} (missing document)`),
                  );
                }),
              ),
            ),
          ),
        )
      : node('p', { class: 'note' }, 'No groups requested.'),
    node('h3', null, 'Documents'),
    node(
      'ul',
      { class: 'documents' },
      documents.map((doc) =>
        node(
          'li',
          null,
          documentButton(
            doc,
            `${doc.document} — ${doc.time ?? 'date missing'} — ${doc.group ?? 'group missing'} — ${doc.origin}`,
          ),
        ),
      ),
    ),
  );
}

function buildExploreView(viewer, projection) {
  const { state } = viewer;
  const documents = projection.documents || [];
  const fields = projection.fields || [];
  const groups = projection.groups || [];
  const selectedId = state.selection?.item?.id;
  const form = node(
    'form',
    {
      class: 'filters',
      onsubmit: (event) => {
        if (event && typeof event.preventDefault === 'function') event.preventDefault();
        viewer.applyFilters();
      },
    },
    node(
      'label',
      null,
      'Text contains',
      node('input', {
        type: 'search',
        name: 'contains',
        value: state.filters.contains,
        oninput: (event) => {
          state.filters.contains = event.target.value;
        },
      }),
    ),
    node(
      'label',
      null,
      'Group by',
      node('input', {
        type: 'text',
        name: 'by',
        list: 'explore-fields',
        value: state.filters.by,
        oninput: (event) => {
          state.filters.by = event.target.value;
        },
      }),
      node(
        'datalist',
        { id: 'explore-fields' },
        fields.map((field) => node('option', { value: field.field })),
      ),
    ),
    node(
      'label',
      null,
      'Limit',
      node('input', {
        type: 'number',
        name: 'limit',
        min: '1',
        value: state.filters.limit,
        oninput: (event) => {
          const parsed = Number.parseInt(event.target.value, 10);
          if (Number.isInteger(parsed) && parsed > 0) state.filters.limit = parsed;
        },
      }),
    ),
    node('button', { type: 'submit' }, 'Apply filters'),
  );
  const limited = documents.length < projection.matched;
  return node(
    'section',
    { class: 'view-body', 'aria-labelledby': 'explore-heading' },
    node('h2', { id: 'explore-heading' }, 'Explore'),
    form,
    node(
      'p',
      null,
      `Total: ${projection.total}. Matched: ${projection.matched}. Missing metadata: ${projection.missing ?? 0}. Showing: ${documents.length}.`,
    ),
    limited
      ? node(
          'p',
          { class: 'note' },
          `Showing ${documents.length} of ${projection.matched} matched documents (limit ${state.filters.limit}); a limited list is a candidate view, not proof of absence.`,
        )
      : null,
    node(
      'div',
      { class: 'columns' },
      node(
        'section',
        { 'aria-label': 'Fields' },
        node('h3', null, 'Fields'),
        node(
          'ul',
          null,
          fields.map((field) => node('li', null, `${field.field}: ${field.documents} documents`)),
        ),
      ),
      node(
        'section',
        { 'aria-label': 'Groups' },
        node('h3', null, 'Groups'),
        node(
          'ul',
          null,
          groups.map((group) => node('li', null, `${group.value}: ${group.documents} documents`)),
        ),
      ),
    ),
    node('h3', null, 'Documents'),
    node(
      'ul',
      { class: 'documents' },
      documents.map((doc) =>
        node(
          'li',
          null,
          node(
            'button',
            {
              type: 'button',
              'data-document': doc.document,
              'aria-pressed': selectedId === doc.id ? 'true' : 'false',
              onclick: () => viewer.openDocument(doc),
            },
            `${doc.document} — ${doc.origin} — ${doc.custody}`,
          ),
        ),
      ),
    ),
  );
}

function buildClaimsView(viewer, projection) {
  const claims = projection.claims || [];
  const selectedId = viewer.state.selection?.item?.id;
  return node(
    'section',
    { class: 'view-body', 'aria-labelledby': 'claims-heading' },
    node('h2', { id: 'claims-heading' }, 'Claims'),
    node('p', null, `Claims: ${claims.length}.`),
    node(
      'ul',
      { class: 'claims' },
      claims.map((claim) =>
        node(
          'li',
          null,
          node(
            'button',
            {
              type: 'button',
              'data-claim': claim.id,
              'aria-pressed': selectedId === claim.id ? 'true' : 'false',
              onclick: () => viewer.selectClaim(claim),
            },
            node('span', { class: 'fact' }, `${claim.fact.field} ${claim.fact.subject} = ${claim.fact.value}`),
            node('span', { class: 'quote' }, claim.quote),
            node(
              'span',
              { class: 'meta-line' },
              `${claim.origin} · ${claim.custody} · ${claim.citation.at.revision}`,
            ),
          ),
        ),
      ),
    ),
  );
}

function buildTree(viewer) {
  const { state } = viewer;
  const projection = state.projection;
  const body = state.loading
    ? node('p', { role: 'status' }, `Loading ${state.view ?? 'view'}…`)
    : state.error
      ? node('p', { role: 'alert', class: 'error' }, state.error)
      : !projection
        ? node('p', { class: 'note' }, 'No projection loaded yet.')
        : state.view === 'map'
          ? buildMapView(viewer, projection)
          : state.view === 'explore'
            ? buildExploreView(viewer, projection)
            : buildClaimsView(viewer, projection);
  return node(
    'div',
    { class: 'viewer' },
    node(
      'header',
      { class: 'top' },
      buildMeta(viewer),
      node(
        'button',
        { type: 'button', class: 'refresh', onclick: () => viewer.refresh() },
        'Refresh',
      ),
    ),
    state.stale
      ? node(
          'div',
          { class: 'stale', role: 'status' },
          node('p', null, state.stale),
          node(
            'button',
            { type: 'button', onclick: () => viewer.refresh() },
            'Refresh to current',
          ),
        )
      : null,
    deltaNode(projection?.delta),
    body,
    buildReceipt(viewer),
  );
}

function applyNode(doc, item) {
  if (typeof item === 'string' || typeof item === 'number') {
    return doc.createTextNode(String(item));
  }
  const element = doc.createElement(item.tag);
  for (const [key, value] of Object.entries(item.attrs || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === 'class') {
      element.setAttribute('class', String(value));
    } else if (key === 'value') {
      element.value = String(value);
      element.setAttribute('value', String(value));
    } else if (key === 'checked') {
      element.checked = Boolean(value);
      if (value) element.setAttribute('checked', '');
    } else if (key === 'hidden' || key === 'disabled') {
      element[key] = Boolean(value);
      if (value) element.setAttribute(key, '');
    } else if (key.startsWith('on') && typeof value === 'function') {
      element.addEventListener(key.slice(2), value);
    } else {
      element.setAttribute(key, value === true ? '' : String(value));
    }
  }
  for (const child of item.children || []) {
    element.appendChild(applyNode(doc, child));
  }
  return element;
}

export function mount(viewer, root, doc = globalThis.document) {
  if (!doc) throw new Error('mount needs a document');
  const render = () => {
    root.replaceChildren(applyNode(doc, viewer.tree()));
  };
  viewer.onRender = render;
  render();
  return render;
}

export function start({ read, root, location = globalThis.location, document = globalThis.document } = {}) {
  if (!root) throw new Error('start needs a root element');
  const viewer = createViewer({ read, location });
  mount(viewer, root, document);
  if (document && typeof document.querySelectorAll === 'function') {
    for (const link of document.querySelectorAll('[data-view]')) {
      if (link.getAttribute('data-view') === viewer.state.view) {
        link.setAttribute('aria-current', 'page');
      } else {
        link.removeAttribute('aria-current');
      }
    }
  }
  viewer.load();
  return viewer;
}

function syntheticCitation(revision, document, text, quote, quoteHash) {
  const start = scalarLength(text.slice(0, text.indexOf(quote)));
  const end = start + scalarLength(quote);
  return {
    at: { version: 1, corpus: 'synthetic', revision },
    document,
    record_hash: 'a'.repeat(64),
    start,
    end,
    quote_hash: quoteHash,
  };
}

// Deterministic synthetic responses for explicit local demos and tests.
export function syntheticReadPort() {
  const pin1 = { version: 1, corpus: 'synthetic', revision: 'rev-1' };
  const pin2 = { version: 1, corpus: 'synthetic', revision: 'rev-2' };
  const textA = '𝔘nïcode 😀 note café <b>bold</b> £10';
  const quoteA = 'note café <b>bold</b> £10';
  const citationA = syntheticCitation('rev-2', 'doc-a', textA, quoteA, 'b'.repeat(64));
  const textB = 'Second record note plain £20';
  const quoteB = 'note plain £20';
  const citationB = syntheticCitation('rev-2', 'doc-b', textB, quoteB, 'c'.repeat(64));
  const claims = [
    {
      id: 'claim:doc-a:record.note',
      fact: { subject: 'record', field: 'record.note', value: 'café <b>bold</b>' },
      citation: citationA,
      quote: quoteA,
      origin: 'https://example.test/<script>doc-a</script>',
      custody: 'Personal',
      text_hash: 'd'.repeat(64),
    },
    {
      id: 'claim:doc-b:record.note',
      fact: { subject: 'record', field: 'record.note', value: 'plain' },
      citation: citationB,
      quote: quoteB,
      origin: 'https://example.test/doc-b',
      custody: 'Personal',
      text_hash: 'e'.repeat(64),
    },
  ];
  const documents = [
    {
      id: 'document:doc-a',
      document: 'doc-a',
      origin: 'https://example.test/<script>doc-a</script>',
      custody: 'Personal',
      record_hash: 'a'.repeat(64),
      time: '2026-01-01',
      group: 'thread-1',
    },
    {
      id: 'document:doc-b',
      document: 'doc-b',
      origin: 'https://example.test/doc-b',
      custody: 'Personal',
      record_hash: '1'.repeat(64),
      time: '2026-01-02',
      group: 'thread-1',
    },
  ];
  const delta = {
    from: pin1,
    to: pin2,
    added: [],
    removed: [],
    changed: ['document:doc-a'],
  };
  return {
    async describe() {
      return {
        corpus: 'synthetic',
        scope: 'Synthetic <script>alert(1)</script> scope',
        revision: 'rev-2',
        current: pin2,
        dates: { from: '2026-01-01', to: '2026-01-02' },
        missing_media: ['Seoul meeting recording (not held)', 'speech model unavailable'],
        revisions: [{ revision: 'rev-1' }],
      };
    },
    async map() {
      return {
        at: pin2,
        since: pin1,
        documents,
        groups: [{ id: 'group:thread:thread-1', value: 'thread-1', documents: ['doc-a', 'doc-b'] }],
        missing: 0,
        delta,
      };
    },
    async explore() {
      return {
        at: pin2,
        since: pin1,
        total: 2,
        matched: 2,
        missing: 0,
        fields: [{ id: 'field:author', field: 'author', documents: 2 }],
        groups: [{ id: 'group:author:Ada', value: 'Ada', documents: 2 }],
        documents: documents.map(({ time, group, ...doc }) => doc),
        delta,
      };
    },
    async claims() {
      return { at: pin2, since: pin1, claims, delta };
    },
    async reopen(citation) {
      const claim = claims.find((item) => item.citation.document === citation.document);
      if (!claim) throw new Error('no such receipt');
      return {
        quote: claim.quote,
        text: claim.citation.document === 'doc-a' ? textA : textB,
        origin: claim.origin,
        custody: claim.custody,
        text_hash: claim.text_hash,
        facts: [claim.fact],
        single_valued: [],
      };
    },
    async openDocument(doc) {
      if (doc.document === 'doc-a') {
        return {
          text: textA,
          quote: 'café <b>bold</b>',
          start: citationA.start + scalarLength('note '),
          end: citationA.start + scalarLength('note café <b>bold</b>'),
          origin: doc.origin,
          custody: doc.custody,
          record_hash: doc.record_hash,
          time: doc.time,
          group: doc.group,
        };
      }
      return {
        text: textB,
        quote: 'plain',
        start: scalarLength('Second record note '),
        end: scalarLength('Second record note plain'),
        origin: doc.origin,
        custody: doc.custody,
        record_hash: doc.record_hash,
        time: doc.time,
        group: doc.group,
      };
    },
  };
}
