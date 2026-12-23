// HTTP read port for the local viewer. Every call goes to the named host
// routes over the same origin (or an explicit loopback base for tests). The
// root is explicit; there is no implicit filesystem or root fallback.
export function httpReadPort({ root, base = '', fetchImpl = globalThis.fetch } = {}) {
  if (typeof root !== 'string' || !root.trim()) {
    throw new Error('httpReadPort requires an explicit root');
  }
  if (typeof fetchImpl !== 'function') {
    throw new Error('httpReadPort requires fetch');
  }
  let pinnedAt = null;

  async function decode(response) {
    const text = await response.text();
    let body;
    try {
      body = text ? JSON.parse(text) : {};
    } catch {
      throw new Error(`ceek service returned malformed JSON (${response.status})`);
    }
    if (!response.ok || (body && body.error)) {
      const message =
        body && body.error && body.error.message
          ? body.error.message
          : `ceek service refused the request (${response.status})`;
      throw new Error(message);
    }
    return body;
  }

  async function send(url, options) {
    let response;
    try {
      response = await fetchImpl(url, options);
    } catch (error) {
      const detail = error && error.message ? error.message : String(error);
      throw new Error(`ceek service unavailable: ${detail}`);
    }
    return decode(response);
  }

  async function get(path, params) {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(params || {})) {
      if (value !== null && value !== undefined) query.set(key, String(value));
    }
    const suffix = query.toString() ? `?${query}` : '';
    return send(`${base}${path}${suffix}`, { method: 'GET' });
  }

  async function post(path, body) {
    return send(`${base}${path}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
  }

  return {
    async describe() {
      return get('/v1/corpus/describe', { root });
    },
    async map(options = {}) {
      const result = await post('/v1/corpus/map', {
        root,
        at: options.at ?? null,
        since: options.since ?? null,
        group_by: options.group_by ?? null,
        time_by: options.time_by ?? null,
      });
      pinnedAt = result.at ?? pinnedAt;
      return result;
    },
    async explore(options = {}) {
      const result = await post('/v1/corpus/explore', {
        root,
        at: options.at ?? null,
        since: options.since ?? null,
        fields: options.fields ?? {},
        contains: options.contains ?? null,
        by: options.by ?? null,
        limit: options.limit ?? 10,
      });
      pinnedAt = result.at ?? pinnedAt;
      return result;
    },
    async claims(options = {}) {
      const result = await post('/v1/corpus/claims', {
        root,
        at: options.at ?? null,
        since: options.since ?? null,
      });
      pinnedAt = result.at ?? pinnedAt;
      return result;
    },
    async reopen(citation) {
      const passage = await post('/v1/corpus/read', { root, citation });
      const document = await post('/v1/corpus/open-document', {
        root,
        at: citation.at,
        document: citation.document,
        record_hash: citation.record_hash,
      });
      return {
        ...passage,
        text: document.text,
        start: citation.start,
        end: citation.end,
        origin: passage.origin ?? document.origin,
        custody: passage.custody ?? document.custody,
      };
    },
    async openDocument(document) {
      const at = document?.at ?? pinnedAt;
      if (!at) {
        throw new Error('no pinned revision is loaded');
      }
      const receipt = await post('/v1/corpus/open-document', {
        root,
        at,
        document: document.document ?? document.id,
        record_hash: document.record_hash,
      });
      return {
        ...receipt,
        time: receipt.time ?? document.time ?? null,
        group: receipt.group ?? document.group ?? null,
      };
    },
  };
}
