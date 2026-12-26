// Checks the built site: that no link leads nowhere, and in a real browser, wide and
// narrow, that no page logs an error, scrolls sideways or has a demo that does not start.
// Then that a tree and the theme behave, and that a finger does what it should on a
// phone: see behaviour.mjs and fingers.mjs.
//   node scripts/check.mjs                          dist, served here
//   node scripts/check.mjs http://localhost:4321/   a running server, without the links
//   ... [--shots folder path...]                    also keeps pictures of those pages
import { existsSync } from 'node:fs';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { dirname, extname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { behaviour } from './behaviour.mjs';
import { fingers } from './fingers.mjs';
import { launch } from './browser.mjs';

const site = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dist = join(site, 'dist');
const args = process.argv.slice(2);
const shots = args.indexOf('--shots');
const folder = shots >= 0 ? args[shots + 1] : null;
let paths = shots >= 0 ? args.slice(shots + 2) : [];
let root = args[0]?.startsWith('http') ? args[0] : null;
let failed = 0;
let server;

/** The folder the site was built for, such as `/sagui/`. */
const base = async () => (await readFile(join(dist, 'index.html'), 'utf8')).match(/class="home" href="([^"]*)"/)[1].replace(/\/?$/, '/');
const inDist = (path, at) => {
  const file = resolve(dist, './' + decodeURIComponent(path.slice(at.length)));
  if (!path.startsWith(at) && path + '/' !== at) return null;
  if (file !== dist && !file.startsWith(dist + sep)) return null;
  return extname(file) ? file : join(file, 'index.html');
};

async function links(at) {
  const pages = new Map();
  for (const entry of await readdir(dist, { recursive: true })) {
    if (entry.endsWith('.html')) pages.set(join(dist, entry), await readFile(join(dist, entry), 'utf8'));
  }
  const wrong = new Set();
  let count = 0;
  for (const [page, text] of pages) {
    const from = page.slice(dist.length + 1).replaceAll(sep, '/');
    for (const [, found] of text.matchAll(/(?:href|src)="([^"]+)"/g)) {
      const url = found.replaceAll('&amp;', '&');
      const ours = url.match(/^https:\/\/github\.com\/Levyks\/sagui\/(?:blob|tree)\/main\/([^#]*)/);
      if (/^[a-z]+:/.test(url) && !ours) continue;
      count++;
      const [path, anchor] = url.split('#');
      const file = ours ? join(site, '..', ours[1]) : path ? inDist(path, at) : page;
      if (!file || !existsSync(file)) wrong.add(`${from}: ${url} leads nowhere`);
      else if (!ours && anchor && !pages.get(file)?.includes(`id="${anchor}"`)) wrong.add(`${from}: ${url} has no such heading`);
    }
  }
  for (const line of wrong) console.log(line);
  failed += wrong.size;
  console.log(`${count} links on ${pages.size} pages, ${wrong.size} wrong`);
}

if (!root) {
  const at = await base();
  await links(at);
  const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' };
  server = createServer(async (request, response) => {
    const file = inDist(new URL(request.url, 'http://x').pathname, at);
    if (!file || !existsSync(file)) return response.writeHead(404).end();
    response.writeHead(200, { 'Content-Type': types[extname(file)] ?? 'application/octet-stream' });
    response.end(await readFile(file));
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  root = `http://127.0.0.1:${server.address().port}${at}`;
}
if (folder) await mkdir(folder, { recursive: true });

const visit = `(async () => {
  const pause = (ms) => new Promise((r) => setTimeout(r, ms));
  const stuck = [];
  for (const demo of [...document.querySelectorAll('[data-live]')].filter((d) => d.clientWidth)) {
    demo.scrollIntoView({ block: 'center', behavior: 'instant' });
    for (let i = 0; i < 400 && !['live', 'failed'].includes(demo.dataset.state); i++) await pause(25);
    if (demo.dataset.state !== 'live') stuck.push(demo.dataset.live);
  }
  scrollTo({ top: 0, behavior: 'instant' });
  await pause(50);
  const page = document.documentElement;
  return { stuck, wide: page.scrollWidth - page.clientWidth };
})()`;

const browser = await launch();
try {
  if (!paths.length) {
    const index = await (await fetch(new URL('search.json', root))).json();
    const home = new URL(root).pathname;
    paths = [...new Set(['', 'components/', 'showcase/', 'inspector/', 'performance/', ...index.map((e) => e.href.split('#')[0].slice(home.length))])];
  }
  const sizes = [['wide', 1360, 900], ['phone', 390, 844]];
  const jobs = sizes.flatMap((size) => paths.map((path) => [path, ...size]));
  await browser.each(jobs, async (tab, [path, name, width, height]) => {
    await tab.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: name === 'phone' });
    await tab.open(new URL(path, root).href);
    const { stuck, wide } = await tab.run(visit);
    const problems = [...tab.problems];
    if (wide > 0) problems.push(`scrolls ${wide}px sideways`);
    if (stuck.length) problems.push(`did not start: ${stuck.join(', ')}`);
    if (problems.length) (failed++, console.log(`${name} /${path}\n  ${problems.join('\n  ')}`));
    if (folder) {
      const tall = Math.min(await tab.run('document.documentElement.scrollHeight'), 5000);
      const { data } = await tab.send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: tall, scale: 1 } });
      await writeFile(join(folder, `${name}-${path.replaceAll('/', '_') || 'home'}.png`), Buffer.from(data, 'base64'));
    }
  });
  if (!folder) {
    await browser.each([1, 1.25], async (tab, scale) => {
      const problems = await behaviour(tab, root, scale);
      for (const problem of problems) (failed++, console.log(`tree: ${problem}`));
      if (!problems.length) console.log(`a tree and the theme behave at ${scale * 100}%`);
    });
    await browser.each([0], async (tab) => {
      const problems = await fingers(tab, root);
      for (const problem of problems) (failed++, console.log(`finger: ${problem}`));
      if (!problems.length) console.log('a finger scrolls the menu and drags what can be dragged');
    });
  }
} finally {
  await browser.close();
  server?.close();
}
console.log(failed ? `${failed} problems` : `${paths.length} pages are fine, wide and on a phone`);
process.exit(failed ? 1 : 0);
