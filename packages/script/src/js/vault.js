const KEPT_IN_VAULT = 'pm.vault keeps a text, a number, a boolean or an object';
const nameInVault = (name) => {
  if (!isString(name) || name === '') throw new TypeError('pm.vault needs the key as a text');
  return text(name);
};
const textForVault = (value) => {
  const kept = isObject(value) ? stringify(value) : isMissing(value) || isFunction(value) ? undefined : text(value);
  if (kept === undefined) throw new TypeError(KEPT_IN_VAULT);
  return kept;
};
const fulfilled = async (value) => value;
const rejected = async (error) => {
  throw error;
};
const inVault = (act) => {
  try {
    return fulfilled(act());
  } catch (error) {
    return rejected(error);
  }
};
const vault = {
  get: (name) => inVault(() => native.vault('get', nameInVault(name), undefined, here())),
  set: (name, value) => inVault(() => {
    native.vault('set', nameInVault(name), textForVault(value), here());
  }),
  unset: (name) => inVault(() => {
    native.vault('unset', nameInVault(name), undefined, here());
  }),
};
