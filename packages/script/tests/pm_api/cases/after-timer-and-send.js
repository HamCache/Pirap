const base = `http://${pm.environment.get('host')}`;
let turns = 0;
let isAnswered = false;
const spin = () => {
  turns += 1;
  if (!isAnswered && turns < 100000) setTimeout(spin, 0);
};
spin();
pm.sendRequest(`${base}/echo`, (error, response) => {
  isAnswered = true;
  pm.test('the answer comes while a timer is always due', () => pm.expect(response.code).to.equal(200));
  console.log(turns < 100000);
});
