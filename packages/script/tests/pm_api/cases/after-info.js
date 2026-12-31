console.log(pm.info.eventName, pm.info.requestName, pm.info.iteration, pm.info.iterationCount);
console.log(pm.execution.location.join('/'), pm.execution.location.current);
pm.test('id', () => pm.expect(pm.info.requestId).to.be.a('string').that.is.not.empty);
pm.execution.setNextRequest('Next one');
