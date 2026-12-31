pm.test('before', () => {});
console.log('one');
setTimeout(() => pm.test('from a timer', () => {}), 1);
null.boom;
pm.test('after', () => {});
