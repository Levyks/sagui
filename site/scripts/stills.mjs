// Photographs every demo, light and dark, for the component overview, where
// running them all at once would be too much.
import { createServer } from 'node:http';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './browser.mjs';

const site = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const files = {
  '/demos.js': ['public/live/demos.js', 'text/javascript'],
  '/demos_bg.wasm': ['public/live/demos_bg.wasm', 'application/wasm'],
  '/inter.woff2': ['node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2', 'font/woff2'],
};
const page = `<!doctype html><style>
  @font-face { font-family: 'Inter Variable'; src: url(inter.woff2); font-weight: 100 900; }
  body { margin: 0 } #demo, canvas { display: block; width: 100vw !important; height: 100vh !important; outline: none }
</style><div id="demo"></div>`;

export async function drawStills() {
  const out = join(site, 'public/stills');
  await mkdir(out, { recursive: true });
  const server = createServer(async (request, response) => {
    const file = files[new URL(request.url, 'http://x').pathname];
    if (request.url === '/favicon.ico') return response.writeHead(204).end();
    response.writeHead(200, { 'Content-Type': file?.[1] ?? 'text/html' });
    response.end(file ? await readFile(join(site, file[0])) : page);
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  // Not only emulated: the frame of a web page is a process of its own, which does
  // not hear of that.
  const browser = await launch({ scale: 2 });
  try {
    const lines = (await readFile(join(site, 'demos/sizes.txt'), 'utf8')).trim().split('\n').map((l) => l.trim().split(/\s+/));
    const jobs = lines.flatMap(([id, width, height]) => [false, true].map((dark) => ({ id, width: +width, height: +height, dark })));
    await browser.each(jobs, async (tab, { id, width, height, dark }) => {
      await tab.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 2, mobile: false });
      await tab.open(`http://127.0.0.1:${server.address().port}/`);
      const started = await tab.run(`(async () => {
        await Promise.all([400, 600].map((w) => document.fonts.load(w + ' 14px "Inter Variable"')));
        const js = await import('/demos.js');
        await js.default();
        const known = js.start('${id}', 'demo', ${dark});
        // Long enough for what opens at the start to finish opening.
        await new Promise((r) => setTimeout(r, 450));
        return known;
      })()`);
      if (!started || tab.problems.length) throw new Error(`${id}: ${tab.problems.join('\n') || 'is in sizes.txt but is not a demo'}`);
      const { data } = await tab.send('Page.captureScreenshot', {});
      await writeFile(join(out, `${id}-${dark ? 'dark' : 'light'}.png`), Buffer.from(data, 'base64'));
    });
  } finally {
    await browser.close();
    server.close();
  }
}
