const objectFor = (name, value) => {
  if (value && typeof value !== 'object') {
    throw new Error(`Invalid ${name}. ${name[0].toUpperCase()}${name.slice(1)} must be an object, found ${typeof value}`);
  }
  return value || {};
};
const isOfTheEngine = (error) => error instanceof InternalError;
const drawn = (template, data, options) => {
  try {
    return library('handlebars').compile(template, options)(parse(data));
  } catch (error) {
    if (isOfTheEngine(error)) throw error;
    native.cannotDraw(template, isObject(error) ? text(error.message) : describe(error), here());
    return undefined;
  }
};
const visualizer = {
  set: (template, data, options) => {
    if (!isString(template)) {
      throw new Error(`Invalid template. Template must be of type string, found ${typeof template}`);
    }
    const typed = text(template);
    const given = stringify(objectFor('data', data)) ?? '{}';
    const chosen = { ...objectFor('options', options) };
    const safe = native.hideForAPage(typed, given, here());
    if (!safe) return;
    const html = drawn(safe[0], safe[1], chosen);
    if (html !== undefined) native.draw(typed, text(html), safe[1], here());
  },
  clear: () => native.clearPage(),
};
