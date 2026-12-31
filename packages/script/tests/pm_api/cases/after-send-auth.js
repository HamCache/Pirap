const url = `http://${pm.environment.get('host')}/echo`;
pm.sendRequest({ url, auth: { type: 'basic', basic: [{ key: 'username', value: 'u' }, { key: 'password', value: 'p' }] } }, (error, response) => {
  console.log(response.json().headers.authorization);
  pm.sendRequest({ url, auth: { type: 'bearer', bearer: [{ key: 'token', value: 'made-up' }] } }, (_, next) => {
    console.log(next.json().headers.authorization);
  });
});
