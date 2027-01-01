setTimeout(() => {
  throw new TypeError('from a timer');
}, 1);
setTimeout(() => pm.test('goes on', () => {}), 10);
