// Focus, typing, idle behaviour and partial redraws, on the `web_fields` example staged
// in target/web-tools/fields: see crates/sagui/docs/wasm.md.
//   node scripts/browser-smoke.mjs [--renderer=canvas|sw] [--browser=chrome|firefox]
// --renderer says which one the staged build uses.
import {writeFile, mkdir} from 'node:fs/promises';
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const option = (name, value) =>
    process.argv.find(a => a.startsWith(`--${name}=`))?.split('=')[1] ?? value;
const renderer = option('renderer', 'canvas');
const browser = option('browser', 'chrome');
const shots = option('shots', 'target/web-tools/shots');
await mkdir(shots, {recursive: true});

// Logs the size of the area each frame repaints: what putImageData copies, or
// the rectangle the canvas renderer clears before drawing.
const preload = () => {
    window.paintLog = [];
    let open = false;
    const frame = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = f => frame(t => { open = false; f(t); });
    const proto = CanvasRenderingContext2D.prototype;
    const put = proto.putImageData, fill = proto.fillRect;
    proto.putImageData = function (...args) {
        if (this.canvas.isConnected) {
            window.paintLog.push(args.length === 7 ? [args[5], args[6]] : [args[0].width, args[0].height]);
        }
        return put.apply(this, args);
    };
    proto.fillRect = function (...args) {
        if (!open && this.canvas.isConnected) {
            open = true;
            const scale = this.getTransform().a;
            window.paintLog.push([args[2] * scale, args[3] * scale]);
        }
        return fill.apply(this, args);
    };
};

const wait = ms => new Promise(r => setTimeout(r, ms));
const canvas = 'document.querySelector("#sagui-root canvas")';
const server = await serve('target/web-tools/fields');
try {
    for (const deviceScaleFactor of [1, 1.25]) {
        const page = await open(browser, {deviceScaleFactor, preload});
        try {
            await run(page, deviceScaleFactor);
        } finally {
            await page.close();
        }
    }
} finally {
    server.close();
}

