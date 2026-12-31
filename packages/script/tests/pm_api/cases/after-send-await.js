const base = `http://${pm.environment.get('host')}`;
const response = await pm.sendRequest(`${base}/created`);
pm.test('awaited', () => pm.expect(response.code).to.equal(201));
const both = await Promise.all([pm.sendRequest(`${base}/order`), pm.sendRequest(`${base}/missing`)]);
pm.test('both', () => pm.expect(both.map((each) => each.code)).to.eql([200, 404]));
