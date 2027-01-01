const { id, paid, note, items } = pm.response.json();
pm.environment.set('id', id);
pm.globals.set('paid', paid);
pm.collectionVariables.set('note', note);
pm.variables.set('items', items);
// next script
pm.test('the number', () => pm.expect(pm.environment.get('id')).to.equal(7));
pm.test('the flag', () => pm.expect(pm.globals.get('paid')).to.be.false);
pm.test('nothing', () => pm.expect(pm.collectionVariables.get('note')).to.be.null);
pm.test('the list', () => pm.expect(pm.variables.get('items')).to.have.lengthOf(2));
