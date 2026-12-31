const show = (root) => {
  const path = new Set();
  let left = native.mostPrinted;
  const write = (piece) => {
    left -= piece.length;
    return piece;
  };
  const named = (kind, name) => write(name ? `[${kind}: ${name}]` : `[${kind}]`);
  const list = (open, items, close) => {
    let out = write(open);
    let isFirst = true;
    for (const item of items) {
      if (left <= 0) {
        out += '…';
        break;
      }
      if (!isFirst) out += write(',');
      isFirst = false;
      out += item();
    }
    return out + close;
  };
  const inside = (value, make) => {
    if (path.has(value)) return write('[Circular]');
    if (path.size >= 100) return write('[…]');
    path.add(value);
    try {
      return make();
    } finally {
      path.delete(value);
    }
  };
  const one = (value) => {
    switch (typeof value) {
      case 'string':
        return write(stringify(value));
      case 'bigint':
        return write(`${value}n`);
      case 'symbol':
        return write(value.toString());
      case 'function':
        return named('Function', isString(value.name) ? value.name : '');
      case 'object':
        break;
      default:
        return write(String(value));
    }
    if (value === null) return write('null');
    try {
      return inside(value, () => object(value));
    } catch (error) {
      if (error instanceof RangeError) throw error;
      return write('[an object that cannot be read]');
    }
  };
  const object = (value) => {
    if (value instanceof Error) return write(`[${describe(value)}]`);
    if (value instanceof RegExp) return write(RegExp.prototype.toString.call(value));
    if (value instanceof Date) {
      return write(Number.isNaN(value.getTime()) ? 'Invalid Date' : stringify(value.toISOString()));
    }
    if (value instanceof Promise) return write('[Promise]');
    if (value instanceof WeakMap) return write('[WeakMap]');
    if (value instanceof WeakSet) return write('[WeakSet]');
    if (value instanceof ArrayBuffer) return write(`[ArrayBuffer: ${value.byteLength} bytes]`);
    if (value instanceof Map) {
      return list('Map{', [...value].map(([key, item]) => () => `${one(key)}:${one(item)}`), '}');
    }
    if (value instanceof Set) return list('Set[', [...value].map((item) => () => one(item)), ']');
    if (isFunction(value.toJSON)) {
      const json = value.toJSON();
      return isObject(json) && json !== value ? inside(json, () => fields(json)) : one(json);
    }
    return fields(value);
  };
  const items = function* (value) {
    for (let at = 0; at < value.length; at += 1) yield () => one(value[at]);
  };
  const fields = (value) => {
    if (isArray(value) || ArrayBuffer.isView(value)) return list('[', items(value), ']');
    return list('{', keys(value).map((key) => () => write(`${stringify(key)}:`) + one(value[key])), '}');
  };
  return one(root).toWellFormed();
};
