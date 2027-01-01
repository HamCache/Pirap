const LOCALES = ['en-US', 'en', 'en-CA', 'en-GB'];
const isLocale = (locale, typed) => locale.toLowerCase() === typed.toLowerCase();
const localeFor = (what, asked) => {
  const [typed] = isArray(asked) ? asked : [asked];
  if (typed === undefined) return 'en-US';
  if (!isString(typed)) throw new TypeError('Incorrect locale information provided');
  if (!/^[a-z]{2,3}(-[a-z0-9]{1,8})*$/i.test(typed)) {
    throw new RangeError(`Incorrect locale information provided: ${typed}`);
  }
  return LOCALES.find((locale) => isLocale(locale, typed)) ?? unsupported(`${what} with the locale ${typed}`);
};
const supportedLocales = (asked) =>
  (isMissing(asked) ? [] : isArray(asked) ? asked : [asked]).filter((typed) =>
    LOCALES.some((locale) => isLocale(locale, String(typed))));
const optionsOf = (what, given) => {
  if (given === null) throw new TypeError('Cannot convert null to object');
  const options = given ?? {};
  return {
    options,
    choice: (name, allowed, fallback, refused = []) => {
      if (options[name] === undefined) return fallback;
      const typed = String(options[name]);
      if (refused.includes(typed)) unsupported(`${what} with ${name} ${typed}`);
      if (!allowed.includes(typed)) throw new RangeError(`Value ${typed} out of range for ${what} options property ${name}`);
      return typed;
    },
    whole: (name, least, most, fallback) => {
      if (options[name] === undefined) return fallback;
      const number = Number(options[name]);
      if (!(number >= least && number <= most)) throw new RangeError(`${name} value is out of range.`);
      return Math.floor(number);
    },
    refuse: (names) => {
      for (const name of names) if (options[name] !== undefined) unsupported(`${what} with ${name}`);
    },
    only: (name, plain) => {
      if (options[name] !== undefined && String(options[name]) !== plain) {
        unsupported(`${what} with ${name} ${String(options[name])}`);
      }
    },
  };
};
const joined = (parts) => parts.map((part) => part.value).join('');
const literal = (value) => ({ type: 'literal', value });

const CURRENCY_SIGNS = {
  AUD: 'A$', BRL: 'R$', CAD: 'CA$', CNY: 'CN¥', EUR: '€', GBP: '£', HKD: 'HK$', ILS: '₪', INR: '₹', JPY: '¥', KRW: '₩',
  MXN: 'MX$', NZD: 'NZ$', PHP: '₱', TWD: 'NT$', USD: '$', VND: '₫', XAF: 'FCFA', XCD: 'EC$', XCG: 'Cg.', XOF: 'F\u202fCFA',
  XPF: 'CFPF',
};
const OTHER_SIGNS = {
  'en-CA': { CAD: '$', JPY: 'JP¥', USD: 'US$', XCG: 'Cg' },
  'en-GB': { JPY: 'JP¥', USD: 'US$' },
};
const WITHOUT_CENTS = `AFN ALL BIF CLP COP DJF GNF HUF IDR IQD IRR ISK JPY KMF KPW KRW LAK LBP MGA MMK PKR PYG RWF SLL SOS SYP UGX VND
  VUV XAF XOF XPF YER`;
const WITH_THREE_DIGITS = 'BHD JOD KWD LYD OMR TND';
const centsOf = (currency) => (WITHOUT_CENTS.includes(currency) ? 0 : WITH_THREE_DIGITS.includes(currency) ? 3 : 2);

const plainDigits = (written) => {
  const [, whole, fraction = '', power = '0'] = /^(\d+)(?:\.(\d+))?(?:e([+-]\d+))?$/.exec(written);
  const digits = whole + fraction;
  const point = whole.length + Number(power);
  return point <= 0
    ? { digits: '0'.repeat(1 - point) + digits, point: 1 }
    : { digits: digits.padEnd(point, '0'), point };
};
const roundedDigits = ({ digits, point }, count) => {
  if (count >= digits.length) return { digits, point };
  const kept = digits.slice(0, count);
  if (digits[count] < '5') return { digits: kept.padEnd(point, '0'), point };
  const next = String(BigInt(`1${kept}`) + 1n);
  const isLonger = next[0] === '2';
  const raised = isLonger ? `1${next.slice(1)}` : next.slice(1);
  const moved = point + (isLonger ? 1 : 0);
  return { digits: raised.padEnd(moved, '0'), point: moved };
};

