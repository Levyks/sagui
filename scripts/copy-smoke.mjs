// Copying on a page without HTTPS, which has no `navigator.clipboard`, and in a browser
// that has one and refuses: what is copied reaches the system all the same.
// Stage the `web_fields` example and its page in target/web-tools/fields as wasm.md
// says, then:
//   node scripts/copy-smoke.mjs [--browser=chrome|firefox]
import assert from 'node:assert/strict';
import {writeFile} from 'node:fs/promises';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const browser = process.argv.find(a => a.startsWith('--browser='))?.split('=')[1] ?? 'chrome';
const directory = 'target/web-tools/fields';
const wait = ms => new Promise(r => setTimeout(r, ms));
const host = 'plain.test';
// Canvas coordinates of the example, as in ime-smoke.mjs.
const NAME = [150, 32], OTHER = [150, 76], COPY = [40, 826];

await writeFile(`${directory}/elsewhere.html`, '<!doctype html><meta charset="utf-8"><textarea autofocus></textarea>');
const server = await serve(directory);
for (const refuses of [false, true]) {
    const page = await open(browser, {width: 500, height: 900, host: refuses ? undefined : host, preload: refuses
        ? () => Object.defineProperty(navigator, 'clipboard', {value: {
            writeText: () => Promise.reject(new Error('refused')),
            readText: () => Promise.reject(new Error('refused')),
        }})
        : () => {
            // The page has listeners of its own, which must neither hear of it nor change it.
            window.heard = 0;
            for (const kind of ['copy', 'beforecopy']) document.addEventListener(kind, () => window.heard++);
            window.moved = [];
            for (const kind of ['focusin', 'focusout']) document.addEventListener(kind, () => window.moved.push(kind));
        }});
    const base = refuses ? server.url : server.url.replace('127.0.0.1', host);
    try {
        const start = async () => {
            await page.goto(`${base}/index.html`);
            for (let i = 0; i < 100 && !await page.eval(`document.getElementById('values')?.textContent.includes('name=')`); i++) await wait(100);
            await wait(300);
        };
        // What another page gets from the browser's own Paste.
        const elsewhere = async () => {
            await page.goto(`${base}/elsewhere.html`);
            await page.eval(`(document.querySelector('textarea').focus(), 0)`);
            await page.key('Control+v');
            await wait(200);
            return page.eval(`document.querySelector('textarea').value`);
        };
        const press = async ([x, y]) => {
            const [left, top] = await page.eval(`(() => {
                const r = document.querySelector('#sagui-root canvas').getBoundingClientRect(); return [r.x, r.y]; })()`);
            await page.click(left + x, top + y);
            await wait(200);
        };
        const values = () => page.eval(`document.getElementById('values').textContent.split('\\n').slice(0, 2)`);

        await start();
        if (!refuses) {
            assert.deepEqual(await page.eval(`[isSecureContext, typeof navigator.clipboard]`), [false, 'undefined'], 'a plain page');
        }

        // Ctrl+C in a field, which goes on as if nothing had happened.
        await press(NAME);
        await page.type('one two');
        await page.key('Shift+Home');
        const field = `(() => { const e = document.activeElement; return [e.tagName, e.value, e.selectionStart, e.selectionEnd]; })()`;
        await wait(200);
        const before = await page.eval(field);
        assert.equal(before[0], 'TEXTAREA');
        await page.eval('(window.moved = [], 0)');
        await page.key('Control+c');
        await wait(200);
        assert.deepEqual(await page.eval(field), before, 'the field and its selection are as before');
        if (!refuses) assert.deepEqual(await page.eval('[window.moved, window.heard]'), [[], 0], 'nothing moved, and the page heard nothing');
        await page.type('x');
        await wait(200);
        assert.deepEqual(await values(), ['name="x"', 'other=""'], 'what is typed takes the place of the selection');
        await press(OTHER);
        await page.key('Control+v');
        await wait(300);
        assert.deepEqual(await values(), ['name="x"', 'other="one two"'], 'Ctrl+V in the application');
        assert.equal(await elsewhere(), 'one two', 'Ctrl+C reaches the system');

        // A button, with the focus on the canvas and nothing selected.
        await start();
        await press(COPY);
        assert.equal(await page.eval('document.activeElement.tagName'), 'CANVAS', 'no field, so no keyboard of a phone');
        assert.equal(await elsewhere(), 'from a button', 'a button reaches the system');

        // Something newer from elsewhere is what Ctrl+V brings, not what was copied here.
        await start();
        await press(COPY);
        await page.eval(`(() => { const e = document.createElement('textarea');
            e.id = 'other'; e.value = 'newer'; document.body.append(e); e.select(); })()`);
        await page.key('Control+c');
        await wait(100);
        await press(NAME);
        await page.key('Control+v');
        await wait(300);
        assert.deepEqual(await values(), ['name="newer"', 'other=""'], 'Ctrl+V takes what is newer');
        assert.deepEqual(page.errors, []);
        console.log(`${page.name} ok: ${refuses ? 'a clipboard that refuses' : 'a page without HTTPS'}`);
    } finally {
        await page.close();
    }
}
server.close();
