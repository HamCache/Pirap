class Item {
  constructor(from) {
    this.key = '';
    this.value = '';
    this.update(from);
  }

  update(from) {
    const given = isString(from) ? this.constructor.parseOne(from) : from;
    if (!isObject(given)) return;
    if ('key' in given) this.key = given.key;
    if ('value' in given) this.value = given.value;
    if ('disabled' in given) this.disabled = given.disabled;
    if ('description' in given) this.description = given.description;
  }

  valueOf() {
    return this.value;
  }

  toJSON() {
    const { disabled, ...rest } = this;
    return disabled ? { ...rest, disabled } : rest;
  }
}

const trimmed = (value) => String(value).trim();

class Header extends Item {
  static ignoresCase = true;

  static parseOne(line) {
    const at = line.indexOf(':');
    return at < 0
      ? { key: trimmed(line), value: '' }
      : { key: trimmed(line.slice(0, at)), value: trimmed(line.slice(at + 1)) };
  }

  static parse(lines) {
    return lines
      .split(/\r?\n/)
      .filter((line) => line.includes(':'))
      .map(Header.parseOne);
  }

  static join(items) {
    return items
      .filter((item) => !item.disabled)
      .map((item) => `${item.key}: ${item.value}\r\n`)
      .join('');
  }

  toString() {
    return `${this.key}: ${this.value}`;
  }
}

const REFERENCE = /\{\{[^{}]*\}\}/g;
const outsideReferences = (value, change) => {
  let out = '';
  let from = 0;
  for (const found of value.matchAll(REFERENCE)) {
    out += change(value.slice(from, found.index)) + found[0];
    from = found.index + found[0].length;
  }
  return out + change(value.slice(from));
};
const escapeKey = (part) => part.replaceAll('&', '%26').replaceAll('#', '%23').replaceAll('=', '%3D');
const escapeAdded = (part) => part.replaceAll('+', '%2B').replaceAll(' ', '%20');
const escapeValue = (part) => part.replaceAll('&', '%26').replaceAll('#', '%23');

class QueryParam extends Item {
  static parseOne(pair) {
    const at = indexOutside(pair, '=');
    return at < 0 ? { key: pair, value: null } : { key: pair.slice(0, at), value: pair.slice(at + 1) };
  }

  static parse(query) {
    return query === '' ? [] : splitOutside(query, '&').map(QueryParam.parseOne);
  }

  static join(items) {
    return items
      .filter((item) => !item.disabled)
      .map(String)
      .join('&');
  }

  valueOf() {
    return isString(this.value) ? this.value : isMissing(this.value) ? '' : this.value;
  }

  toString() {
    const key = isMissing(this.key) ? '' : outsideReferences(String(this.key), escapeKey);
    return isMissing(this.value) ? key : `${key}=${outsideReferences(String(this.value), escapeValue)}`;
  }
}

class PathVariable extends Item {
  static parseOne(name) {
    return { key: name, value: '' };
  }
}

class FormParam extends Item {
  static parseOne = QueryParam.parseOne;

  static parse = QueryParam.parse;

  update(from) {
    super.update(from);
    if (!isObject(from)) return;
    if ('type' in from) this.type = from.type;
    if ('src' in from) this.src = from.src;
    if ('contentType' in from) this.contentType = from.contentType;
  }
}

class List {
  #type;

  constructor(type, items) {
    this.#type = type;
    defineProperty(this, 'members', { value: [], enumerable: false });
    if (!isMissing(items)) this.populate(items);
  }