class NumberFormat {
  #settings;

  constructor(locales, given) {
    const what = 'Intl.NumberFormat';
    const locale = localeFor(what, locales);
    const { options, choice, whole, refuse, only } = optionsOf(what, given);
    const style = choice('style', ['decimal', 'percent', 'currency'], 'decimal', ['unit']);
    only('notation', 'standard');
    only('currencySign', 'standard');
    only('numberingSystem', 'latn');
    only('roundingMode', 'halfExpand');
    only('roundingIncrement', '1');
    only('roundingPriority', 'auto');
    only('trailingZeroDisplay', 'auto');
    refuse(['unit']);
    const currency = options.currency === undefined ? undefined : String(options.currency).toUpperCase();
    if (currency !== undefined && !/^[A-Z]{3}$/.test(currency)) {
      throw new RangeError(`Invalid currency code : ${options.currency}`);
    }
    if (style === 'currency' && !currency) throw new TypeError('Currency code is required with currency style.');
    const currencyDisplay = choice('currencyDisplay', ['symbol', 'code'], 'symbol', ['narrowSymbol', 'name']);
    this.#settings = {
      locale,
      numberingSystem: 'latn',
      style,
      ...(style === 'currency' ? { currency, currencyDisplay, currencySign: 'standard' } : {}),
      minimumIntegerDigits: whole('minimumIntegerDigits', 1, 21, 1),
      ...NumberFormat.#digitLimits(whole, options, style, currency),
      useGrouping: NumberFormat.#grouping(options.useGrouping),
      notation: 'standard',
      signDisplay: choice('signDisplay', ['auto', 'always', 'never', 'exceptZero', 'negative'], 'auto'),
      roundingIncrement: 1,
      roundingMode: 'halfExpand',
      roundingPriority: 'auto',
      trailingZeroDisplay: 'auto',
    };
    defineProperty(this, 'format', { value: (value) => joined(this.formatToParts(value)), enumerable: false });
  }

  static supportedLocalesOf(locales) {
    return supportedLocales(locales);
  }

  static #digitLimits(whole, options, style, currency) {
    if (options.minimumSignificantDigits !== undefined || options.maximumSignificantDigits !== undefined) {
      const minimumSignificantDigits = whole('minimumSignificantDigits', 1, 21, 1);
      return {
        minimumSignificantDigits,
        maximumSignificantDigits: whole('maximumSignificantDigits', minimumSignificantDigits, 21, 21),
      };
    }
    const usualLeast = style === 'currency' ? centsOf(currency) : 0;
    const usualMost = style === 'decimal' ? 3 : usualLeast;
    const least = whole('minimumFractionDigits', 0, 100);
    const most = whole('maximumFractionDigits', 0, 100);
    if (least > most) throw new RangeError('maximumFractionDigits value is out of range.');
    return {
      minimumFractionDigits: least ?? Math.min(usualLeast, most ?? usualLeast),
      maximumFractionDigits: most ?? Math.max(usualMost, least ?? 0),
    };
  }

  static #grouping(asked) {
    if (asked === 'min2') unsupported('Intl.NumberFormat with useGrouping min2');
    if (asked === undefined || ['auto', 'true', 'false'].includes(asked)) return 'auto';
    return asked ? 'always' : false;
  }

  #digits(written) {
    const settings = this.#settings;
    const typed = plainDigits(written);
    const shift = settings.style === 'percent' ? 2 : 0;
    const number = { digits: typed.digits.padEnd(typed.point + shift, '0'), point: typed.point + shift };
    const start = ({ digits }) => Math.max(digits.search(/[1-9]/), 0);
    const isSignificant = settings.maximumSignificantDigits !== undefined;
    const shown = roundedDigits(
      number,
      isSignificant ? start(number) + settings.maximumSignificantDigits : number.point + settings.maximumFractionDigits,
    );
    const isZero = !/[1-9]/.test(shown.digits);
    const wholeStart = isZero ? shown.point - 1 : start(shown);
    const least = isSignificant
      ? Math.max(settings.minimumSignificantDigits - (shown.point - wholeStart), 0)
      : settings.minimumFractionDigits;
    return {
      isZero,
      whole: shown.digits.slice(0, shown.point).replace(/^0+(?=\d)/, '').padStart(settings.minimumIntegerDigits, '0'),
      fraction: shown.digits.slice(shown.point).replace(/0+$/, '').padEnd(least, '0'),
    };
  }

  #sign(isNegative, isZero) {
    switch (this.#settings.signDisplay) {
      case 'always': return isNegative ? '-' : '+';
      case 'never': return '';
      case 'exceptZero': return isZero ? '' : isNegative ? '-' : '+';
      case 'negative': return isNegative && !isZero ? '-' : '';
      default: return isNegative ? '-' : '';
    }
  }

  formatToParts(value) {
    const { style, useGrouping, currency, currencyDisplay, locale } = this.#settings;
    const number = typeof value === 'bigint' ? value : Number(value);
    const isNegative = number < 0 || Object.is(number, -0);
    const parts = [];
    let isZero = Number.isNaN(number);
    if (isZero) {
      parts.push({ type: 'nan', value: 'NaN' });
    } else if (number === Infinity || number === -Infinity) {
      parts.push({ type: 'infinity', value: '∞' });
    } else {
      const digits = this.#digits(String(number).replace(/^-/, ''));
      isZero = digits.isZero;
      const groups = useGrouping === false ? [digits.whole] : digits.whole.replace(/\B(?=(\d{3})+$)/g, ',').split(',');
      for (const [at, group] of groups.entries()) {
        if (at > 0) parts.push({ type: 'group', value: ',' });
        parts.push({ type: 'integer', value: group });
      }
      if (digits.fraction) parts.push({ type: 'decimal', value: '.' }, { type: 'fraction', value: digits.fraction });
    }
    if (style === 'percent') parts.push({ type: 'percentSign', value: '%' });
    if (style === 'currency') {
      const sign = currencyDisplay === 'code'
        ? currency
        : OTHER_SIGNS[locale]?.[currency] ?? CURRENCY_SIGNS[currency] ?? currency;
      if (!/\p{S}$/u.test(sign) && parts[0].type === 'integer') parts.unshift(literal('\u00a0'));
      parts.unshift({ type: 'currency', value: sign });
    }
    const sign = this.#sign(isNegative, isZero);
    if (sign) parts.unshift({ type: sign === '-' ? 'minusSign' : 'plusSign', value: sign });
    return parts;
  }

  resolvedOptions() {
    return { ...this.#settings };
  }
}
forbid(NumberFormat.prototype, 'Intl.NumberFormat.', ['formatRange', 'formatRangeToParts']);

