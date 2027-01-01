const jar = pm.cookies.jar();
const url = `http://${pm.environment.get('host')}/cookies`;
jar.get(url, 'session', (error, value) => {
  console.log('get', error, value);
  jar.set(url, 'made', 'here', (error) => {
    console.log('set', error);
    jar.getAll(url, (error, cookies) => {
      console.log('all', error, cookies.count(), cookies.get('made'));
      jar.unset(url, 'theme', (error) => {
        jar.get(url, 'theme', (error, value) => {
          console.log('unset', value);
          jar.clear(url, () => jar.getAll(url, (error, cookies) => console.log('clear', cookies.count())));
        });
      });
    });
  });
});
