pm.request.url.query.add({ key: 'page', value: '2' });
pm.request.url.query.remove('status');
pm.request.addQueryParams('sort=asc&q=a b');
pm.request.removeQueryParams('empty');
console.log(pm.request.url.getQueryString());
