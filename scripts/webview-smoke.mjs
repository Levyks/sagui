// Drives the web view in a browser: placement, sandbox, messages, scripts, Tab in
// and out of pages of the app's own and of another origin, dialogs and removal.
// Build first, with a wasm-bindgen that matches Cargo.lock:
//   cargo build --release --target wasm32-unknown-unknown -p sagui-webview --example webview_smoke
//   wasm-bindgen --target web --no-typescript --out-dir target/web-tools/webview/pkg
//       target/wasm32-unknown-unknown/release/examples/webview_smoke.wasm
//   node scripts/webview-smoke.mjs [--browser=chrome|firefox]
import {writeFile, mkdir} from 'node:fs/promises';
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const browser = process.argv.find(a => a.startsWith('--browser='))?.split('=')[1] ?? 'chrome';
const app = 'target/web-tools/webview';
const framed = 'target/web-tools/webview-other';
await mkdir(app, {recursive: true});
await mkdir(framed, {recursive: true});
await writeFile(`${app}/index.html`, `<!doctype html><meta charset="utf-8">
<style>body{margin:30px}</style><div id="sagui-root"></div>
<script type="module">import init from './pkg/webview_smoke.js'; init();</script>`);
await writeFile(`${framed}/framed.html`, `<!doctype html><meta charset="utf-8">
<body style="margin:0;background:#fff7d6;font:14px sans-serif">
<button id="one">one</button> <input id="two">
<script>
const say = t => parent.postMessage(t, '*');
addEventListener('focusin', e => say('focus ' + e.target.id));
addEventListener('click', e => say('click ' + e.target.id));
say('ready' + location.search);
</script>`);

const other = await serve(framed);
const server = await serve(app);
const page = await open(browser, {width: 900, height: 700});
const wait = ms => new Promise(r => setTimeout(r, ms));
let checks = 0;
const check = (value, what) => {
    assert.ok(value, what + ' ' + page.errors.join('; '));
    checks++;
};
const log = () => page.eval('window.smokeLog || []');
const said = async (line, times = 1) => {
    for (let i = 0; i < 100; i++) {
        if ((await log()).filter(l => l === line).length >= times) return check(true);
        await wait(100);
    }
    assert.fail(`not said: ${line} (got ${JSON.stringify(await log())}) ${page.errors.join('; ')}`);
};
const frames = () => page.eval(`[...document.querySelectorAll('#sagui-root iframe')].map(f => {
    const r = f.getBoundingClientRect(), c = document.querySelector('canvas').getBoundingClientRect();
    return {x: r.x - c.x, y: r.y - c.y, w: r.width, h: r.height, sandbox: f.getAttribute('sandbox'),
        referrer: f.getAttribute('referrerpolicy'), visible: getComputedStyle(f).visibility === 'visible',
        clip: f.parentElement.style.clipPath, focused: document.activeElement === f};
}).sort((a, b) => a.y - b.y)`);
const focused = async () => (await frames()).findIndex(f => f.focused);
const until = async (test, what) => {
    for (let i = 0; i < 50; i++) {
        if (await test()) return check(true);
        await wait(100);
    }
    assert.fail(`timed out: ${what} ${JSON.stringify(await frames())} ${JSON.stringify(await log())} ${page.errors.join('; ')}`);
};

