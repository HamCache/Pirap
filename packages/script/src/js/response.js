const REASONS = {
  100: 'Continue', 101: 'Switching Protocols', 102: 'Processing', 103: 'Early Hints',
  200: 'OK', 201: 'Created', 202: 'Accepted', 203: 'Non-Authoritative Information', 204: 'No Content',
  205: 'Reset Content', 206: 'Partial Content', 207: 'Multi-Status', 208: 'Already Reported', 226: 'IM Used',
  300: 'Multiple Choices', 301: 'Moved Permanently', 302: 'Found', 303: 'See Other', 304: 'Not Modified',
  305: 'Use Proxy', 307: 'Temporary Redirect', 308: 'Permanent Redirect',
  400: 'Bad Request', 401: 'Unauthorized', 402: 'Payment Required', 403: 'Forbidden', 404: 'Not Found',
  405: 'Method Not Allowed', 406: 'Not Acceptable', 407: 'Proxy Authentication Required', 408: 'Request Timeout',
  409: 'Conflict', 410: 'Gone', 411: 'Length Required', 412: 'Precondition Failed', 413: 'Payload Too Large',
  414: 'URI Too Long', 415: 'Unsupported Media Type', 416: 'Range Not Satisfiable', 417: 'Expectation Failed',
  418: "I'm a teapot", 421: 'Misdirected Request', 422: 'Unprocessable Entity', 423: 'Locked',
  424: 'Failed Dependency', 425: 'Too Early', 426: 'Upgrade Required', 428: 'Precondition Required',
  429: 'Too Many Requests', 431: 'Request Header Fields Too Large', 451: 'Unavailable For Legal Reasons',
  500: 'Internal Server Error', 501: 'Not Implemented', 502: 'Bad Gateway', 503: 'Service Unavailable',
  504: 'Gateway Timeout', 505: 'HTTP Version Not Supported', 506: 'Variant Also Negotiates',
  507: 'Insufficient Storage', 508: 'Loop Detected', 510: 'Not Extended', 511: 'Network Authentication Required',
};

