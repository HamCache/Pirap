const rows = pm.request.body.urlencoded;
console.log(pm.request.body.mode, rows.get('a'), rows.has('off'), rows.count(), pm.request.body.toString());
rows.add({ key: 'more', value: '3' });
rows.remove('gone');
