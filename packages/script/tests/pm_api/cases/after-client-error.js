pm.test('client error', () => pm.response.to.be.clientError);
pm.test('error', () => pm.response.to.be.error);
pm.test('not found', () => pm.response.to.be.notFound);
pm.test('not a server error', () => pm.response.to.not.be.serverError);
pm.test('ok', () => pm.response.to.be.ok);
pm.test('forbidden', () => pm.response.to.be.forbidden);
pm.test('bad request', () => pm.response.to.be.badRequest);
pm.test('body', () => pm.response.to.have.jsonBody('error', 'no such order'));
