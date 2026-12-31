console.log(pm.response.contentInfo());
const base = `http://${pm.environment.get('host')}`;
for (const path of ['report', 'encoded', 'image', 'vendor', 'odd', 'bare', 'latin', 'script']) {
  pm.sendRequest(`${base}/${path}`, (error, response) => pm.test(path, () => { throw new Error(JSON.stringify(response.contentInfo())); }));
}
