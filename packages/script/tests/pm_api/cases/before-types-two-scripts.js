const values = { number: 5, no: false, nothing: null, list: [1, { a: 2 }], object: { a: null }, big: 1e21, date: new Date(0), text: '5', empty: '' };
for (const [name, value] of Object.entries(values)) {
  pm.environment.set(name, value);
  pm.collectionVariables.set(`collection_${name}`, value);
  pm.globals.set(`global_${name}`, value);
  pm.variables.set(`run_${name}`, value);
}
pm.environment.set('replaced', 1);
pm.environment.set('replaced', 'text');
pm.environment.set('gone', 1);
pm.environment.unset('gone');
// next script
for (const name of ['number', 'no', 'nothing', 'list', 'object', 'big', 'date', 'text', 'empty']) {
  for (const value of [
    pm.environment.get(name),
    pm.collectionVariables.get(`collection_${name}`),
    pm.globals.get(`global_${name}`),
    pm.variables.get(`run_${name}`),
  ]) {
    console.log(name, typeof value, Array.isArray(value), value);
  }
}
console.log(pm.environment.has('nothing'), pm.environment.has('gone'), typeof pm.environment.get('replaced'));
if (pm.environment.get('no')) console.log('a false value must stay false');
pm.request.headers.add({ key: 'X-Values', value: '{{number}} {{no}} {{big}} {{text}} {{global_number}} {{run_number}}' });
