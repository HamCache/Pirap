const values = { number: 5, zero: 0, yes: true, no: false, nothing: null, list: [1, 'b'], object: { a: { b: 1 } }, empty: '' };
for (const [name, value] of Object.entries(values)) {
  pm.environment.set(name, value);
  const back = pm.environment.get(name);
  console.log(name, typeof back, JSON.stringify(back), pm.environment.has(name));
}
console.log(pm.environment.get('number') + 1, pm.environment.get('object').a.b);
console.log(pm.variables.replaceIn('{{number}} {{no}} {{list}} {{object}} {{nothing}} {{empty}}|'));
pm.environment.set('typed', '12', 'number');
console.log(typeof pm.environment.get('typed'));
