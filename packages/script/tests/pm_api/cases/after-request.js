console.log(pm.request.method, pm.request.url.toString(), pm.request.url.getPath(), pm.request.url.getQueryString());
console.log(pm.request.headers.get('x-one'), pm.request.url.query.get('status'));
