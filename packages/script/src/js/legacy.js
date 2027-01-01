const legacyTests = {};
defineProperty(String.prototype, 'has', {
  value: function has(wanted) {
    return wanted instanceof RegExp ? wanted.test(this) : String(this).includes(wanted);
  },
  writable: true,
  configurable: true,
});
const kindsOf = (value) => ((value === false || value) && isFunction(value.toString) ? value.toString() : value);
const mirror = (scope, copy) => ({
  set: (name, value) => {
    const kept = kindsOf(value);
    copy()[name] = kept;
    scope.set(name, kept);
  },
  get: (name) => scope.get(name),
  unset: (name) => {
    delete copy()[name];
    scope.unset(name);
  },
  clear: () => {
    for (const name of keys(copy())) delete copy()[name];
    scope.clear();
  },
});
const copies = {};
lazy(copies, 'environment', () => Object.fromEntries(readAll(facts.environment)));
lazy(copies, 'globals', () => Object.fromEntries(readAll(facts.global)));
const oldEnvironment = mirror(environment, () => copies.environment);
const oldGlobals = mirror(globals, () => copies.globals);

const postman = {
  setEnvironmentVariable: oldEnvironment.set,
  getEnvironmentVariable: oldEnvironment.get,
  clearEnvironmentVariable: oldEnvironment.unset,
  clearEnvironmentVariables: oldEnvironment.clear,
  setGlobalVariable: oldGlobals.set,
  getGlobalVariable: oldGlobals.get,
  clearGlobalVariable: oldGlobals.unset,
  clearGlobalVariables: oldGlobals.clear,
  setNextRequest,
  ...(isBefore
    ? {}
    : {
        getResponseHeader: (name) => response?.headers.get(name),
        getResponseCookie: (name) => pm.cookies.one(String(name)),
      }),
};
const oldRequest = () => {
  const request = requestFrom(facts.request);
  const { body } = request;
  const rows = body && ['urlencoded', 'formdata'].includes(body.mode) ? body[body.mode] : undefined;
  return {
    id: info.requestId,
    name: info.requestName,
    headers: request.headers.toObject(true, false, true, true),
    method: request.method,
    url: request.url.toString(),
    data: rows ? rows.toObject(true, true) : body?.mode === 'raw' && body.raw ? body.raw : {},
  };
};
const failOldTests = () => {
  for (const [title, value] of entries(legacyTests)) {
    const name = text(title);
    if (value) passed(tests, name);
    else native.test(tests, name, VERDICTS.failed, `AssertionError: expected ${text(value)} to be truthy`, '');
    tests += 1;
  }
};