const MONTHS = 'January February March April May June July August September October November December'.split(' ');
const WEEKDAYS = 'Sunday Monday Tuesday Wednesday Thursday Friday Saturday'.split(' ');
const DATE_FIELDS = ['weekday', 'year', 'month', 'day'];
const TIME_FIELDS = ['hour', 'minute', 'second', 'fractionalSecondDigits'];
const DATE_SHAPES = [
  '', 'weekday', 'year', 'month', 'day', 'year-month', 'month-day', 'year-month-day', 'weekday-month-day',
  'weekday-year-month-day',
];
const TIME_SHAPES = [
  '', 'hour', 'minute', 'second', 'hour-minute', 'minute-second', 'hour-minute-second',
  'minute-second-fractionalSecondDigits', 'hour-minute-second-fractionalSecondDigits',
];
const DATE_STYLES = {
  full: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' },
  long: { year: 'numeric', month: 'long', day: 'numeric' },
  medium: { year: 'numeric', month: 'short', day: 'numeric' },
  short: { year: '2-digit', month: 'numeric', day: 'numeric' },
};
const SHORT_DATE_WITH_THE_YEAR = { year: 'numeric', month: 'numeric', day: 'numeric' };
const TIME_STYLES = {
  medium: { hour: 'numeric', minute: '2-digit', second: '2-digit' },
  short: { hour: 'numeric', minute: '2-digit' },
};
const HALVES = { 'en-CA': ['a.m.', 'p.m.'], 'en-GB': ['am', 'pm'] };
const two = (number) => String(number).padStart(2, '0');
const wallClock = (milliseconds, zone) => {
  if (!zone) {
    const date = new Date(milliseconds);
    return {
      year: date.getFullYear(), month: date.getMonth(), day: date.getDate(), weekday: date.getDay(),
      hour: date.getHours(), minute: date.getMinutes(), second: date.getSeconds(), part: date.getMilliseconds(),
    };
  }
  const date = new Date(milliseconds + zone.offset(milliseconds) * 1000);
  return {
    year: date.getUTCFullYear(), month: date.getUTCMonth(), day: date.getUTCDate(), weekday: date.getUTCDay(),
    hour: date.getUTCHours(), minute: date.getUTCMinutes(), second: date.getUTCSeconds(), part: date.getUTCMilliseconds(),
  };
};
const zoneNamed = (typed) => {
  const fixedZone = /^([+-])([01]\d|2[0-3])(?::?([0-5]\d))?$/.exec(typed);
  if (fixedZone) {
    const [, sign, hours, minutes = '00'] = fixedZone;
    const seconds = (Number(hours) * 60 + Number(minutes)) * 60 * (sign === '-' ? -1 : 1);
    return { name: `${seconds === 0 ? '+' : sign}${hours}:${minutes}`, offset: () => seconds };
  }
  const name = native.zoneName(typed);
  if (name === undefined) throw new RangeError(`Invalid time zone specified: ${typed}`);
  return { name, offset: (milliseconds) => native.zoneOffset(name, milliseconds) };
};

