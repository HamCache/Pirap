const sends = new Map();
let lastSend = 0;

const signed = (request, given) => {
  const auth = given?.auth;
  if (!isObject(auth) || !auth.type || auth.type === 'noauth') return request;
  const from = auth[auth.type];
  const fields = isArray(from) ? Object.fromEntries(from.map(({ key, value }) => [key, value])) : { ...from };
  switch (auth.type) {
    case 'bearer':
      request.headers.upsert({ key: 'Authorization', value: `Bearer ${fields.token ?? ''}` });
      break;
    case 'basic': {
      const login = native.encode(text(`${fields.username ?? ''}:${fields.password ?? ''}`));
      const value = `Basic ${btoa(Array.from(login, (byte) => String.fromCharCode(byte)).join(''))}`;
      request.headers.upsert({ key: 'Authorization', value });
      break;
    }
    case 'apikey':
      if (fields.in === 'query') request.url.query.add({ key: fields.key, value: fields.value });
      else request.headers.upsert({ key: fields.key, value: fields.value });
      break;
    default:
      unsupported(`pm.sendRequest with auth ${auth.type}`);
  }
  return request;
};
const hasFile = ({ body }) =>
  body?.mode === 'file' || (body?.mode === 'formdata' && body.formdata.members.some((item) => item.type === 'file'));

const sendRequest = (pm) => (given, callback) => {
  const finish = isFunction(callback)
    ? (error, response, history) => callback.call(pm, error, response, history)
    : undefined;
  if (!given) {
    const error = new Error('sendrequest: nothing to request');
    if (!finish) return Promise.reject(error);
    finish(error);
    return pm;
  }
  const request = signed(given instanceof PmRequest ? given.clone() : new PmRequest(given), given instanceof PmRequest ? undefined : given);
  if (hasFile(request)) unsupported('pm.sendRequest with a file');
  void pm.cookies;
  const history = {};
  lazy(history, 'cookies', () => new List(Cookie, cookiesFor(addressOf(request))));
  const send = (settled) => {
    lastSend += 1;
    if (!native.send(lastSend, stringify(partsOf(request)))) throw new Error('too many requests wait for an answer');
    sends.set(lastSend, { settled, history });
  };
  if (finish) {
    send(finish);
    return pm;
  }
  return new Promise((resolve, reject) => {
    send((error, response) => (error ? reject(error) : resolve(response)));
  });
};
const settle = (id, problem, answer, held) => {
  const { settled, history } = sends.get(id);
  sends.delete(id);
  try {
    if (problem === undefined) settled(null, new PmResponse(parse(answer), held), history);
    else settled(new Error(problem));
  } catch (error) {
    report(error);
  }
};