try {
    await page.goto(`${server.url}/?other=${encodeURIComponent(other.url)}`);
    const crossLine = text => `cross|${other.url}/|${text}`;
    await said(crossLine('ready'));
    await said('own|about:blank|own ready CSS1Compat');
    await until(async () => (await frames()).every(f => f.visible), 'both shown');
    let [cross, own] = await frames();
    check(cross.x === 12 && cross.y === 92 && cross.w === 496 && cross.h === 156, 'placed ' + JSON.stringify(cross));
    check(own.y === 260 && own.h === 76, 'second placed ' + JSON.stringify(own));
    check(cross.sandbox.includes('allow-same-origin') && !cross.sandbox.includes('top-navigation'), cross.sandbox);
    check(!own.sandbox.includes('allow-same-origin'), own.sandbox);
    check(cross.referrer === 'strict-origin-when-cross-origin', cross.referrer);
    check(cross.clip.startsWith('path('), 'clip ' + cross.clip);

    const [left, top] = await page.eval(`(() => { const r = document.querySelector('canvas').getBoundingClientRect(); return [r.x, r.y]; })()`);
    const click = async (x, y) => { await page.click(left + x, top + y); await wait(250); };
    const key = async chord => { await page.key(chord); await wait(250); };

    await click(30, 102);
    await said(crossLine('click one'));
    await click(300, 320);
    await said('own|about:blank|own mousedown');
    await click(255, 26);
    await said('own|about:blank|script ran');

    // Tab: field, into the first page, through it, out to the second, out to the button.
    await click(100, 66);
    await key('Tab');
    await until(async () => await focused() === 0, 'Tab into the first page');
    const before = (await log()).length;
    for (let i = 0; i < 4 && await focused() === 0; i++) await key('Tab');
    await until(async () => await focused() === 1, 'Tab out of a cross-origin page into the next');
    const passed = (await log()).slice(before);
    // The page remembers the button clicked above, so Tab goes on from there.
    check(passed.includes(crossLine('focus two')), 'walked the page ' + passed);
    for (let i = 0; i < 3 && await focused() === 1; i++) await key('Tab');
    check(await focused() === -1, 'left the second page');
    await key('Enter');
    await said('after');
    await key('Shift+Tab');
    await until(async () => await focused() === 1, 'Shift+Tab back into the second page');
    for (let i = 0; i < 3 && await focused() === 1; i++) await key('Shift+Tab');
    await until(async () => await focused() === 0, 'Shift+Tab on into the first page');

    // A click beside the page takes the keyboard back, and it stays back.
    await click(30, 102);
    await until(async () => await focused() === 0, 'a click focuses the page');
    await click(300, 66);
    await wait(500);
    check(await focused() === -1, 'a click beside the page leaves it');

    // What is drawn over a page is cut out of it.
    await page.move(left + 30, top + 362);
    await until(async () => ((await frames())[1].clip.match(/M/g) || []).length > 1, 'a tooltip cuts a hole');
    const under = await page.eval(`(() => {
        const [x, y, w, h] = [...document.querySelectorAll('#sagui-root iframe')]
            .map(f => f.getBoundingClientRect()).sort((a, b) => a.y - b.y)
            .map(r => [r.x, r.y, r.width, r.height])[1];
        const found = new Set();
        for (let i = 0; i < w; i += 4) for (let j = 0; j < h; j += 4) found.add(document.elementFromPoint(x + i, y + j)?.tagName);
        return [...found];
    })()`);
    check(under.includes('CANVAS') && under.includes('IFRAME'), 'the hole lets the canvas through ' + under);
    // A picture to look at; Chrome only.
    await page.page?.screenshot({path: `${app}/tooltip.png`});
    await page.move(left + 500, top + 66);
    await until(async () => ((await frames())[1].clip.match(/M/g) || []).length === 1, 'and closes it');

    await click(55, 26);
    await until(async () => (await frames()).every(f => !f.visible), 'a dialog hides the pages');
    await key('Escape');
    await until(async () => (await frames()).every(f => f.visible), 'and they come back');

    await click(155, 26);
    await said(crossLine('ready?second'));
    await click(355, 26);
    await said(crossLine('ready?second'), 2);
    await click(455, 26);
    await until(async () => (await frames()).length === 1, 'a removed view takes its iframe');
    check(page.errors.length === 0, 'errors');

    // An address that runs as whoever wrote the iframe must not get at the app.
    await page.goto(`${server.url}/?url=${encodeURIComponent("javascript:void(parent.document.title='stolen')")}`);
    await until(async () => (await frames()).length === 2, 'both again');
    await wait(500);
    check(await page.eval('document.title') !== 'stolen', 'a javascript address got at the app');
    check(!(await frames())[0].sandbox.includes('allow-same-origin'), 'it has no origin');
    console.log(`webview smoke passed on ${page.name}: ${checks} checks`);
} finally {
    await page.close();
    server.close();
    other.close();
}
