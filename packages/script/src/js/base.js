Error.stackTraceLimit = 64;

const { parse, stringify } = JSON;
const { defineProperty, getOwnPropertyDescriptor, hasOwn, keys, entries } = Object;
const isArray = Array.isArray;
const isFunction = (value) => typeof value === 'function';
const isString = (value) => typeof value === 'string';
const isObject = (value) => value !== null && typeof value === 'object';
const isPlain = (value) => {
  if (!isObject(value)) return false;
  const parent = Object.getPrototypeOf(value);
  return parent === null || parent === Object.prototype;
};
const isMissing = (value) => value === null || value === undefined;
const text = (value) => String(value).toWellFormed();
const here = () => {
  const { stack } = new Error();
  return isString(stack) ? stack : '';
};
const stackOf = (error) => {
  try {
    return isObject(error) && isString(error.stack) ? error.stack : '';
  } catch {
    return '';
  }
};
const unsupported = (name) => native.unsupported(name, here());
let isLoading = false;
const lazy = (owner, name, make, enumerable = true) => {
  const keep = (value) => defineProperty(owner, name, { value, writable: true, configurable: true, enumerable });
  defineProperty(owner, name, {
    get: () => {
      if (isLoading) return undefined;
      keep(undefined);
      try {
        const value = make();
        keep(value);
        return value;
      } catch (error) {
        lazy(owner, name, make, enumerable);
        throw error;
      }
    },
    set: keep,
    configurable: true,
    enumerable,
  });
};
const forbid = (owner, prefix, names) => {
  for (const name of names) {
    defineProperty(owner, name, {
      get: () => (isLoading ? undefined : unsupported(`${prefix}${name}`)),
      set: () => unsupported(`${prefix}${name}`),
      configurable: true,
      enumerable: false,
    });
  }
};
const describe = (error) => {
  try {
    if (isObject(error) && ('message' in error || error instanceof Error)) {
      const name = isString(error.name) && error.name ? error.name : 'Error';
      return text(isMissing(error.message) || error.message === '' ? name : `${name}: ${error.message}`);
    }
    return isObject(error) ? show(error) : text(isString(error) ? error : show(error));
  } catch {
    return 'an error that cannot be read';
  }
};
const isMissingBuffer = (error) => describe(error) === 'ReferenceError: Buffer is not defined';
const report = (error) => {
  if (isMissingBuffer(error)) native.unsupported('Buffer', stackOf(error));
  native.fail(describe(error), stackOf(error));
};
const toBytes = (value) => {
  if (value instanceof Uint8Array) return value;
  if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  throw new TypeError('expected an ArrayBuffer or a view of one');
};

const { apply } = Reflect;
const sourceOf = Function.prototype.toString;
const isWhole = (main, source) => isFunction(main) && apply(sourceOf, main, []) === source;

for (const name of [
  'copyWithin', 'fill', 'flat', 'flatMap', 'includes', 'indexOf', 'join', 'lastIndexOf', 'reverse', 'shift', 'slice',
  'sort', 'splice', 'toReversed', 'toSorted', 'toSpliced', 'unshift', 'with',
]) {
  const original = Array.prototype[name];
  const checked = {
    [name](...inputs) {
      if (!isArray(this) && !isMissing(this) && this.length > 0xffffffff) throw new RangeError('Invalid array length');
      return apply(original, this, inputs);
    },
  }[name];
  defineProperty(checked, 'length', { value: original.length, configurable: true });
  defineProperty(Array.prototype, name, { value: checked, writable: true, configurable: true, enumerable: false });
}

const { normalize } = String.prototype;
const { exec } = RegExp.prototype;
defineProperty(String.prototype, 'normalize', {
  value: {
    normalize(form) {
      if (isMissing(this)) return apply(normalize, this, []);
      const typed = `${this}`;
      if (typed.length > 256 && apply(exec, /\p{M}{256}/u, [typed])) {
        throw new RangeError('too many marks on one letter');
      }
      return apply(normalize, typed, form === undefined ? [] : [form]);
    },
  }.normalize,
  writable: true,
  configurable: true,
  enumerable: false,
});
