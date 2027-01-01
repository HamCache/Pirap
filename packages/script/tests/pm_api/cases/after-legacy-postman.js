postman.setEnvironmentVariable('number', 5);
postman.setGlobalVariable('flag', true);
console.log(postman.getEnvironmentVariable('number'), typeof postman.getEnvironmentVariable('number'), environment.number);
console.log(postman.getGlobalVariable('flag'), globals.flag, environment.token, globals.only_global);
postman.clearEnvironmentVariable('token');
console.log(postman.getEnvironmentVariable('token'), environment.token);
console.log(postman.getResponseHeader('x-trace'), postman.getResponseHeader('none'));
postman.setNextRequest('Next one');
postman.clearGlobalVariables();
