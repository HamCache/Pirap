pm.test('server error', () => pm.response.to.be.serverError);
pm.test('is json', () => pm.response.to.be.json);
pm.test('body text', () => pm.response.to.have.body('it broke'));
pm.test('unauthorized', () => pm.response.to.be.unauthorized);
