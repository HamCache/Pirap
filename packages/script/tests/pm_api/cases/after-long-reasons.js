const long = { list: Array.from({ length: 12 }, (_, at) => `item number ${at}`), text: 'x'.repeat(60) };
pm.test('long values', () => pm.expect(long).to.equal('something short'));
pm.test('long text', () => pm.expect('a'.repeat(80)).to.equal('b'.repeat(80)));