const contentTypeOf = (typed) => {
  if (/^\s*<\?xml /.test(typed)) return 'application/xml';
  if (/^(%PDF|%!PS|\{\\rtf)|[\0-\x08\uFFFD]/.test(typed)) {
    unsupported('contentInfo of an answer without Content-Type that is not text');
  }
  return 'text/plain';
};
const guessedFormat = (mime) => {
  const [base] = mime.split('/');
  const known = /(audio|video|image|text)/.exec(base)?.[1];
  const words = /(jsonp|json|xml|html|yaml|vml|webml|script)/.exec(mime)?.[1];
  if (known && known !== 'text') return { type: known, format: known };
  if (known || words) return { type: 'text', format: words ?? 'plain' };
  const inside = /\/[^/]*(audio|video|image|text)/.exec(mime)?.[1];
  if (inside) return { type: inside, format: inside };
  return { type: /(application|message|multipart)/.exec(base)?.[1] ?? 'unknown', format: 'raw' };
};
const NAME = /;[ \t]*filename[ \t]*=[ \t]*("(?:[\x20!\x23-\x5b\x5d-\x7e\x80-\xff]|\\[\x20-\x7e])*"|[!#$%&'*+.0-9A-Z^_`a-z|~-]+)[ \t]*/;
const ENCODED_NAME = /;[ \t]*filename\*[ \t]*=[ \t]*([A-Za-z0-9!#$%&+\-^_`{}~]+)'.*'((?:%[0-9A-Fa-f]{2}|[A-Za-z0-9!#$&+.^_`|~-])+)[ \t]*/;
const fileNameIn = (header) => {
  if (!header) return undefined;
  const [, charset, encoded] = ENCODED_NAME.exec(header) ?? [];
  if (['utf-8', 'iso-8859-1'].includes(charset)) {
    const letters = encoded.replace(/%([0-9A-Fa-f]{2})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
    if (charset === 'iso-8859-1') return letters.replace(/[^\x20-\x7e\xa0-\xff]/g, '?');
    return native.decode(Uint8Array.from(letters, (letter) => letter.charCodeAt(0)), 'utf-8', false, true);
  }
  const name = NAME.exec(header)?.[1];
  return name?.startsWith('"') ? name.slice(1, -1).replace(/\\([ -~])/g, '$1') : name;
};

const DETAILS = {
  100: 'The server got the headers, and the client can send the body.',
  101: 'The server changes to the protocol that the client asked for.',
  102: 'The server works on the request and has no answer yet.',
  103: 'The server sends some headers before the final answer.',
  200: 'The request worked.',
  201: 'The request worked and made something new.',
  202: 'The server took the request and works on it later.',
  203: 'The request worked, and a proxy changed the answer.',
  204: 'The request worked and the answer has no body.',
  205: 'The request worked, and the client should reset what it shows.',
  206: 'The answer holds only the part that the client asked for.',
  207: 'The answer holds the results of several parts of the request.',
  208: 'The answer leaves out members that it listed before.',
  226: 'The answer is the result of a change to what the client has.',
  300: 'There are several answers to choose from.',
  301: 'The address changed for good.',
  302: 'The address changed for now.',
  303: 'The answer is at another address, to be read with GET.',
  304: 'Nothing changed since the client asked the last time.',
  305: 'The client must go through a proxy.',
  307: 'The address changed for now, and the method stays the same.',
  308: 'The address changed for good, and the method stays the same.',
  400: 'The server does not understand the request.',
  401: 'The request needs a valid login.',
  402: 'The request needs a payment.',
  403: 'The server understands the request and refuses it.',
  404: 'There is nothing at this address.',
  405: 'This address does not take this method.',
  406: 'The server has no answer in a form that the client accepts.',
  407: 'The proxy needs a login.',
  408: 'The request took too long to arrive.',
  409: 'The request does not fit the present state.',
  410: 'What was at this address is gone for good.',
  411: 'The request needs a Content-Length.',
  412: 'A condition of the request is not true.',
  413: 'The body of the request is too large.',
  414: 'The address is too long.',
  415: 'The server does not take a body of this type.',
  416: 'The part that the client asked for does not exist.',
  417: 'The server cannot do what the Expect header asks.',
  418: 'The server is a teapot and makes no coffee.',
  421: 'The request reached a server that cannot answer it.',
  422: 'The server can read the request but not work with its content.',
  423: 'What the request wants to use is locked.',
  424: 'Another request that this one needs has failed.',
  425: 'The server does not want to risk a request that could be sent twice.',
  426: 'The client must change to another protocol.',
  428: 'The request needs a condition.',
  429: 'The client sent too many requests.',
  431: 'The headers of the request are too large.',
  451: 'The law does not allow this answer.',
  500: 'Something went wrong in the server.',
  501: 'The server cannot do this.',
  502: 'The server got a bad answer from the server behind it.',
  503: 'The server cannot answer now.',
  504: 'The server behind this one did not answer in time.',
  505: 'The server does not speak this version of HTTP.',
  506: 'The server is set up wrongly and cannot choose an answer.',
  507: 'The server has no room to store what it needs.',
  508: 'The server found a loop and stopped.',
  510: 'The request needs more extensions.',
  511: 'The network needs a login first.',
};

const readJson = (typed, reviver) => {
  try {
    return parse(typed.replace(/^\uFEFF/, ''), reviver);
  } catch (error) {
    const place = /at <input>:(\d+):(\d+)/.exec(stackOf(error));
    if (!place) throw error;
    const [, line, column] = place;
    const found = [...(typed.split('\n')[line - 1] ?? '')][column - 1];
    const problem = new SyntaxError(`Unexpected ${found ? `token '${found}'` : 'end of input'} at ${line}:${column}`);
    problem.name = 'JSONError';
    throw problem;
  }
};

class PmResponse {
  #answer;
  #text;

  constructor(from, held) {
    this.#answer = held;
    this.code = from.code;
    this.status = from.reason || REASONS[from.code] || '';
    this.headers = new List(Header, from.headers.map(([key, value]) => ({ key, value })));
    this.cookies = new List(Cookie, this.headers.filter('Set-Cookie').map((header) => Cookie.parseSet(header.value)));
    this.responseTime = from.time;
    this.responseSize = from.size;
  }

  text() {
    this.#text ??= native.text(this.#answer, this.#charset() ?? 'utf-8');
    return this.#text;
  }

  json(reviver) {
    return readJson(this.text(), reviver);
  }

  jsonp(reviver) {
    const typed = this.text().trim();
    const open = typed.indexOf('(');
    return readJson(/^[^{[(]/.test(typed) && open > 0 ? typed.slice(open + 1, typed.lastIndexOf(')')) : typed, reviver);
  }

  reason() {
    return this.status || REASONS[this.code] || '';
  }

  details() {
    const { code } = this;
    return { name: this.reason(), detail: DETAILS[code] ?? '', code, standardName: REASONS[code] ?? '' };
  }

  #charset() {
    const type = String(this.headers.get('Content-Type') ?? '');
    return /(?:charset|encoding)\s{0,10}=\s{0,10}['"]? {0,10}([\w-]{1,100})/i.exec(type)?.[1].toLowerCase();
  }

  contentInfo() {
    const contentType = String(this.headers.get('Content-Type') || contentTypeOf(this.text()))
      .toLowerCase()
      .replace(/\s/g, '')
      .replace(/^([^;]+).*$/g, '$1');
    const { type: mimeType, format: mimeFormat } = library('mime-format')[contentType] ?? guessedFormat(contentType);
    const charset = this.#charset() ?? 'utf8';
    const fileExtension = library('mime-db')[/^\s*([^;\s]*)/.exec(contentType)[1]]?.extensions?.[0];
    return {
      contentType,
      mimeType,
      mimeFormat,
      charset: charset === 'utf-8' ? 'utf8' : charset,
      ...(fileExtension ? { fileExtension } : {}),
      fileName: fileNameIn(this.headers.get('Content-Disposition')) || `response${fileExtension ? `.${fileExtension}` : ''}`,
    };
  }

  size() {
    const line = `HTTP/X.X ${this.code} ${this.reason()}\r\n\r\n`;
    const header = line.length + this.headers.toString().length;
    return { body: this.responseSize, header, total: this.responseSize + header };
  }

  get to() {
    return chai().expect(this).to;
  }

  toJSON() {
    const { code, status, responseTime, responseSize } = this;
    return { code, status, header: this.headers.toJSON(), responseTime, responseSize };
  }
}
forbid(PmResponse.prototype, 'pm.response.', ['dataURI', 'encoding', 'originalRequest', 'stream']);
