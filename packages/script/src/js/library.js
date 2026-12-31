const loaded = new Map();
const library = (name) => {
  if (!loaded.has(name)) {
    isLoading = true;
    try {
      loaded.set(name, native.load(name));
    } finally {
      isLoading = false;
    }
  }
  return loaded.get(name);
};
const chai = () => {
  if (loaded.has('chai')) return loaded.get('chai');
  const made = library('chai');
  made.config.truncateThreshold = 0;
  const equal = made.util.eql;
  const at = (value, path) =>
    String(path)
      .replace(/\[(\w+)\]/g, '.$1')
      .replace(/^\./, '')
      .split('.')
      .reduce(
        (found, name) => (found && !isMissing(found.value) && hasOwn(Object(found.value), name)
          ? { value: found.value[name] }
          : undefined),
        { value },
      );
  const helpers = {
    forOwn: (value, action) => entries(value).forEach(([name, item]) => action(item, name)),
    get: (value, path) => at(value, path)?.value,
    has: (value, path) => at(value, path) !== undefined,
    isEqual: equal,
    isNumber: (value) => typeof value === 'number',
    isPlainObject: isPlain,
    isString,
  };
  const kinds = {
    Request: { isRequest: (value) => value instanceof PmRequest },
    Response: { isResponse: (value) => value instanceof PmResponse },
  };
  const Schema = function (options) {
    return new (library('ajv'))(options);
  };
  made.use(library('chai-postman')(kinds, helpers, Schema));
  return made;
};
const cryptoJs = () => {
  if (loaded.has('crypto-js')) return loaded.get('crypto-js');
  const made = library('crypto-js');
  made.lib.WordArray.random = (count) => made.lib.WordArray.create(native.random(count));
  return made;
};
const LIBRARIES = {
  ajv: () => library('ajv'),
  atob: () => atob,
  btoa: () => btoa,
  chai,
  'crypto-js': cryptoJs,
  lodash: () => library('lodash'),
  moment: () => library('moment'),
};
const requireLibrary = (name) =>
  hasOwn(LIBRARIES, String(name)) ? LIBRARIES[name]() : unsupported(`require('${name}')`);
