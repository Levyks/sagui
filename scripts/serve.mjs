// A static server for one directory, on the loopback interface only.
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve, extname, sep} from 'node:path';

const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm',
    '.css': 'text/css', '.ttf': 'font/ttf'};

export async function serve(directory, port = 0) {
    const root = resolve(directory);
    const server = createServer(async (req, res) => {
        try {
            const path = req.url.split('?')[0];
            const name = resolve(root, '.' + (path.endsWith('/') ? path + 'index.html' : path));
            if (!name.startsWith(root + sep)) throw Error();
            const data = await readFile(name);
            res.setHeader('Content-Type', TYPES[extname(name)] || 'application/octet-stream');
            res.end(data);
        } catch { res.writeHead(404); res.end(); }
    });
    await new Promise(done => server.listen(port, '127.0.0.1', done));
    return {url: 'http://127.0.0.1:' + server.address().port, close: () => server.close()};
}
