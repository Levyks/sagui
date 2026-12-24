// Opens every page in a real browser, wide and narrow, and fails when one logs
// an error, scrolls sideways, or has a demo that does not start.
//   node scripts/check.mjs [http://localhost:4321/] [--shots folder path...]
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const shots = args.indexOf('--shots');
const folder = shots >= 0 ? args[shots + 1] : null;
const only = shots >= 0 ? args.slice(shots + 2) : [];
const root = args[0]?.startsWith('http') ? args[0] : 'http://localhost:4321/';

const browser = [
  process.env.BROWSER_PATH,
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  '/usr/bin/google-chrome', '/usr/bin/chromium',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
].find((p) => p && existsSync(p));
if (!browser) throw new Error('no browser found: set BROWSER_PATH');

const profile = await mkdtemp(join(tmpdir(), 'sagui-site-'));
const child = spawn(browser, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', 'about:blank']);
const address = await new Promise((done, fail) => {
  let log = '';
  child.stderr.on('data', (d) => {
    const found = (log += d).match(/ws:\/\/\S+/);
    if (found) done(found[0]);
  });
  child.on('exit', () => fail(new Error(log)));
});

const socket = new WebSocket(address);
await new Promise((done) => (socket.onopen = done));
let last = 0;
const waiting = new Map();
let problems = [];
socket.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id) return waiting.get(m.id)?.(m);
  if (m.method === 'Runtime.exceptionThrown') problems.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') problems.push(m.params.args.map((a) => a.value ?? a.description).join(' '));
  if (m.method === 'Network.responseReceived' && m.params.response.status >= 400) problems.push(`${m.params.response.status} ${m.params.response.url}`);
};
const send = (method, params = {}, sessionId) => new Promise((done, fail) => {
  const id = ++last;
  waiting.set(id, (m) => (m.error ? fail(new Error(`${method}: ${m.error.message}`)) : done(m.result)));
  socket.send(JSON.stringify({ id, method, params, sessionId }));
});
const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
const tab = (method, params) => send(method, params, sessionId);
await Promise.all(['Page', 'Runtime', 'Network'].map((d) => tab(`${d}.enable`)));
const run = async (expression) => {
  const { result, exceptionDetails } = await tab('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
  return result.value;
};

const visit = `(async () => {
  const pause = (ms) => new Promise((r) => setTimeout(r, ms));
  const stuck = [];
  for (const demo of [...document.querySelectorAll('[data-live]')].filter((d) => d.clientWidth)) {
    demo.scrollIntoView({ block: 'center', behavior: 'instant' });
    for (let i = 0; i < 200 && !['live', 'failed'].includes(demo.dataset.state); i++) await pause(50);
    if (demo.dataset.state !== 'live') stuck.push(demo.dataset.live);
  }
  scrollTo({ top: 0, behavior: 'instant' });
  await pause(100);
  const page = document.documentElement;
  return { stuck, wide: page.scrollWidth - page.clientWidth };
})()`;

async function open(path) {
  await tab('Page.navigate', { url: new URL(path, root).href });
  for (let i = 0; i < 200; i++) {
    if (await run(`document.readyState === 'complete' && location.href !== 'about:blank'`).catch(() => false)) break;
    await new Promise((r) => setTimeout(r, 50));
  }
}
await open('');
const home = new URL(root).pathname;
let paths = only;
if (!paths.length) {
  const index = await run(`fetch('search.json').then((r) => r.json())`);
  paths = ['', 'components/', 'showcase/', 'performance/', ...new Set(index.map((e) => e.href.split('#')[0].slice(home.length)))];
}

let failed = 0;
for (const [name, width, height] of [['wide', 1360, 900], ['phone', 390, 844]]) {
  await tab('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: name === 'phone' });
  for (const path of [...new Set(paths)]) {
    problems = [];
    await open(path);
    const { stuck, wide } = await run(visit);
    if (wide > 0) problems.push(`scrolls ${wide}px sideways`);
    if (stuck.length) problems.push(`did not start: ${stuck.join(', ')}`);
    if (problems.length) (failed++, console.log(`${name} /${path}\n  ${problems.join('\n  ')}`));
    if (folder) {
      await mkdir(folder, { recursive: true });
      const { data } = await tab('Page.captureScreenshot', { captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: Math.min(await run('document.documentElement.scrollHeight'), 5000), scale: 1 } });
      await writeFile(join(folder, `${name}-${path.replaceAll('/', '_') || 'home'}.png`), Buffer.from(data, 'base64'));
    }
  }
}
console.log(failed ? `${failed} pages with problems` : `${new Set(paths).size} pages are fine, wide and on a phone`);
await send('Browser.close').catch(() => {});
await new Promise((done) => (child.exitCode === null ? child.on('exit', done) : done()));
await rm(profile, { recursive: true, force: true, maxRetries: 5 }).catch(() => {});
process.exit(failed ? 1 : 0);