async function run(page, deviceScaleFactor) {
    const until = async (expression, what) => {
        for (let i = 0; i < 100; i++) {
            if (await page.eval(expression)) return;
            await wait(100);
        }
        assert.fail('timed out: ' + what + ' ' + page.errors.join('; '));
    };
    // Read through a copy, so that reading does not change how the canvas is drawn.
    const pixels = () => page.eval(`${canvas}.toDataURL()`);
    const snap = async name => writeFile(
        `${shots}/${renderer}-${browser}-${deviceScaleFactor}-${name}.png`,
        Buffer.from((await pixels()).split(',')[1], 'base64'));
    const paints = () => page.eval('window.paintLog.length');
    // Canvas coordinates to page coordinates.
    const at = async (x, y) => {
        const box = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
        return [box[0] + x, box[1] + y];
    };
    // A partly repainted canvas must hold the same pixels as one drawn whole.
    const sameAsFull = async name => {
        await page.eval(`(() => {
            const c = ${canvas};
            window.wide = c.getBoundingClientRect().width;
            const copy = document.createElement('canvas');
            copy.width = c.width; copy.height = c.height;
            const context = copy.getContext('2d', {willReadFrequently: true});
            context.drawImage(c, 0, 0);
            window.partial = context.getImageData(0, 0, c.width, c.height).data;
        })()`);
        await page.eval(`${canvas}.style.width = window.wide + 1 + 'px'`);
        await wait(300);
        await page.eval(`${canvas}.style.width = window.wide + 'px'`);
        await wait(300);
        const differing = await page.eval(`(() => {
            const c = ${canvas};
            const copy = document.createElement('canvas');
            copy.width = c.width; copy.height = c.height;
            const context = copy.getContext('2d', {willReadFrequently: true});
            context.drawImage(c, 0, 0);
            const full = context.getImageData(0, 0, c.width, c.height).data;
            let count = 0, worst = 0;
            for (let i = 0; i < full.length; i++) {
                const d = Math.abs(full[i] - window.partial[i]);
                if (d) { count++; worst = Math.max(worst, d); }
            }
            return [count, worst];
        })()`);
        console.log(`  ${name}: partial against full redraw, differing channels ${differing[0]}, worst ${differing[1]}`);
        // Antialiasing may round differently by one step under a clip.
        assert.ok(differing[1] <= 2, `${name}: partial redraw differs from a full one`);
    };

    await page.goto(server.url + '/index.html');
    await until('window.paintLog.length > 0', 'first frame');
    await wait(500);

    await snap('fields');
    // Clicking a canvas that is partly out of view must not move the page.
    await page.eval(`window.scrollBy({top: ${canvas}.getBoundingClientRect().top + 60, behavior: 'instant'})`);
    await wait(200);
    const scrolled = await page.eval('window.scrollY');
    await page.click(...await at(600, 200));
    await wait(500);
    assert.equal(await page.eval('window.scrollY'), scrolled, 'clicking the canvas scrolled the page');
    await page.eval(`(() => { document.activeElement.blur(); window.scrollTo({top: 0, behavior: 'instant'}); })()`);
    await wait(300);
    await page.click(...await at(60, 32));
    await until(`document.getElementById("sagui-root").contains(document.activeElement)`, 'focus');
    const before = await pixels();
    await page.type('Ada');
    await until(`document.getElementById('values').textContent.includes('name="Ada"')`, 'typing');
    await wait(300);
    assert.ok(before !== await pixels(), 'typing should change the rendered field');
    await snap('typed');
    await sameAsFull('typed');
    await page.move(...await at(60, 76));
    await wait(400);
    await sameAsFull('hover');
    await page.eval(`document.activeElement.blur()`);
    await wait(400);

    const count = await paints();
    await wait(500);
    assert.equal(await paints(), count, 'a page at rest should go idle');
    const size = await page.eval(`(() => { const c = ${canvas}; return [c.width, c.height]; })()`);
    const shown = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.width, r.height]; })()`);
    assert.deepEqual(size, shown.map(length => Math.round(length * deviceScaleFactor)));
    assert.deepEqual(page.errors, []);
    if (browser === 'chrome') await likeWindow(page, {at, until, pixels});
    else for (const scale of [2, deviceScaleFactor]) {
        await page.rescale(scale);
        await until(`${canvas}.width === Math.round(${canvas}.clientWidth * ${scale})`, 'a change of the scale');
    }
    const partial = await page.eval(`window.paintLog.some(([w, h]) => w < ${size[0]} - 1 || h < ${size[1]} - 1)`);
    assert.ok(partial, 'partial present should be exercised');
    console.log({browser: page.name, renderer, deviceScaleFactor, size, count, partial});
}

// What a window does: the pointer held beyond its edge, a pen, the colour scheme as it
// changes.
async function likeWindow(page, {at, until, pixels}) {
    const mouse = page.page.mouse;
    await page.click(...await at(60, 32));
    await mouse.move(...await at(150, 32));
    await mouse.down();
    await mouse.move(...await at(100, 10), {steps: 4});
    await mouse.move(...await at(1, -12), {steps: 4});
    await mouse.up();
    await page.type('B');
    await until(`document.getElementById('values').textContent.includes('name="B"')`, 'a selection dragged out of the canvas');

    // A button by a pen, and one the browser takes away to scroll with.
    const [x, y] = await at(59, 330);
    const pen = types => page.eval(`(() => { for (const type of ${JSON.stringify(types)}) ${canvas}.dispatchEvent(
        new PointerEvent(type, {pointerType: 'pen', isPrimary: true, bubbles: true, cancelable: true,
            button: type === 'pointercancel' ? -1 : 0, buttons: +(type === 'pointerdown'), clientX: ${x}, clientY: ${y}})); })()`);
    await pen(['pointerdown', 'pointerup']);
    await until(`document.getElementById('values').textContent.includes('presses=1')`, 'a press of a pen');
    await pen(['pointerdown', 'pointercancel']);
    await wait(100);
    assert.ok(await page.eval(`document.getElementById('values').textContent.includes('presses=1')`), 'a pen that was taken away presses nothing');

    const light = await pixels();
    await page.page.emulateMedia({colorScheme: 'dark'});
    await wait(300);
    assert.notEqual(await pixels(), light, 'the colour scheme');
    await page.page.emulateMedia({colorScheme: 'light'});
}
