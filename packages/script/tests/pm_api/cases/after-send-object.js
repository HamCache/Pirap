const base = `http://${pm.environment.get('host')}`;
pm.sendRequest(
  {
    url: `${base}/echo?a=1`,
    method: 'POST',
    header: { 'X-One': '1', 'Content-Type': 'application/json' },
    body: { mode: 'raw', raw: JSON.stringify({ x: 1 }) },
  },
  (error, response) => {
    const seen = response.json();
    console.log(seen.method, seen.url, seen.headers['x-one'], seen.headers['content-type'], seen.body);
    pm.sendRequest(
      {
        url: `${base}/echo`,
        method: 'PUT',
        header: [{ key: 'X-List', value: 'l' }, 'X-Line: line'],
        body: { mode: 'urlencoded', urlencoded: [{ key: 'a', value: '1 2' }, { key: 'b', value: 'ก' }, { key: 'off', value: 'x', disabled: true }] },
      },
      (_, next) => {
        const second = next.json();
        console.log(second.method, second.headers['x-list'], second.headers['x-line'], second.headers['content-type'], second.body);
      },
    );
  },
);
