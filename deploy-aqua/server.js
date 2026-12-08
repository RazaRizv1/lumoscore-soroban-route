// Local page for RAZA to deploy the LumosCore swap contract with his own wallet (Varial). Serves the page, the SDK
// bundle and the tested wasm; POST /done saves the result to deployed.json so the next step can read it.
const http = require('http'), fs = require('fs'), path = require('path');
const ROOT = __dirname, PORT = 8173;
const FILES = {
  '/': [path.join(ROOT, 'index.html'), 'text/html; charset=utf-8'],
  '/sdk.js': [path.join(ROOT, '../research/node_modules/@stellar/stellar-sdk/dist/stellar-sdk.min.js'), 'application/javascript'],
  '/route.wasm': [path.join(ROOT, '../contract-aqua/lumoscore_aqua_route.opt.wasm'), 'application/wasm'],
};
http.createServer((req, res) => {
  if (req.method === 'POST' && req.url === '/done') {
    let b = ''; req.on('data', (c) => (b += c)).on('end', () => {
      fs.writeFileSync(path.join(ROOT, 'deployed.json'), b); res.end('ok'); console.log('DEPLOYED', b);
    });
    return;
  }
  const f = FILES[req.url.split('?')[0]];
  if (!f) { res.statusCode = 404; return res.end('not found'); }
  res.setHeader('Content-Type', f[1]); res.setHeader('Cache-Control', 'no-store');
  fs.createReadStream(f[0]).pipe(res);
}).listen(PORT, () => console.log('http://localhost:' + PORT + '/'));
