const add = (items) => {
  for (const [name, value] of entries(items)) {
    defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: false });
  }
};
const addLazy = (items) => {
  for (const [name, make] of entries(items)) lazy(globalThis, name, make, false);
};
const setTimer = addTimer('setTimeout', false);
add({
  pm,
  postman,
  console,
  crypto,
  require: requireLibrary,
  tests: legacyTests,
  data: {},
  iteration: info.iteration,
  Intl: makeIntl(),
  setTimeout: setTimer,
  setInterval: addTimer('setInterval', true),
  setImmediate: (action, ...inputs) => setTimer(action, 0, ...inputs),
  clearTimeout: dropTimer,
  clearInterval: dropTimer,
  clearImmediate: dropTimer,
  TextEncoder,
  TextDecoder,
  URL: WebUrl,
  URLSearchParams,
});
addLazy({
  _: () => library('lodash3'),
  CryptoJS: cryptoJs,
  moment: () => library('moment'),
  environment: () => copies.environment,
  globals: () => copies.globals,
  request: oldRequest,
});
if (response) {
  add({
    responseHeaders: Object.fromEntries(response.headers.map(({ key, value }) => [key, value])),
    responseTime: response.responseTime,
  });
  addLazy({ responseCode: () => response.details() });
  addLazy({ responseBody: () => response.text(), responseCookies: () => pm.cookies });
}
forbid(globalThis, '', ['Backbone', 'cheerio', 'tv4', 'xml2Json']);

let isWaiting = true;
return {
  start: (main) => {
    main().then(() => {
      isWaiting = false;
    }, (error) => {
      isWaiting = false;
      report(error);
    });
  },
  isWhole,
  runTimer,
  untilTimer,
  settle,
  fail: report,
  finish: () => {
    if (isWaiting) native.fail('Error: the script still waits for a promise that nothing will settle', '');
    failUnfinished();
    failOldTests();
    const now = partsOf(request);
    return stringify(Object.fromEntries(entries(now).filter(([name, part]) => stringify(part) !== stringify(initial[name]))));
  },
};
