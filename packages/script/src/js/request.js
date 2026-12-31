const MODES = ['raw', 'urlencoded', 'formdata', 'graphql', 'file'];
const fromRow = (type) => (row) => {
  const item = new type(row);
  origins.set(item, row.at);
  return item;
};
const toRow = (item) => ({
  at: origins.get(item),
  key: isMissing(item.key) ? '' : text(item.key),
  value: isMissing(item.value) ? '' : text(item.value),
  disabled: Boolean(item.disabled),
});

class RequestBody {
  constructor(from) {
    this.update(from);
  }

  update(from) {
    const given = isString(from) ? { mode: 'raw', raw: from } : from;
    if (!isObject(given) || !given.mode) return;
    const mode = String(given.mode).toLowerCase();
    this.mode = MODES.includes(mode) ? mode : 'raw';
    this.raw = given.raw ?? (this.mode === 'raw' ? '' : undefined);
    this.urlencoded = given.urlencoded || this.mode === 'urlencoded'
      ? new List(QueryParam, given.urlencoded ?? [])
      : undefined;
    this.formdata = given.formdata || this.mode === 'formdata' ? new List(FormParam, given.formdata ?? []) : undefined;
    this.graphql = isString(given.graphql)
      ? { query: given.graphql }
      : given.graphql
        ? { ...given.graphql }
        : this.mode === 'graphql' ? {} : undefined;
    this.file = isString(given.file) ? { src: given.file } : given.file;
    this.options = isObject(given.options) ? given.options : undefined;
    this.disabled = given.disabled;
  }

  isEmpty() {
    const content = this[this.mode];
    if (!content) return true;
    if (this.mode === 'file') return !(content.src || content.content);
    if (isString(content)) return content.length === 0;
    return content instanceof List ? content.count() === 0 : keys(content).length === 0;
  }

  toString() {
    if (this.mode === 'raw') return isMissing(this.raw) ? '' : String(this.raw);
    return this.mode === 'urlencoded' ? String(this.urlencoded) : '';
  }

  toJSON() {
    const { mode, options, disabled } = this;
    const content = this[mode];
    return parse(stringify({ mode, [mode]: content, options, disabled }));
  }
}

const bodyOf = (request) => {
  const body = request.body;
  if (isMissing(body) || body.disabled || !body.mode) return { mode: 'none' };
  const typed = body instanceof RequestBody ? body : new RequestBody(body);
  switch (typed.mode) {
    case 'urlencoded':
      return { mode: 'urlencoded', rows: new List(QueryParam, typed.urlencoded).map(toRow) };
    case 'formdata':
      return {
        mode: 'formdata',
        rows: new List(FormParam, typed.formdata).map((item) => ({
          ...toRow(item),
          file: item.type === 'file' ? text(isMissing(item.src) ? '' : item.src) : undefined,
          contentType: isMissing(item.contentType) ? '' : text(item.contentType),
        })),
      };
    case 'graphql': {
      const { query, variables, operationName } = typed.graphql;
      return {
        mode: 'graphql',
        query: isMissing(query) ? '' : text(query),
        variables: isMissing(variables) ? '' : isObject(variables) ? stringify(variables) : text(variables),
        operationName: isMissing(operationName) ? '' : text(operationName),
      };
    }
    case 'file':
      return { mode: 'file', file: text(typed.file?.src ?? '') };
    default: {
      const { raw } = typed;
      return {
        mode: 'raw',
        raw: isMissing(raw) ? '' : isPlain(raw) || isArray(raw) ? stringify(raw) : text(raw),
        language: typed.options?.raw?.language,
      };
    }
  }
};

class PmRequest {
  #url;
  #headers;
  #body;

  constructor(from) {
    this.#url = new Url();
    this.#headers = new List(Header);
    this.method = 'GET';
    this.update(from);
  }

  get url() {
    return this.#url;
  }

  set url(value) {
    this.#url = value instanceof Url ? value : new Url(isObject(value) ? value : String(value ?? ''));
  }

  get headers() {
    return this.#headers;
  }

  set headers(value) {
    this.#headers = value instanceof List ? value : new List(Header, value);
  }

  get body() {
    return this.#body;
  }

  set body(value) {
    this.#body = isMissing(value) || value instanceof RequestBody ? value ?? undefined : new RequestBody(value);
  }