class DateTimeFormat {
  #settings;
  #fields;
  #zone;

  constructor(locales, given, needs = 'any', usual = 'date') {
    const what = 'Intl.DateTimeFormat';
    const locale = localeFor(what, locales);
    const { options, choice, whole, refuse, only } = optionsOf(what, given);
    refuse(['era', 'dayPeriod', 'timeZoneName']);
    only('calendar', 'gregory');
    only('numberingSystem', 'latn');
    const fields = {
      weekday: choice('weekday', ['long', 'short', 'narrow']),
      year: choice('year', ['numeric', '2-digit']),
      month: choice('month', ['numeric', '2-digit', 'long', 'short', 'narrow']),
      day: choice('day', ['numeric', '2-digit']),
      hour: choice('hour', ['numeric', '2-digit']),
      minute: choice('minute', ['numeric', '2-digit']),
      second: choice('second', ['numeric', '2-digit']),
      fractionalSecondDigits: whole('fractionalSecondDigits', 1, 3),
    };
    const dateStyle = choice('dateStyle', keys(DATE_STYLES));
    const timeStyle = choice('timeStyle', keys(TIME_STYLES), undefined, ['full', 'long']);
    const has = (names) => names.some((name) => fields[name] !== undefined);
    if (dateStyle || timeStyle) {
      if (has(DATE_FIELDS) || has(TIME_FIELDS)) throw new TypeError("Can't set a single part when dateStyle or timeStyle is used");
      if ((needs === 'date' && timeStyle) || (needs === 'time' && dateStyle)) {
        throw new TypeError(`Invalid option : ${needs === 'date' ? 'timeStyle' : 'dateStyle'}`);
      }
      const hasLongYear = ['en-CA', 'en-GB'].includes(locale) && dateStyle === 'short';
      Object.assign(fields, hasLongYear ? SHORT_DATE_WITH_THE_YEAR : DATE_STYLES[dateStyle], TIME_STYLES[timeStyle]);
      if (timeStyle && locale === 'en-GB') fields.hour = '2-digit';
    } else if (!(needs !== 'time' && has(DATE_FIELDS)) && !(needs !== 'date' && has(TIME_FIELDS))) {
      if (usual !== 'time') Object.assign(fields, { year: 'numeric', month: 'numeric', day: 'numeric' });
      if (usual !== 'date') Object.assign(fields, { hour: 'numeric', minute: 'numeric', second: 'numeric' });
    }
    const asked = choice('hourCycle', ['h12', 'h23'], locale === 'en-GB' ? 'h23' : 'h12', ['h11', 'h24']);
    const cycle = isMissing(options.hour12) ? asked : options.hour12 ? 'h12' : 'h23';
    this.#zone = options.timeZone === undefined ? undefined : zoneNamed(String(options.timeZone));
    this.#fields = fields;
    const isUsualBritish = locale === 'en-GB' && isMissing(options.hour12) && options.hourCycle === undefined;
    this.#settings = { locale, dateStyle, timeStyle, cycle, isUsualBritish };
    this.#refuseOddShapes();
    defineProperty(this, 'format', { value: (value) => joined(this.formatToParts(value)), enumerable: false });
  }

