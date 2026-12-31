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
  #id;
  #text;

  constructor(from) {
    this.#id = from.id;
    this.code = from.code;
    this.status = from.reason || REASONS[from.code] || '';
    this.headers = new List(Header, from.headers.map(([key, value]) => ({ key, value })));
    this.cookies = new List(Cookie, this.headers.filter('Set-Cookie').map((header) => Cookie.parseSet(header.value)));
    this.responseTime = from.time;
    this.responseSize = from.size;
  }

  text() {
    this.#text ??= native.text(this.#id, this.contentInfo().charset);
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
    return { name: this.reason(), detail: '', code: this.code, standardName: REASONS[this.code] ?? '' };
  }

  contentInfo() {
    const [type = '', ...options] = String(this.headers.get('Content-Type') ?? '').split(';').map(trimmed);
    const charset = options.find((option) => /^charset=/i.test(option))?.slice(8).replace(/^"|"$/g, '') || 'utf-8';
    return { contentType: type.toLowerCase(), charset };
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
