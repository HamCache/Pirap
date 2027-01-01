const { info, isBefore } = facts;
const environment = new Scope(facts.environment, LEVELS.environment, info.environmentName);
const collectionVariables = new Scope(facts.collection, LEVELS.collection);
const globals = new Scope(facts.global, LEVELS.global);
const written = { environment, collection: collectionVariables, global: globals };
const layers = facts.layers.map((layer) => written[layer.level] ?? new Scope(layer.values));
if (!layers.includes(environment)) layers.unshift(environment);
if (!layers.includes(globals)) layers.push(globals);
if (!layers.includes(collectionVariables)) layers.splice(layers.indexOf(globals), 0, collectionVariables);
const variables = new LayeredScope(facts.run, layers);
const iterationData = new Scope({});
const request = requestFrom(facts.request);
const response = facts.response ? new PmResponse(facts.response, answer) : undefined;
const initial = partsOf(request);

const pm = {};
const fixed = (owner, items) => {
  for (const [name, value] of entries(items)) defineProperty(owner, name, { value, enumerable: true });
  return owner;
};
const setNextRequest = (next) => {
  if (next !== undefined) native.next(next === null ? undefined : text(next));
};
const addressOf = ({ url: typed }) => {
  const url = variables.replaceIn(typed.toString());
  return /^[a-z][a-z0-9+.-]*:\/\//i.test(url) ? url : `http://${url}`;
};
const location = fixed([...info.location], { current: info.scriptName });
const execution = fixed({}, {
  location,
  setNextRequest,
  skipRequest: isBefore
    ? () => native.skip()
    : () => {
        throw new TypeError('pm.execution.skipRequest is not a function');
      },
});
forbid(execution, 'pm.execution.', ['runRequest']);
fixed(pm, {
  info: fixed({}, {
    eventName: isBefore ? 'prerequest' : 'test',
    iteration: info.iteration,
    iterationCount: info.iterations,
    requestName: info.requestName,
    requestId: info.requestId,
  }),
  environment,
  collectionVariables,
  globals,
  variables,
  iterationData,
  request,
  ...(response ? { response } : {}),
  execution,
  setNextRequest,
  vault: fixed({}, vault),
  visualizer: fixed({}, visualizer),
  require: requirePackage,
  sendRequest: sendRequest(pm),
  test: makeTest(pm),
});
lazy(pm, 'expect', () => chai().expect);
lazy(pm, 'cookies', () => {
  const list = new List(Cookie, cookiesFor(addressOf(requestFrom(facts.request))));
  defineProperty(list, 'jar', { value: () => new PmCookieJar() });
  return list;
});
forbid(pm, 'pm.', ['message', 'mock', 'state', 'datasets', 'getData']);