  static supportedLocalesOf(locales) {
    return supportedLocales(locales);
  }

  #isPadded() {
    const { weekday, year, month, day } = this.#fields;
    if (!['en-CA', 'en-GB'].includes(this.#settings.locale) || !['numeric', '2-digit'].includes(month)) return false;
    return Boolean(day ? weekday || month === day : year);
  }

  #isOneDigitHour() {
    const { cycle, isUsualBritish } = this.#settings;
    return cycle === 'h12' || Boolean(this.#fields.fractionalSecondDigits && isUsualBritish);
  }

  #refuseOddShapes() {
    const { weekday, month } = this.#fields;
    const shapeOf = (names) => names.filter((name) => this.#fields[name] !== undefined).join('-');
    const shapes = [shapeOf(DATE_FIELDS), shapeOf(TIME_FIELDS)];
    const isOdd = !DATE_SHAPES.includes(shapes[0]) || !TIME_SHAPES.includes(shapes[1])
      || (month === 'narrow' && shapes[0] !== 'month') || (weekday === 'narrow' && shapes[0] !== 'weekday')
      || (shapes[1] && ['weekday', 'year', 'month', 'day', 'year-month'].includes(shapes[0]));
    if (isOdd) unsupported(`Intl.DateTimeFormat with only ${shapes.filter(Boolean).join('-')}`);
  }

  #date(clock) {
    const { locale } = this.#settings;
    const { weekday, year, month, day } = this.#fields;
    const isBritish = locale === 'en-GB';
    const isCanadian = locale === 'en-CA';
    const isWritten = ['long', 'short', 'narrow'].includes(month);
    const isPadded = this.#isPadded();
    const number = (value, width) => (width === '2-digit' || isPadded ? two(value) : String(value));
    const part = (type, value) => ({ type, value });
    const parts = {
      year: year && part('year', year === '2-digit' ? two(clock.year % 100) : String(clock.year)),
      month: month && part('month', isWritten ? monthName(clock.month, month, isBritish) : number(clock.month + 1, month)),
      day: day && part('day', number(clock.day, day)),
    };
    const between = (mark, items) => items.filter(Boolean).flatMap((item, at) => (at ? [literal(mark), item] : [item]));
    let list;
    if (isWritten && isBritish) list = between(' ', [parts.day, parts.month, parts.year]);
    else if (isWritten) {
      list = between(' ', [parts.month, parts.day]);
      if (year) list.push(literal(day ? ', ' : ' '), parts.year);
    } else if (isBritish) list = between('/', [parts.day, parts.month, parts.year]);
    else if (isCanadian) list = between('-', [parts.year, parts.month, parts.day]);
    else list = between('/', [parts.month, parts.day, parts.year]);
    if (!weekday) return list;
    const name = WEEKDAYS[clock.weekday];
    const shown = part('weekday', weekday === 'long' ? name : name.slice(0, weekday === 'short' ? 3 : 1));
    if (list.length === 0) return [shown];
    return [shown, literal(isBritish && !year ? ' ' : ', '), ...list];
  }

  #time(clock) {
    const { locale, cycle } = this.#settings;
    const { hour, minute, second, fractionalSecondDigits: digits } = this.#fields;
    const isHalf = cycle === 'h12';
    const isAlone = [hour, minute, second].filter(Boolean).length === 1;
    const list = [];
    const add = (mark, type, value) => {
      if (list.length) list.push(literal(mark));
      list.push({ type, value });
    };
    if (hour) {
      const shown = isHalf ? clock.hour % 12 || 12 : clock.hour;
      add('', 'hour', hour === '2-digit' || !this.#isOneDigitHour() ? two(shown) : String(shown));
    }
    if (minute) add(':', 'minute', isAlone ? String(clock.minute) : two(clock.minute));
    if (second) add(':', 'second', isAlone ? String(clock.second) : two(clock.second));
    if (digits) add('.', 'fractionalSecond', String(clock.part).padStart(3, '0').slice(0, digits));
    if (hour && isHalf) add(' ', 'dayPeriod', (HALVES[locale] ?? ['AM', 'PM'])[clock.hour < 12 ? 0 : 1]);
    return list;
  }

