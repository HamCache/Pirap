const schema = {
  type: 'object',
  required: ['id', 'items'],
  properties: {
    id: { type: 'integer' },
    items: { type: 'array', minItems: 1, items: { type: 'object', required: ['sku'], properties: { sku: { type: 'string', pattern: '^[A-Z]\\d$' } } } },
  },
};
pm.test('fits', () => pm.response.to.have.jsonSchema(schema));
pm.test('does not fit', () => pm.response.to.have.jsonSchema({ type: 'object', required: ['price'], properties: { id: { type: 'string' } } }));
pm.test('a value fits', () => pm.expect({ a: 1 }).to.have.jsonSchema({ required: ['a'] }));
pm.test('a value does not fit', () => pm.expect({ a: 1 }).to.have.jsonSchema({ required: ['b'] }));
const Ajv = require('ajv');
const check = new Ajv({ allErrors: true }).compile(schema);
console.log(check(pm.response.json()), check({}), check.errors.length);
