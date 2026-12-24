// Opens every page in a real browser, wide and narrow, and fails when one logs
// an error, scrolls sideways, or has a demo that does not start.
//   node scripts/check.mjs [http://localhost:4321/] [--shots folder path...]
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { launch } from './browser.mjs';

const args = process.argv.slice(2);
const shots = args.indexOf('--shots');
const folder = shots >= 0 ? args[shots + 1] : null;
let paths = shots >= 0 ? args.slice(shots + 2) : [];
const root = args[0]?.startsWith('http') ? args[0] : 'http://localhost:4321/';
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
let failed = 0;
try {
  if (!paths.length) {
    const index = await (await fetch(new URL('search.json', root))).json();
    const home = new URL(root).pathname;
    paths = [...new Set(['', 'components/', 'showcase/', 'performance/', ...index.map((e) => e.href.split('#')[0].slice(home.length))])];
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
} finally {
  await browser.close();
}
console.log(failed ? `${failed} pages with problems` : `${paths.length} pages are fine, wide and on a phone`);
process.exit(failed ? 1 : 0);
