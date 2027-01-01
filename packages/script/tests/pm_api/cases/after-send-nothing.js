pm.sendRequest(undefined, (error) => {
  console.log(error.message);
});
pm.sendRequest('http://127.0.0.1:1/refused', (error, response) => {
  pm.test('an error came', () => pm.expect(error).to.be.an('error'));
  pm.test('no response', () => pm.expect(response).to.be.undefined);
});
