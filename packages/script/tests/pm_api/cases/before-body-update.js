pm.request.body.update({ mode: 'urlencoded', urlencoded: [{ key: 'a', value: '1' }, { key: 'b', value: '{{token}}' }] });
console.log(pm.request.body.mode, pm.request.body.toString(), pm.request.body.urlencoded.get('a'));
