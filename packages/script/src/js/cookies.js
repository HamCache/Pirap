class Cookie extends Item {
  static ignoresCase = true;

  static parseSet(line) {
    const [pair, ...attributes] = line.split(';').map(trimmed);
    const at = pair.indexOf('=');
    const cookie = { name: pair.slice(0, Math.max(at, 0)), value: pair.slice(at + 1) };
    for (const attribute of attributes) {
      const [name, ...value] = attribute.split('=');
      switch (name.toLowerCase()) {
        case 'domain': cookie.domain = value.join('='); break;
        case 'path': cookie.path = value.join('='); break;
        case 'expires': cookie.expires = value.join('='); break;
        case 'max-age': cookie.maxAge = Number(value.join('=')); break;
        case 'secure': cookie.secure = true; break;
        case 'httponly': cookie.httpOnly = true; break;
        default: break;
      }
    }
    return cookie;
  }

  constructor(from) {
    super({});
    delete this.key;
    defineProperty(this, 'key', { get: () => this.name, enumerable: false });
    Object.assign(this, isString(from) ? Cookie.parseSet(from) : from);
  }

  update(from) {
    if (isObject(from)) for (const [name, value] of entries(from)) if (name !== 'key') this[name] = value;
  }

  valueOf() {
    try {
      return decodeURIComponent(this.value);
    } catch {
      return this.value;
    }
  }

  toString() {
    return `${this.name}=${this.value}`;
  }

  toJSON() {
    return { ...this };
  }
}

const cookiesFor = (url) =>
  (native.cookies(url) ?? '')
    .split(';')
    .map(trimmed)
    .filter(Boolean)
    .map((pair) => Cookie.parseSet(pair));
const lineOf = (cookie) => {
  const name = cookie.name ?? cookie.key;
  const parts = [`${name}=${cookie.value ?? ''}`];
  if (cookie.domain) parts.push(`Domain=${cookie.domain}`);
  if (cookie.path) parts.push(`Path=${cookie.path}`);
  if (cookie.expires && cookie.expires !== 'Infinity') {
    parts.push(`Expires=${new Date(cookie.expires).toUTCString()}`);
  }
  if (Number.isFinite(cookie.maxAge)) parts.push(`Max-Age=${cookie.maxAge}`);
  if (cookie.secure) parts.push('Secure');
  if (cookie.httpOnly) parts.push('HttpOnly');
  return parts.join('; ');
};
const dropCookie = (url, name) => {
  const { hostname = '', pathname = '/' } = native.url(url) ?? {};
  const segments = pathname.split('/').filter(Boolean);
  const labels = /^[\d.]+$|^\[/.test(hostname) ? [] : hostname.split('.');
  const paths = ['/'];
  for (let at = 1; at <= segments.length; at += 1) {
    const path = `/${segments.slice(0, at).join('/')}`;
    paths.push(path, `${path}/`);
  }
  const domains = [undefined, ...labels.map((_, at) => labels.slice(at).join('.'))];
  for (const path of paths) {
    for (const domain of domains) native.takeCookie(url, lineOf({ name, path, domain, maxAge: 0 }));
  }
};

class PmCookieJar {
  #act(name, url, callback, work) {
    const typed = url instanceof Url ? url.toString(true) : url;
    if (!isString(typed) || !typed) throw new TypeError(`CookieJar.${name}() requires a valid url`);
    const target = /^[a-z][a-z0-9+.-]*:\/\//i.test(typed) ? typed : `http://${typed}`;
    const done = new Promise((resolve) => resolve(work(target)));
    if (!isFunction(callback)) return done;
    done.then((value) => callback(null, value), (error) => callback(error)).catch(report);
    return undefined;
  }

  get(url, name, callback) {
    if (!isString(name)) throw new TypeError('CookieJar.get() requires cookie name to be a string');
    return this.#act('get', url, callback, (target) => {
      const cookie = cookiesFor(target).find((each) => each.name === name);
      return cookie ? new Cookie(cookie).valueOf() : null;
    });
  }

  getAll(url, options, callback) {
    const done = isFunction(options) ? options : callback;
    return this.#act('getAll', url, done, (target) => new List(Cookie, cookiesFor(target)));
  }

  set(url, name, value, callback) {
    const done = isFunction(value) ? value : callback;
    const content = isFunction(value) ? undefined : value;
    if (!isString(name) && !isObject(name)) throw new TypeError('CookieJar.set() requires a valid set cookie arguments');
    const line = isObject(name) ? lineOf(name) : isMissing(content) ? name : lineOf({ name, value: content });
    return this.#act('set', url, done, (target) => {
      native.takeCookie(target, text(line));
      return new Cookie(line);
    });
  }

  unset(url, name, callback) {
    if (!isString(name)) throw new TypeError('CookieJar.unset() requires cookie name to be a string');
    return this.#act('unset', url, callback, (target) => dropCookie(target, name));
  }

  clear(url, callback) {
    return this.#act('clear', url, callback, (target) => {
      for (const cookie of cookiesFor(target)) dropCookie(target, cookie.name);
    });
  }
}
