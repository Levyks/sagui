// A static server for one directory, on the loopback interface only.
//
// For an application with routes, `pages` answers every path without a file
// extension with index.html, and `folder`, such as '/app/', serves the directory
// under it, writing it into the `<base href="/">` of the page. `headers` go with
// every answer.
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve, extname, sep} from 'node:path';

const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm',
    '.css': 'text/css', '.ttf': 'font/ttf'};

export async function serve(directory, port = 0, {pages = false, folder = '/', headers = {}} = {}) {
    const root = resolve(directory);
    const server = createServer(async (req, res) => {
        try {
            let path = req.url.split('?')[0];
            if (!path.startsWith(folder)) throw Error();
            path = path.slice(folder.length - 1);
            if (pages && !extname(path)) path = '/index.html';
            const name = resolve(root, '.' + (path.endsWith('/') ? path + 'index.html' : path));
            if (!name.startsWith(root + sep)) throw Error();
            let data = await readFile(name);
            if (folder !== '/' && extname(name) === '.html') {
                data = data.toString().replace('<base href="/">', `<base href="${folder}">`);
            }
            res.setHeader('Content-Type', TYPES[extname(name)] || 'application/octet-stream');
            for (const [header, value] of Object.entries(headers)) res.setHeader(header, value);
            res.end(data);
        } catch { res.writeHead(404); res.end(); }
    });
    await new Promise(done => server.listen(port, '127.0.0.1', done));
    return {url: 'http://127.0.0.1:' + server.address().port, close: () => server.close()};
}
