pm.test('no function');
pm.test.skip('skipped', () => pm.expect(1).to.equal(2));
pm.test('throws an error', () => {
  throw new RangeError('too far');
});
pm.test('throws a word', () => {
  throw new Error();
});
pm.test('done', (done) => setTimeout(done, 5));
pm.test('done with an error', (done) => setTimeout(() => done(new Error('late')), 1));
pm.test('done twice', (done) => {
  done();
  done(new Error('again'));
}).test('chained', () => {});
pm.test('uses an undefined name', () => nothing.at.all);
console.log(pm.test.index());
