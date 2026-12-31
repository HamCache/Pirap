const indexOutside = (value, marks, from = 0) => {
  for (let at = from; at < value.length; at += 1) {
    if (value.startsWith('{{', at)) {
      const end = value.indexOf('}}', at + 2);
      if (end >= 0) {
        at = end + 1;
        continue;
      }
    }
    if (marks.includes(value[at])) return at;
  }
  return -1;
};
const splitOutside = (value, mark) => {
  const parts = [];
  let from = 0;
  for (let at = indexOutside(value, mark); at >= 0; at = indexOutside(value, mark, from)) {
    parts.push(value.slice(from, at));
    from = at + 1;
  }
  parts.push(value.slice(from));
  return parts;
};
const variableOf = (segment) => {
  if (!isString(segment) || !segment.startsWith(':')) return null;
  const end = segment.indexOf('.');
  return segment.slice(1, end < 0 ? undefined : end) || null;
};

const readUrl = (typed) => {
  const out = { query: [] };
  let rest = typed.trim();
  const hash = indexOutside(rest, '#');
  if (hash >= 0) {
    out.hash = rest.slice(hash + 1);
    rest = rest.slice(0, hash);
  }
  const query = indexOutside(rest, '?');
  if (query >= 0) {
    out.query = QueryParam.parse(rest.slice(query + 1));
    rest = rest.slice(0, query);
  }
  const protocol = /^([a-z][a-z0-9+.-]*):\/\//i.exec(rest);
  if (protocol) {
    out.protocol = protocol[1];
    rest = rest.slice(protocol[0].length);
  }
  const slash = indexOutside(rest, '/');
  if (slash >= 0) {
    out.path = splitOutside(rest.slice(slash + 1), '/');
    rest = rest.slice(0, slash);
  }
  const login = splitOutside(rest, '@');
  if (login.length > 1) {
    rest = login.pop();
    const [user, ...password] = splitOutside(login.join('@'), ':');
    out.auth = password.length ? { user, password: password.join(':') } : { user };
  }
  const port = rest.startsWith('[') ? rest.indexOf(':', rest.indexOf(']')) : indexOutside(rest, ':');
  if (port >= 0) {
    out.port = rest.slice(port + 1);
    rest = rest.slice(0, port);
  }
  if (rest) out.host = rest.startsWith('[') ? [rest] : splitOutside(rest, '.');
  return out;
};

const origins = new WeakMap();
const TYPED = 'url';

class Url {
  constructor(from) {
    this.update(from);
  }

  update(from) {
    const given = isString(from) ? readUrl(from) : isObject(from) ? { ...from } : {};
    if (isObject(from) && !isString(from) && isString(from.raw) && !from.host) Object.assign(given, readUrl(from.raw));
    const { path, host, query } = given;
    this.protocol = given.protocol;
    this.auth = given.auth;
    this.host = isString(host) ? splitOutside(host, '.') : host;
    this.port = isMissing(given.port) ? undefined : String(given.port);
    this.path = isString(path) ? (path ? splitOutside(path.replace(/^\//, ''), '/') : undefined) : path;
    this.hash = given.hash;
    this.query = new List(QueryParam, query ?? []);
    for (const item of this.query.members) origins.set(item, TYPED);
    const named = (this.path ?? []).map(variableOf).filter((name) => name !== null);
    const variables = given.variables ?? given.variable ?? [...new Set(named)].map((key) => ({ key, value: '' }));
    this.variables = new List(PathVariable, variables);
  }

  getHost() {
    return isArray(this.host) ? this.host.join('.') : isMissing(this.host) ? '' : String(this.host);
  }

  getPath(keepsVariables) {
    const segments = isArray(this.path) ? this.path : isMissing(this.path) ? [] : splitOutside(String(this.path), '/');
    if (keepsVariables) return `/${segments.join('/')}`;
    const filled = segments.map((segment) => {
      const name = variableOf(segment);
      const value = name === null ? undefined : this.variables.get(name);
      return isString(value) && value ? value + segment.slice(name.length + 1) : segment;
    });
    return `/${filled.join('/')}`;
  }

  getQueryString() {
    return this.query.toString();
  }

  getPathWithQuery() {
    const query = this.getQueryString();
    return query ? `${this.getPath()}?${query}` : this.getPath();
  }

  getRemote(addsPort) {
    const port = this.port || (addsPort ? (this.protocol === 'https' ? '443' : '80') : '');
    return port ? `${this.getHost()}:${port}` : this.getHost();
  }

  addQueryParams(items) {
    this.query.populate(items);
  }

  removeQueryParams(names) {
    const given = (isArray(names) ? names : [names]).map((name) => (isObject(name) ? name.key : name));
    this.query.remove((item) => given.includes(item.key));
  }

  write(keepsVariables, items, addsProtocol) {
    const protocol = this.protocol || (addsProtocol ? 'http' : '');
    let out = protocol ? (protocol.endsWith('://') ? protocol : `${protocol}://`) : '';
    if (isObject(this.auth) && (isString(this.auth.user) || isString(this.auth.password))) {
      out += `${this.auth.user ?? ''}${isString(this.auth.password) ? `:${this.auth.password}` : ''}@`;
    }
    out += this.getHost();
    if (this.port) out += `:${this.port}`;
    if (this.path) out += this.getPath(keepsVariables);
    if (items.some((item) => !item.disabled)) out += `?${QueryParam.join(items)}`;
    if (isString(this.hash)) out += `#${this.hash}`;
    return out;
  }

  toString(addsProtocol) {
    return this.write(false, this.query.members, addsProtocol);
  }

  toJSON() {
    const { protocol, auth, host, port, path, hash } = this;
    const query = this.query.toJSON();
    const variable = this.variables.toJSON();
    return parse(stringify({
      protocol, auth, host, port, path, hash, query, ...(variable.length ? { variable } : {}),
    }));
  }
}
