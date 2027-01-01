console.log(pm.cookies.get('spaced'), pm.cookies.get('thai'), pm.cookies.get('broken'), pm.cookies.get('plus'));
console.log(pm.cookies.toObject());
console.log(pm.cookies.one('spaced').value, pm.cookies.has('spaced', 'a b'), pm.cookies.has('spaced', 'a%20b'));
const jar = pm.cookies.jar();
jar.get(`http://${pm.environment.get('host')}/baked`, 'spaced', (error, value) => console.log(error, value));
