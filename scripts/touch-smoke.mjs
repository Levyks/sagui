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
// Of the `?touch` page, in both renderers: without a font `sw` has wider buttons.
const PICTURE = [160, 76], SHARE = [45, 164], PICK = [112, 164], ASK = [190, 164], NOTIFY = [262, 164], BLANK = [170, 500];
const FIELD = [100, 208], TOOLS = 172, CUT = 30, COPY = 89, PASTE = 153;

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
}

// What the `?touch` page shows: a picture to enlarge, the browser's services and
// one text field.
try {
    for (const touch of [true, false]) await extras(touch);
    for (const mode of ['allowed', 'refused', 'plain']) await clipboard(mode);
    console.log('pinch, services and clipboard ok');
} finally {
    server.close();
}

// The bar's Cut, Copy and Paste and the keyboard's reach the system's clipboard.
async function clipboard(mode) {
    const allowed = mode === 'allowed';
    // Without HTTPS, where the page has no `navigator.clipboard` at all.
    const host = mode === 'plain' ? 'plain.test' : undefined;
    const page = await open('chrome', {width: 500, height: 900, touch: true, deviceScaleFactor: 2, host,
        preload: mode !== 'refused' ? undefined : () => Object.defineProperty(navigator, 'clipboard', {value: {
            writeText: () => Promise.reject(new Error('refused')),
            readText: () => Promise.reject(new Error('refused')),
        }})});
    try {
        if (allowed) await page.allow(['clipboard-read', 'clipboard-write']);
        await page.goto(server.url.replace('127.0.0.1', host ?? '127.0.0.1') + '/index.html?touch');
        if (host) assert.equal(await page.eval('typeof navigator.clipboard'), 'undefined');
        for (let i = 0; i < 100 && !await page.eval('window.zoomedWidth'); i++) await wait(100);
        await wait(300);
        const [left, top] = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
        const touch = async (type, x, y) => page.cdp('Input.dispatchTouchEvent',
            {type, touchPoints: type === 'touchEnd' ? [] : [{x: left + x, y: top + y}]});
        // Holding the first word opens the bar.
        const hold = async () => {
            await touch('touchStart', 30, FIELD[1]);
            await wait(800);
            await touch('touchEnd');
            await wait(300);
        };
        const bar = async x => { await page.tap(left + x, top + TOOLS); await wait(500); };
        const name = async () => JSON.parse((await page.eval('document.getElementById("values").textContent')).slice(5));
        const system = () => page.eval('navigator.clipboard.readText()');
        const copyElsewhere = text => page.eval(`navigator.clipboard.writeText(${JSON.stringify(text)})`);
        const type = async text => { await page.cdp('Input.insertText', {text}); await wait(200); };

        await page.tap(left + FIELD[0], top + FIELD[1]);
        await wait(200);
        await type('one two');
        await hold();
        await bar(COPY);
        if (allowed) {
            assert.equal(await system(), 'one', 'Copy of the bar');
            await copyElsewhere('six');
        }
        await hold();
        await bar(PASTE);
        assert.equal(await name(), allowed ? 'six two' : 'one two', 'Paste of the bar');
        if (!allowed) {
            // The application's own clipboard still carries what it copied.
            await page.key('End');
            await page.key('Control+v');
            await wait(300);
            assert.equal(await name(), 'one twoone', 'Ctrl+V');
            return;
        }
        // One undo step takes the paste back.
        await page.key('Control+z');
        await wait(200);
        assert.equal(await name(), 'one two', 'undo');
        await hold();
        await bar(CUT);
        assert.equal(await system(), 'one', 'Cut of the bar');
        assert.equal(await name(), ' two');
        await copyElsewhere('keys');
        // The keyboard's paste needs no permission to read.
        await page.eval(`(window.read = navigator.clipboard.readText.bind(navigator.clipboard),
            navigator.clipboard.readText = () => Promise.reject(new Error('refused')))`);
        await page.key('Home');
        await page.key('Control+v');
        await wait(300);
        assert.equal(await name(), 'keys two', 'Ctrl+V takes what another application copied');
        await page.eval('(navigator.clipboard.readText = window.read, 0)');
        await page.key('Control+a');
        await page.key('Control+c');
        await wait(300);
        assert.equal(await system(), 'keys two', 'Ctrl+C');
        assert.deepEqual(page.errors, []);
    } finally {
        await page.close();
    }
}

