pm.test('no content', () => pm.response.to.have.status(204));
pm.test('without content', () => pm.response.to.be.withoutContent);
pm.test('no body', () => pm.response.to.not.have.body());
pm.test('json', () => pm.expect(() => pm.response.json()).to.throw());
console.log(pm.response.text() === '', pm.response.headers.count());
