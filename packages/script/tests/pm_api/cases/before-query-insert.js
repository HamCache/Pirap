const { query } = pm.request.url;
query.insert({ key: 'first', value: '1' }, 'status');
query.insertAfter({ key: 'middle', value: 'a b&c' }, 'status');
query.add({ key: 'last', value: '9' });
query.prepend({ key: 'zero', value: '0' });
query.insert({ key: 'before last', value: '8' }, 'last');
console.log(query.map(({ key }) => key).join());
console.log(pm.request.url.getQueryString());
