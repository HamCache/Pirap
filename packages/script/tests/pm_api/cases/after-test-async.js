const pause = (time) => new Promise((resolve) => setTimeout(resolve, time));
pm.test('waits', async () => {
  await pause(5);
  pm.expect(1).to.equal(1);
});
pm.test('fails after a wait', async () => {
  await pause(1);
  pm.expect(1).to.equal(2);
});
pm.test('never done', (done) => {});
setTimeout(() => {}, 10);
