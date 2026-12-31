const KINDS = { log: 0, debug: 0, info: 1, warn: 2, error: 3 };
const console = {};
for (const [name, kind] of entries(KINDS)) {
  console[name] = {
    [name](...inputs) {
      const words = inputs.map((input) => {
        if (isString(input)) return input;
        return input instanceof Error ? describe(input) : show(input);
      });
      native.print(kind, text(words.join(' ')), here());
    },
  }[name];
}
console.clear = () => {};

const crypto = {
  randomUUID: () => native.uuid(),
  getRandomValues: (array) => {
    if (!ArrayBuffer.isView(array) || array instanceof DataView) throw new TypeError('expected an array of whole numbers');
    if (array.byteLength > 65536) throw new RangeError('at most 65536 random bytes at once');
    toBytes(array).set(native.random(array.byteLength));
    return array;
  },
};
forbid(crypto, 'crypto.', ['subtle']);

class TextEncoder {
  get encoding() {
    return 'utf-8';
  }

  encode(value = '') {
    return native.encode(text(value));
  }
}

class TextDecoder {
  #label;
  #options;

  constructor(label = 'utf-8', options = {}) {
    this.#label = native.encoding(String(label));
    if (this.#label === undefined) throw new RangeError(`${label} is not a known encoding`);
    this.#options = { fatal: Boolean(options.fatal), ignoreBOM: Boolean(options.ignoreBOM) };
  }

  get encoding() {
    return this.#label.toLowerCase();
  }

  get fatal() {
    return this.#options.fatal;
  }

  get ignoreBOM() {
    return this.#options.ignoreBOM;
  }

  decode(value = new Uint8Array()) {
    const { fatal, ignoreBOM } = this.#options;
    const decoded = native.decode(toBytes(value), this.#label, fatal, ignoreBOM);
    if (decoded === undefined) throw new TypeError(`the bytes are not ${this.encoding}`);
    return decoded;
  }
}

class URLSearchParams {
  #pairs = [];
  #changed;

  constructor(from = '', changed = undefined) {
    this.#changed = changed;
    if (isObject(from)) {
      const pairs = isFunction(from[Symbol.iterator]) ? [...from] : entries(from);
      this.#pairs = pairs.map(([name, value]) => [text(name), text(value)]);
    } else {
      this.#pairs = parse(native.readForm(text(from).replace(/^\?/, '')));
    }
  }

  #write(pairs) {
    this.#pairs = pairs;
    this.#changed?.(this.toString());
  }

  get size() {
    return this.#pairs.length;
  }

  append(name, value) {
    this.#write([...this.#pairs, [text(name), text(value)]]);
  }

  delete(name, value) {
    const isGone = ([key, held]) => key === String(name) && (value === undefined || held === String(value));
    this.#write(this.#pairs.filter((pair) => !isGone(pair)));
  }

  get(name) {
    return this.#pairs.find(([key]) => key === String(name))?.[1] ?? null;
  }

  getAll(name) {
    return this.#pairs.filter(([key]) => key === String(name)).map(([, value]) => value);
  }

  has(name, value) {
    return this.#pairs.some(([key, held]) => key === String(name) && (value === undefined || held === String(value)));
  }

  set(name, value) {
    const at = this.#pairs.findIndex(([key]) => key === String(name));
    if (at < 0) return this.append(name, value);
    const pairs = this.#pairs.filter(([key], index) => key !== String(name) || index === at);
    pairs[at] = [text(name), text(value)];
    return this.#write(pairs);
  }

  sort() {
    this.#write([...this.#pairs].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
  }

  forEach(action, context) {
    for (const [name, value] of this.#pairs) action.call(context, value, name, this);
  }

  *entries() {
    yield* this.#pairs.map((pair) => [...pair]);
  }

  *keys() {
    for (const [name] of this.#pairs) yield name;
  }

  *values() {
    for (const [, value] of this.#pairs) yield value;
  }

  [Symbol.iterator]() {
    return this.entries();
  }

  toString() {
    return native.writeForm(stringify(this.#pairs));
  }
}

class WebUrl {
  #parts;
  #query;

  constructor(from, base) {
    this.#parts = native.url(text(from), base === undefined ? undefined : text(base));
    if (!this.#parts) throw new TypeError('Invalid URL');
  }

  static canParse(from, base) {
    return Boolean(native.url(text(from), base === undefined ? undefined : text(base)));
  }

  get searchParams() {
    this.#query ??= new URLSearchParams(this.#parts.search, (query) => {
      this.#parts = native.changeUrl(this.#parts.href, 'search', query) ?? this.#parts;
    });
    return this.#query;
  }

  static {
    for (const name of [
      'hash', 'host', 'hostname', 'href', 'origin', 'password', 'pathname', 'port', 'protocol', 'search', 'username',
    ]) {
      defineProperty(WebUrl.prototype, name, {
        get() {
          return this.#parts[name];
        },
        set: name === 'origin' ? undefined : function (value) {
          const changed = native.changeUrl(this.#parts.href, name, text(value));
          if (!changed && name === 'href') throw new TypeError('Invalid URL');
          if (!changed) return;
          this.#parts = changed;
          this.#query = undefined;
        },
        configurable: true,
        enumerable: true,
      });
    }
  }

  toString() {
    return this.#parts.href;
  }

  toJSON() {
    return this.#parts.href;
  }
}
defineProperty(WebUrl, 'name', { value: 'URL' });
