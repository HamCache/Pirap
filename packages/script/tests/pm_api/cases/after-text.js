pm.test('text', () => pm.response.to.have.body('สวัสดี world'));
pm.test('includes', () => pm.expect(pm.response.text()).to.include('world'));
pm.test('is json', () => pm.response.to.be.json);
pm.test('reads json', () => {
  pm.response.json();
});
console.log(pm.response.text());
