const { url, headers } = pm.request;
console.log(pm.request.method, url.toString(), url.getHost(), url.getPath(), url.getQueryString(), url.getPathWithQuery());
console.log(url.protocol, JSON.stringify(url.host), JSON.stringify(url.path), url.query.get('status'), url.query.has('empty'));
console.log(JSON.stringify(url.query.toObject()), url.query.count(), `${url}`);
console.log(headers.get('X-One'), headers.has('x-one'), pm.request.body === undefined, pm.response === undefined);
console.log(typeof responseBody, pm.info.eventName);