  #same(a, b) {
    return this.#type.ignoresCase ? String(a).toLowerCase() === String(b).toLowerCase() : a === b;
  }

  #matcher(rule) {
    if (isFunction(rule)) return rule;
    if (isString(rule)) return (item) => this.#same(item.key, rule);
    if (rule instanceof this.#type) return (item) => item === rule;
    if (isObject(rule)) return (item) => entries(rule).every(([name, value]) => item[name] === value);
    return () => false;
  }

  #make(item, value) {
    if (item instanceof this.#type) return item;
    return new this.#type(isString(item) && value !== undefined ? { key: item, value } : item);
  }

  all() {
    return [...this.members];
  }

  count() {
    return this.members.length;
  }

  idx(at) {
    return this.members[at];
  }

  one(key) {
    return this.members.findLast((item) => this.#same(item.key, key));
  }

  get(key) {
    return this.one(key)?.valueOf();
  }

  has(item, value) {
    const found = this.members.filter(isString(item) ? (each) => this.#same(each.key, item) : (each) => each === item);
    return arguments.length < 2 ? found.length > 0 : found.some((each) => each.valueOf() === value);
  }

  indexOf(item) {
    return this.members.indexOf(isString(item) ? this.one(item) : item);
  }

  add(item, value) {
    if (isMissing(item) || Number.isNaN(item)) return;
    this.members.push(this.#make(item, value));
  }

  append(item) {
    this.add(item);
  }

  prepend(item) {
    if (!isMissing(item)) this.members.unshift(this.#make(item));
  }

  insert(item, before) {
    if (isMissing(item)) return;
    const at = isMissing(before) ? -1 : this.indexOf(before);
    this.members.splice(at < 0 ? this.members.length : at, 0, this.#make(item));
  }

  insertAfter(item, after) {
    if (isMissing(item)) return;
    const at = this.indexOf(after);
    this.members.splice(at < 0 ? this.members.length : at + 1, 0, this.#make(item));
  }

  upsert(item) {
    if (isMissing(item) || Number.isNaN(item)) return null;
    const made = this.#make(item);
    const existing = this.one(made.key);
    if (existing) {
      existing.update(item);
      return false;
    }
    this.members.push(made);
    return true;
  }

  remove(rule, context) {
    const matches = this.#matcher(rule);
    const kept = this.members.filter((item) => !matches.call(context ?? this, item));
    this.members.splice(0, this.members.length, ...kept);
  }

  clear() {
    this.members.length = 0;
  }

  populate(items) {
    let given = items;
    if (isString(given)) given = this.#type.parse ? this.#type.parse(given) : [given];
    if (given instanceof List) given = given.all();
    if (isPlain(given) && !('key' in given)) given = entries(given).map(([key, value]) => ({ key, value }));
    for (const item of isArray(given) ? given : [given]) this.add(item);
  }

  repopulate(items) {
    this.clear();
    this.populate(items);
  }

  assimilate(items, prune) {
    const given = items instanceof List ? items.all() : items;
    if (!isArray(given)) return;
    for (const item of given) this.upsert(item);
    if (prune) this.remove((item) => !given.some((each) => this.#same(each.key, item.key)));
  }

  each(action, context) {
    for (const item of this.all()) if (action.call(context ?? this, item) === false) break;
  }

  forEach(action, context) {
    this.all().forEach(action, context);
  }

  map(change, context) {
    return this.all().map(change, context);
  }

  filter(rule, context) {
    return this.all().filter(this.#matcher(rule), context);
  }

  find(rule, context) {
    return this.all().find(this.#matcher(rule), context);
  }

  reduce(combine, start, context) {
    return this.all().reduce(context ? combine.bind(context) : combine, start);
  }

  toObject(excludesDisabled, isCaseSensitive, keepsAll, dropsEmpty) {
    const lowers = this.#type.ignoresCase && !isCaseSensitive;
    const out = {};
    for (const item of this.members) {
      if ((excludesDisabled && item.disabled) || (dropsEmpty && !item.key)) continue;
      const name = lowers ? String(item.key).toLowerCase() : item.key;
      const value = item.valueOf();
      if (hasOwn(out, name)) {
        out[name] = isArray(out[name]) ? [...out[name], value] : [out[name], value];
      } else {
        defineProperty(out, name, { value, writable: true, configurable: true, enumerable: true });
      }
    }
    return out;
  }

  toString() {
    return this.#type.join ? this.#type.join(this.members) : this.members.map(String).join(', ');
  }

  toJSON() {
    return this.members.map((item) => item.toJSON());
  }

  *[Symbol.iterator]() {
    yield* this.members;
  }
}
