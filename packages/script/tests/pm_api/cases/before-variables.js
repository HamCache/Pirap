pm.variables.set('run_only', 'r');
pm.request.headers.add({ key: 'X-Run', value: '{{run_only}}' });
pm.environment.set('token', 'renewed');
pm.request.headers.add({ key: 'X-Token', value: '{{token}}' });
