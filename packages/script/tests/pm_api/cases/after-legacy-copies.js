pm.environment.set('token', 'changed');
pm.environment.set('new', 1);
pm.environment.unset('nested');
pm.globals.set('only_global', 'changed');
console.log(environment.token, environment.new, environment.nested, globals.only_global);
postman.setEnvironmentVariable('token', 'again');
console.log(environment.token, pm.environment.get('token'));
