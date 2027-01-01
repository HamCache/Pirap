const DEEPEST_SCHEMA = 64;
const DRAFT_7 = /^http:\/\/json-schema\.org\/draft-07\/schema#?$/;
const LOCAL_REFERENCE = /^#[\w/$-]*$/;
const TYPES = ['array', 'boolean', 'integer', 'null', 'number', 'object', 'string'];
const isBoolean = (value) => typeof value === 'boolean';
const isNumber = (value) => Number.isFinite(value);
const isCount = (value) => Number.isInteger(value) && value >= 0;
const isPattern = (value) => {
  try {
    return isString(value) && !value.includes('\\Z') && Boolean(new RegExp(value));
  } catch {
    return false;
  }
};
const isListOf = (check, least) => (value, depth) =>
  isArray(value) && value.length >= least && value.every((item) => check(item, depth));
const isSetOf = (check, least) => (value, depth) =>
  isListOf(check, least)(value, depth) && new Set(value).size === value.length;
const isMapOf = (check) => (value, depth) => isPlain(value) && entries(value).every(([, item]) => check(item, depth));
const isType = (value) => TYPES.includes(value);
const isSoundSchema = (schema, depth = 0) => {
  if (isBoolean(schema)) return true;
  if (!isPlain(schema) || depth > DEEPEST_SCHEMA) return false;
  return entries(schema).every(([name, value]) => !hasOwn(KEYWORDS, name) || KEYWORDS[name](value, depth + 1));
};
const isSoundList = isListOf(isSoundSchema, 1);
const KEYWORDS = {
  $schema: (value) => isString(value) && DRAFT_7.test(value),
  $id: () => false,
  $ref: (value) => isString(value) && LOCAL_REFERENCE.test(value),
  $comment: isString,
  title: isString,
  description: isString,
  readOnly: isBoolean,
  examples: isArray,
  multipleOf: (value) => isNumber(value) && value > 0,
  maximum: isNumber,
  exclusiveMaximum: isNumber,
  minimum: isNumber,
  exclusiveMinimum: isNumber,
  maxLength: isCount,
  minLength: isCount,
  pattern: isPattern,
  additionalItems: isSoundSchema,
  items: (value, depth) => isSoundSchema(value, depth) || isSoundList(value, depth),
  maxItems: isCount,
  minItems: isCount,
  uniqueItems: isBoolean,
  contains: isSoundSchema,
  maxProperties: isCount,
  minProperties: isCount,
  required: isSetOf(isString, 0),
  additionalProperties: isSoundSchema,
  definitions: isMapOf(isSoundSchema),
  properties: isMapOf(isSoundSchema),
  patternProperties: (value, depth) => isMapOf(isSoundSchema)(value, depth) && keys(value).every(isPattern),
  dependencies: () => false,
  propertyNames: isSoundSchema,
  enum: isSetOf((value) => !isObject(value), 1),
  type: (value) => isType(value) || isSetOf(isType, 1)(value),
  format: isString,
  contentMediaType: isString,
  contentEncoding: isString,
  if: isSoundSchema,
  then: isSoundSchema,
  else: isSoundSchema,
  allOf: isSoundList,
  anyOf: isSoundList,
  oneOf: isSoundList,
  not: isSoundSchema,
};
const OPTIONS_OF_PM = ['allErrors', 'logger'];
const schemaChecker = (options) => {
  const Ajv = library('ajv');
  if (!keys(options).every((name) => OPTIONS_OF_PM.includes(name))) return new Ajv(options);
  let used;
  return {
    validate: (schema, value) => {
      used = new Ajv(isSoundSchema(schema) ? { ...options, validateSchema: false } : options);
      return used.validate(schema, value);
    },
    errorsText: () => used.errorsText(),
    get errors() {
      return used.errors;
    },
  };
};
