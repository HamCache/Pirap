const rows = pm.request.body.formdata;
console.log(pm.request.body.mode, rows.get('a'), rows.count());
rows.add({ key: 'more', value: '3' });
rows.one('a').value = 'changed';
