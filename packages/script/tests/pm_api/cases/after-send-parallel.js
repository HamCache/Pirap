const base = `http://${pm.environment.get('host')}`;
const codes = {};
let left = 4;
for (const path of ['order', 'created', 'missing', 'broken']) {
  pm.sendRequest(`${base}/${path}`, (error, response) => {
    codes[path] = response.code;
    left -= 1;
    if (left === 0) {
      pm.test('all came back', () => pm.expect(codes).to.eql({ order: 200, created: 201, missing: 404, broken: 500 }));
    }
  });
}