  update(from) {
    const given = isString(from) ? { url: from } : from;
    if (!isObject(given)) return;
    if ('url' in given) this.url = given.url;
    const headers = given.header ?? given.headers;
    if (!isMissing(headers)) this.headers = headers instanceof List ? headers.all() : headers;
    if ('method' in given) this.method = isMissing(given.method) ? 'GET' : String(given.method).toUpperCase();
    if ('body' in given) this.body = given.body;
  }

  addHeader(header) {
    this.headers.add(header);
  }

  removeHeader(header, options) {
    const name = isString(header) ? header : header?.key;
    if (!name) return;
    const same = options?.ignoreCase
      ? (key) => String(key).toLowerCase() === name.toLowerCase()
      : (key) => key === name;
    this.headers.remove((item) => same(item.key));
  }

  upsertHeader(header) {
    if (!header?.key) return;
    const existing = this.headers.find((item) => item.key === header.key);
    if (existing) existing.value = header.value;
    else this.headers.add(header);
  }

  getHeaders(options = {}) {
    return this.headers.toObject(options.enabled, !options.ignoreCase, options.multiValue, options.sanitizeKeys);
  }

  forEachHeader(action) {
    this.headers.all().forEach((header) => action(header, this));
  }

  addQueryParams(items) {
    this.url.addQueryParams(items);
  }

  removeQueryParams(names) {
    this.url.removeQueryParams(names);
  }

  size() {
    const declared = Number(this.headers.get('Content-Length'));
    const body = declared > 0 ? declared : native.encode(text(this.body ?? '')).byteLength;
    const line = `${this.method} ${this.url.getPathWithQuery()} HTTP/X.X\r\n\r\n`;
    const header = line.length + this.headers.toString().length;
    return { body, header, total: body + header, source: declared > 0 ? 'CONTENT-LENGTH' : 'COMPUTED' };
  }

  clone() {
    return new PmRequest(this.toJSON());
  }

  get to() {
    return chai().expect(this).to;
  }

  toJSON() {
    const header = this.headers.toJSON();
    return parse(stringify({ url: this.url, method: this.method, ...(header.length ? { header } : {}), body: this.body }));
  }
}
forbid(PmRequest.prototype, 'pm.request.', ['auth', 'authorizeUsing', 'certificate', 'proxy']);

const requestFrom = (given) => {
  const request = new PmRequest({ method: given.method, url: given.url });
  request.method = given.method;
  for (const row of given.params) request.url.query.add(fromRow(QueryParam)(row));
  for (const row of given.pathVariables) {
    request.url.variables.remove(row.key);
    request.url.variables.add(fromRow(PathVariable)(row));
  }
  request.headers = new List(Header, given.headers.map(fromRow(Header)));
  const { body } = given;
  if (body.mode !== 'none') {
    const { rows, ...rest } = body;
    request.body = rest;
    if (rows) request.body[body.mode] = new List(
      body.mode === 'formdata' ? FormParam : QueryParam,
      rows.map(fromRow(body.mode === 'formdata' ? FormParam : QueryParam)),
    );
  }
  return request;
};

const partsOf = (request) => {
  const { url } = request;
  const isTyped = (item) => origins.get(item) === TYPED;
  const items = url.query.all();
  const lastTyped = items.findLastIndex((item) => isTyped(item) && !item.disabled);
  const isInUrl = (item, at) => isTyped(item) || (at < lastTyped && !item.disabled);
  const rows = items.filter((item, at) => !isInUrl(item, at)).map(toRow);
  const disabled = items.filter((item) => isTyped(item) && item.disabled).map((item) => ({ ...toRow(item), at: undefined }));
  const written = items
    .filter(isInUrl)
    .map((item) => (isTyped(item) ? item : { disabled: false, toString: () => outsideReferences(String(item), escapeAdded) }));
  return {
    method: isMissing(request.method) ? 'GET' : text(request.method),
    url: text(url.write(true, written, false)),
    params: [...rows, ...disabled],
    pathVariables: url.variables
      .filter((item) => url.variables.one(item.key) === item && (origins.has(item) || item.value))
      .map(toRow),
    headers: request.headers.map(toRow),
    body: bodyOf(request),
  };
};
