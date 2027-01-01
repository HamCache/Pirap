pm.request.url.update(`http://${pm.environment.get('host')}/echo/:id/x?z={{token}}#part`);
pm.request.url.variables.add({ key: 'id', value: '9' });
pm.request.method = 'PATCH';
console.log(pm.request.url.toString(), pm.request.url.hash);