async function extras(touch) {
    // Records whether the browser took each call for one made within a gesture.
    const preload = () => {
        window.gestures = [];
        const log = name => window.gestures.push([name, navigator.userActivation.isActive]);
        navigator.share = () => (log('share'), Promise.resolve());
        const click = HTMLInputElement.prototype.click;
        HTMLInputElement.prototype.click = function () { log('pick'); return click.call(this); };
        // Notifications of the system would outlive the test.
        window.Notification = class extends EventTarget {
            static permission = 'granted';
            static requestPermission() { log('ask'); return Promise.resolve('granted'); }
            constructor() { super(); window.shown = this; }
            close() { this.onclose?.(); }
        };
    };
    const page = await open('chrome', {width: 500, height: 900, touch, preload, deviceScaleFactor: touch ? 2 : 1});
    try {
        await page.goto(server.url + '/index.html?touch');
        for (let i = 0; i < 100 && !await page.eval('window.zoomedWidth'); i++) await wait(100);
        await wait(300);
        const [left, top] = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
        const press = async (x, y) => {
            await (touch ? page.tap : page.click)(left + x, top + y);
            await wait(300);
        };
        await press(...NOTIFY);
        assert.equal(await page.eval('typeof window.shown.onclick'), 'function');
        await page.eval('window.shown.close()');
        await wait(300);
        assert(await page.eval('!window.shown.onclick'), 'a closed notification is let go of');
        await page.eval('window.gestures = []');

        // Choosers opened, which the browser only does within a gesture.
        const choosers = [];
        page.page.on('filechooser', chooser => choosers.push(chooser));
        const answers = () => page.eval('window.answers ?? []');
        const chosen = name => ({name, mimeType: 'text/plain', buffer: Buffer.from(name)});

        await press(...SHARE);
        await press(...ASK);
        await press(...PICK);
        assert.deepEqual(await page.eval('window.gestures'), [['share', true], ['ask', true], ['pick', true]],
            `${touch ? 'tap' : 'click'}: calls made within the gesture`);
        assert.equal(choosers.length, 1, 'the file chooser opened');
        await choosers[0].setFiles(chosen('one.txt'));
        await wait(500);
        assert((await answers()).includes('picked ["one.txt"]'), String(await answers()));

        // A second picker asked for while the first one's file is still being read.
        await page.eval(`(() => {
            const read = File.prototype.arrayBuffer;
            File.prototype.arrayBuffer = function () {
                return new Promise(done => setTimeout(done, 1500)).then(() => read.call(this));
            };
            window.answers = [];
        })()`);
        choosers.length = 0;
        await press(...PICK);
        await choosers[0].setFiles(chosen('first.txt'));
        await press(...PICK);
        await choosers[1].setFiles(chosen('second.txt'));
        await wait(2500);
        assert.deepEqual((await answers()).sort(), ['picked ["first.txt"]', 'picked ["second.txt"]'],
            'each picker is answered once, with its own files');
        assert.deepEqual(page.errors, []);
        if (!touch) return;

        const scale = () => page.eval('visualViewport.scale');
        // The first finger may move a little before the second lands.
        const pinch = async ([x, y], from, to, drift = 0) => {
            const points = d => [[x - d / 2, y], [x + d / 2, y]].map(([x, y], id) => ({x: left + x, y: top + y, id}));
            const send = async (type, touchPoints) => {
                await page.cdp('Input.dispatchTouchEvent', {type, touchPoints});
                await wait(30);
            };
            // One finger and then the other, as hands do it.
            const [first] = points(from);
            await send('touchStart', [first]);
            for (let i = 1; i <= 4; i++) await send('touchMove', [{...first, y: first.y - drift * i / 4}]);
            y -= drift;
            await send('touchStart', points(from));
            for (let i = 1; i <= 12; i++) await send('touchMove', points(from + (to - from) * i / 12));
            await send('touchEnd', []);
            await wait(600);
        };
        const width = () => page.eval('window.zoomedWidth');
        assert.equal(await width(), 300);
        await pinch(PICTURE, 80, 200);
        assert(await width() > 400, `two fingers enlarge the picture: ${await width()}`);
        assert(await scale() < 1.01, `and leave the page alone: ${await scale()}`);
        await pinch(PICTURE, 200, 40);
        assert.equal(await width(), 300, 'and make it small again');
        await pinch(PICTURE, 80, 200, 12);
        assert(await width() > 400, `also when the first finger has stirred: ${await width()}`);
        assert(await scale() < 1.01);
        await pinch(PICTURE, 200, 40);
        // One finger still scrolls the page from over the picture, at its own size.
        const at = d => [{x: left + PICTURE[0], y: top + PICTURE[1] + 60 - d}];
        await page.cdp('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: at(0)});
        for (let i = 1; i <= 12; i++) {
            await page.cdp('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: at(10 * i)});
            await wait(30);
        }
        await page.cdp('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
        await wait(900);
        assert(await page.eval('scrollY') > 0, 'one finger scrolls the page');
        await page.eval('scrollTo(0, 0)');
        await wait(300);
        await pinch(BLANK, 100, 160);
        assert(await scale() > 1.2, `elsewhere two fingers zoom the page: ${await scale()}`);
        assert.deepEqual(page.errors, []);
    } finally {
        await page.close();
    }
}
