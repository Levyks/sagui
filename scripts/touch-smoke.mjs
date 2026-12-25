// A finger on text in the browser build: holding a word selects it, its handles
// change the selection, and the bar cuts it.
// Stage the `web_fields` example and its page in target/web-tools/fields as for
// ime-smoke.mjs, then:
//   node scripts/touch-smoke.mjs [directory] [--shots=folder]
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const directory = process.argv.slice(2).find(a => !a.startsWith('--')) ?? 'target/web-tools/fields';
const shots = process.argv.find(a => a.startsWith('--shots='))?.split('=')[1];
if (shots) await mkdir(shots, {recursive: true});
const canvas = 'document.querySelector("#sagui-root canvas")';
const wait = ms => new Promise(r => setTimeout(r, ms));
// Canvas coordinates in the page of the example, see ime-smoke.mjs.
const NAME = [150, 32];

const server = await serve(directory);
const page = await open('chrome', {width: 500, height: 900, touch: true, deviceScaleFactor: 2});
try {
    await page.goto(server.url + '/index.html');
    for (let i = 0; i < 100 && !await page.eval(`!!${canvas} && !!document.getElementById('values').textContent`); i++) await wait(100);
    await wait(300);
    const [left, top] = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
    const touch = async (type, x, y) => {
        const points = type === 'touchEnd' ? [] : [{x: left + x, y: top + y}];
        await page.cdp('Input.dispatchTouchEvent', {type, touchPoints: points});
    };
    const hold = async (x, y) => {
        await touch('touchStart', x, y);
        await wait(800);
        await touch('touchEnd');
        await wait(200);
    };
    const drag = async (from, to) => {
        await touch('touchStart', ...from);
        for (let i = 1; i <= 8; i++) {
            await touch('touchMove', from[0] + (to[0] - from[0]) * i / 8, from[1] + (to[1] - from[1]) * i / 8);
            await wait(20);
        }
        await touch('touchEnd');
        await wait(200);
    };
    const shot = async name => { if (shots) await page.page.screenshot({path: `${shots}/${name}.png`}); };
    const type = async text => { await page.cdp('Input.insertText', {text}); await wait(150); };
    const name = async () => {
        const text = await page.eval('document.getElementById("values").textContent');
        return JSON.parse(text.split('\n').find(l => l.startsWith('name=')).slice(5));
    };

    await page.tap(left + NAME[0], top + NAME[1]);
    await wait(200);
    await page.key('Control+a');
    await type('one two three');
    assert.equal(await name(), 'one two three');

    await hold(20, NAME[1]);
    await shot('held');
    await type('ONE');
    assert.equal(await name(), 'ONE two three', 'holding selects one word');

    // The later handle hangs to the right below the end of the selection.
    await hold(20, NAME[1]);
    const [, , end] = await page.eval('(t => [t.value, t.selectionStart, t.selectionEnd])(document.activeElement)');
    assert.equal(end, 3);
    let grip;
    for (let x = 30; x < 80 && !grip; x += 4) {
        await drag([x, NAME[1] + 20], [400, NAME[1] + 20]);
        const [, from, to] = await page.eval('(t => [t.value, t.selectionStart, t.selectionEnd])(document.activeElement)');
        if (from === 0 && to === 13) grip = x;
        else await hold(20, NAME[1]);
    }
    assert(grip, 'a handle moves the end of the selection');
    await shot('dragged');
    assert.deepEqual(page.errors, []);
    console.log(page.name, 'ok');
} finally {
    await page.close();
    server.close();
}
