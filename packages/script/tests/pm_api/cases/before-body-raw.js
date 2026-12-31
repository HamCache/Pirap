const body = JSON.parse(pm.request.body.raw);
console.log(pm.request.body.mode, body.name, pm.request.body.isEmpty());
body.name = 'changed';
pm.request.body.raw = JSON.stringify(body);
