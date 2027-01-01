const base = `http://${pm.environment.get('host')}`;
pm.sendRequest(`${base}/created`, (error, response) => {
  pm.test('no error', () => pm.expect(error).to.be.null);
  pm.test('created', () => pm.expect(response).to.have.status(201));
  pm.test('body', () => pm.expect(response.json()).to.eql({ id: 8 }));
  console.log(response.code, response.status, response.headers.get('location'));
  pm.environment.set('created', response.json().id);
});
pm.sendRequest(`${base}/missing`, (error, response) => {
  console.log(error, response.code);
});
