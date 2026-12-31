pm.request.headers.add({ key: 'X-New', value: '2' });
pm.request.method = 'POST';
pm.request.url.query.add({ key: 'late', value: '1' });
console.log(request.method, request.headers['X-New'], request.headers['X-One'], request.url.includes('late'));
