console.log(pm.cookies.get('session'), pm.cookies.get('theme'), pm.cookies.get('none'));
console.log(pm.cookies.has('session'), pm.cookies.has('none'), pm.cookies.count());
pm.test('as an object', () => pm.expect(pm.cookies.toObject()).to.eql({ session: 's-1', theme: 'dark' }));
