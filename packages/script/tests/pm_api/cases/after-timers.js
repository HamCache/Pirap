const seen = [];
setTimeout(() => seen.push('second'), 20);
setTimeout(() => seen.push('first'), 5);
const never = setTimeout(() => seen.push('never'), 10);
clearTimeout(never);
let ticks = 0;
const beat = setInterval(() => {
  ticks += 1;
  if (ticks === 3) clearInterval(beat);
}, 2);
setImmediate(() => seen.push('now'));
Promise.resolve().then(() => seen.push('promise'));
seen.push('sync');
setTimeout(() => {
  pm.test('order', () => pm.expect(seen).to.eql(['sync', 'promise', 'now', 'first', 'second']));
  pm.test('ticks', () => pm.expect(ticks).to.equal(3));
}, 60);
