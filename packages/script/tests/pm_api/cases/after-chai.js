const chai = require('chai');
pm.test('assert', () => chai.assert.strictEqual(1, 2));
pm.test('expect', () => chai.expect(pm.response).to.have.status(200));
console.log(chai.version, atob('aGk='), btoa('hi'));
