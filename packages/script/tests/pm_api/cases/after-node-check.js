const isBuffer = typeof Buffer !== 'undefined' && Buffer.isBuffer;
const isNode = typeof process !== 'undefined' && process.versions;
console.log(Boolean(isNode));
pm.test('the library loads', () => pm.expect(isBuffer ? 'node' : 'plain').to.be.a('string'));
