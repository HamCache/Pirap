const LEVELS = { run: 0, environment: 1, collection: 2, global: 3 };
const CASTS = { string: String, number: Number, boolean: Boolean };
const MOST_ROUNDS = 19;
const VARIABLE = /\{\{([^{}]*?)\}\}/g;

const randomInt = (below) => Math.floor(Math.random() * below);
const dynamics = {
  $guid: native.uuid,
  $randomUUID: native.uuid,
  $timestamp: () => Math.floor(Date.now() / 1000),
  $isoTimestamp: () => new Date().toISOString(),
  $randomInt: () => randomInt(1001),
  $randomBoolean: () => randomInt(2) === 1,
  $randomAlphaNumeric: () => '0123456789abcdefghijklmnopqrstuvwxyz'[randomInt(36)],
};
const fillText = (template, find) => {
  let current = template;
  for (let round = 0; round < MOST_ROUNDS; round += 1) {
    let isChanged = false;
    current = current.replace(VARIABLE, (whole, name) => {
      let value = find(name);
      if (value === undefined && hasOwn(dynamics, name)) value = dynamics[name]();
      if (value === undefined && /^\$random[A-Z]/.test(name)) unsupported(whole);
      if (value === undefined) return whole;
      isChanged = true;
      return String(value);
    });
    if (!isChanged) break;
  }
  return current;
};
const fill = (template, find) => {
  if (isString(template)) return fillText(template, find);
  if (isArray(template)) return template.map((item) => fill(item, find));
  if (isPlain(template)) return Object.fromEntries(entries(template).map(([key, item]) => [key, fill(item, find)]));
  return template;
};
const kept = (value) => {
  if (isString(value) || typeof value === 'bigint') return [text(value), false];
  const json = text(stringify(value) ?? 'null');
  return json.startsWith('"') ? [parse(json), false] : [json, true];
};
const readKept = (fact) => {
  if (isString(fact)) return fact;
  try {
    return parse(fact.json);
  } catch {
    return fact.json;
  }
};
const readAll = (facts) => entries(facts).map(([name, fact]) => [name, readKept(fact)]);

class Scope {
  #values;
  #level;

  constructor(values, level, name) {
    this.#values = new Map(readAll(values));
    this.#level = level;
    if (name !== undefined) this.name = name;
  }

  #change(name, value) {
    if (this.#level === undefined) return;
    native.change(this.#level, text(name), ...kept(value));
  }

  #forget(name) {
    if (this.#level !== undefined) native.change(this.#level, text(name), undefined, false);
  }

  get(name) {
    return this.#values.get(String(name));
  }

  has(name) {
    return this.#values.has(String(name));
  }

  set(name, value, type) {
    if (isMissing(name)) return;
    const cast = hasOwn(CASTS, String(type)) ? CASTS[type](value) : value;
    this.#change(name, cast);
    this.#values.set(String(name), cast);
  }

  unset(name) {
    if (isMissing(name)) return;
    this.#forget(name);
    this.#values.delete(String(name));
  }

  clear() {
    for (const name of this.#values.keys()) this.#forget(name);
    this.#values.clear();
  }

  toObject() {
    return Object.fromEntries(this.#values);
  }

  replaceIn(template) {
    return fill(template, (name) => this.get(name));
  }

  toJSON() {
    return this.toObject();
  }
}

class LayeredScope extends Scope {
  #layers;

  constructor(values, layers) {
    super(values, LEVELS.run);
    this.#layers = layers;
  }

  #owner(name) {
    return super.has(name) ? undefined : this.#layers.find((layer) => layer.has(name));
  }

  get(name) {
    const owner = this.#owner(name);
    return owner ? owner.get(name) : super.get(name);
  }

  has(name) {
    return super.has(name) || this.#owner(name) !== undefined;
  }

  toObject() {
    return Object.assign({}, ...this.#layers.map((layer) => layer.toObject()).reverse(), super.toObject());
  }
}