  formatToParts(value) {
    const milliseconds = value === undefined ? Date.now() : Number(value);
    if (!(Math.abs(milliseconds) <= 8.64e15)) throw new RangeError('Invalid time value');
    const clock = wallClock(Math.trunc(milliseconds), this.#zone);
    if (clock.year < 1) unsupported('Intl.DateTimeFormat with a year before 1');
    const date = this.#date(clock);
    const time = this.#time(clock);
    if (date.length === 0 || time.length === 0) return [...date, ...time];
    return [...date, literal(this.#fields.month === 'long' ? ' at ' : ', '), ...time];
  }

  resolvedOptions() {
    const { locale, dateStyle, timeStyle, cycle } = this.#settings;
    const isStyled = dateStyle || timeStyle;
    const padded = this.#isPadded() ? { month: '2-digit', ...(this.#fields.day ? { day: '2-digit' } : {}) } : {};
    const fields = isStyled ? { dateStyle, timeStyle } : { ...this.#fields, ...padded };
    const isAlone = ['hour', 'minute', 'second'].filter((name) => this.#fields[name]).length === 1;
    const shownTime = isStyled ? {} : {
      hour: this.#fields.hour && (cycle === 'h23' && !this.#isOneDigitHour() ? '2-digit' : this.#fields.hour),
      minute: this.#fields.minute && (isAlone ? 'numeric' : '2-digit'),
      second: this.#fields.second && (isAlone ? 'numeric' : '2-digit'),
    };
    return {
      locale,
      calendar: 'gregory',
      numberingSystem: 'latn',
      timeZone: this.#zone?.name ?? native.zoneName(undefined),
      ...(this.#fields.hour ? { hourCycle: cycle, hour12: cycle === 'h12' } : {}),
      ...Object.fromEntries(entries({ ...fields, ...shownTime }).filter(([, value]) => value !== undefined)),
    };
  }
}
const monthName = (month, width, isBritish) => {
  if (width === 'long') return MONTHS[month];
  if (width === 'narrow') return MONTHS[month][0];
  return isBritish && month === 8 ? 'Sept' : MONTHS[month].slice(0, 3);
};
forbid(DateTimeFormat.prototype, 'Intl.DateTimeFormat.', ['formatRange', 'formatRangeToParts']);

const SORTED = '\t\n\v\f\r _-–—,;:!¡?¿.…·‘’“”«»()[]{}§¶@*/\\&#%•`´^¯¨¸°©®+±÷×<=>¬|¦~¤¢$£¥€0123456789abcdefghiıjklmnŋopqrstŧuvwxyzþ';
const SORTED_MARKS = '\u0332\u0313\u0301\u0300\u0306\u0302\u030c\u030a\u0308\u030b\u0303\u0307\u0338\u0327\u0328\u0304\u0335\u0305\u0309\u030f\u0311\u031b\u0323\u0325\u0326\u032d\u032e\u0330\u0331';
const STROKED = { ø: 'o\u0338', đ: 'd\u0335', ħ: 'h\u0335', ł: 'l\u0335' };
const sortKey = (typed, isNumeric) => {
  const key = { letters: [], marks: [], cases: [] };
  const add = (letters) => {
    key.letters.push(...letters);
    key.marks.push('');
    key.cases.push(0);
  };
  const decomposed = typed.normalize('NFD').replace(/[øđħł]/gi, (letter) => {
    const plain = STROKED[letter.toLowerCase()];
    return letter === letter.toLowerCase() ? plain : plain.toUpperCase();
  });
  for (const piece of decomposed.match(isNumeric ? /\d+|\D/gu : /[^]/gu) ?? []) {
    const mark = SORTED_MARKS.indexOf(piece);
    if (isNumeric && /^\d/.test(piece)) {
      const number = piece.replace(/^0+(?=\d)/, '');
      add([SORTED.indexOf('0') + 0.5, number.length, ...Array.from(number, Number)]);
    } else if (mark >= 0 && key.marks.length > 0) {
      key.marks.push(key.marks.pop() + String.fromCharCode(33 + mark));
    } else {
      const lower = piece.toLowerCase();
      const rank = SORTED.indexOf(lower);
      if (rank < 0) return unsupported(`localeCompare with the letter ${piece}`);
      add([rank]);
      if (lower !== piece) key.cases[key.cases.length - 1] = 1;
    }
  }
  return key;
};
const compareLists = (a, b) => {
  const at = a.findIndex((item, index) => item !== b[index]);
  if (at < 0) return a.length < b.length ? -1 : 0;
  return at >= b.length || a[at] > b[at] ? 1 : -1;
};

class Collator {
  #settings;

  constructor(locales, given) {
    const what = 'Intl.Collator';
    const locale = localeFor(what, locales);
    const { options, choice, only } = optionsOf(what, given);
    only('usage', 'sort');
    only('caseFirst', 'false');
    only('collation', 'default');
    only('ignorePunctuation', 'false');
    this.#settings = {
      locale,
      usage: 'sort',
      sensitivity: choice('sensitivity', ['base', 'accent', 'case', 'variant'], 'variant'),
      ignorePunctuation: false,
      collation: 'default',
      numeric: Boolean(options.numeric),
      caseFirst: 'false',
    };
    defineProperty(this, 'compare', { value: (a, b) => this.#compare(`${a}`, `${b}`), enumerable: false });
  }

  static supportedLocalesOf(locales) {
    return supportedLocales(locales);
  }

  #compare(a, b) {
    if (a === b) return 0;
    const { sensitivity, numeric } = this.#settings;
    const [left, right] = [sortKey(a, numeric), sortKey(b, numeric)];
    const levels = { base: ['letters'], accent: ['letters', 'marks'], case: ['letters', 'cases'], variant: ['letters', 'marks', 'cases'] };
    for (const level of levels[sensitivity]) {
      const order = compareLists(left[level], right[level]);
      if (order !== 0) return order;
    }
    return 0;
  }

  resolvedOptions() {
    return { ...this.#settings };
  }
}

const callable = (type) => {
  const make = (_, inputs) => new type(inputs[0], inputs[1]);
  return new Proxy(type, { apply: (made, _, inputs) => make(made, inputs), construct: make });
};
const makeIntl = () => {
  const intl = {};
  for (const [name, type] of entries({ Collator, DateTimeFormat, NumberFormat })) {
    defineProperty(intl, name, { value: callable(type), writable: true, configurable: true });
  }
  defineProperty(intl, Symbol.toStringTag, { value: 'Intl', configurable: true });
  forbid(intl, 'Intl.', [
    'DisplayNames', 'DurationFormat', 'ListFormat', 'Locale', 'PluralRules', 'RelativeTimeFormat', 'Segmenter',
    'getCanonicalLocales', 'supportedValuesOf',
  ]);
  return intl;
};
const replace = (type, methods) => {
  for (const [name, value] of entries(methods)) {
    defineProperty(type.prototype, name, { value, writable: true, configurable: true, enumerable: false });
  }
};
const numberOf = Number.prototype.valueOf;
const bigOf = BigInt.prototype.valueOf;
const timeOf = Date.prototype.getTime;
const dateText = (date, locales, options, needs, usual) => {
  const time = apply(timeOf, date, []);
  return Number.isNaN(time) ? 'Invalid Date' : new DateTimeFormat(locales, options, needs, usual).format(time);
};
const changeCase = (name, change) => ({
  [name](locales) {
    if (locales !== undefined) localeFor(name, locales);
    return apply(change, this, []);
  },
});
replace(Date, {
  toLocaleString(locales, options) {
    return dateText(this, locales, options, 'any', 'all');
  },
  toLocaleDateString(locales, options) {
    return dateText(this, locales, options, 'date', 'date');
  },
  toLocaleTimeString(locales, options) {
    return dateText(this, locales, options, 'time', 'time');
  },
});
replace(Number, {
  toLocaleString(locales, options) {
    return new NumberFormat(locales, options).format(apply(numberOf, this, []));
  },
});
replace(BigInt, {
  toLocaleString(locales, options) {
    return new NumberFormat(locales, options).format(apply(bigOf, this, []));
  },
});
replace(Array, {
  toLocaleString(locales, options) {
    return Array.from(this, (item) => (isMissing(item) ? '' : item.toLocaleString(locales, options))).join(',');
  },
});
replace(String, {
  localeCompare(other, locales, options) {
    if (isMissing(this)) throw new TypeError('String.prototype.localeCompare called on null or undefined');
    return new Collator(locales, options).compare(this, other);
  },
  ...changeCase('toLocaleLowerCase', String.prototype.toLowerCase),
  ...changeCase('toLocaleUpperCase', String.prototype.toUpperCase),
});
