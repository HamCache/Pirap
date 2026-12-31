const base = `http://${pm.environment.get('host')}`;
pm.sendRequest(`${base}/baked`, function (error, response, history) {
  console.log(arguments.length, Object.keys(history), history.cookies.count());
  console.log(history.cookies.get('spaced'), history.cookies.has('thai'), history.cookies.one('spaced').value);
  console.log(pm.cookies.has('spaced'));
});
