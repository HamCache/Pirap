tests['code is 200'] = responseCode.code === 200;
tests['has the id'] = JSON.parse(responseBody).id === 7;
tests['has the word'] = responseBody.has('pending');
tests['does not have the word'] = responseBody.has('shipped');
tests['nothing'] = undefined;
tests['has a header'] = responseHeaders['X-Trace'] === 't-1';
tests['zero'] = 0;
console.log(responseCode.name, typeof responseTime, request.method, request.url, iteration);
pm.test('after the old tests', () => {});
