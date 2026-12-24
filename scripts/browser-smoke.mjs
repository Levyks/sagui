// Serve only the staged catalog. Install playwright-core into target/web-tools.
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

const server = await serve('target/web-tools/demo');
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
    const wait = ms => new Promise(r => setTimeout(r, ms));
    const until = async (expression, what) => {
        for (let i = 0; i < 100; i++) {
            if (await page.eval(expression)) return;
            await wait(100);
        }
        assert.fail('timed out: ' + what + ' ' + page.errors.join('; '));
    };
    const canvas = 'document.querySelector("#sagui-root canvas")';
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
    const choose = async name => {
        await page.eval(`(() => {
            [...document.querySelectorAll('.nav-btn')].find(b => ${name}.test(b.textContent)).click();
        })()`);
        await wait(300);
        await page.eval(`${canvas}.scrollIntoView({block: 'center', behavior: 'instant'})`);
        await wait(400);
    };
    // A partly repainted canvas must hold the same pixels as one drawn whole.
    const sameAsFull = async name => {
        await page.eval(`(() => {
            const c = ${canvas};
            const copy = document.createElement('canvas');
            copy.width = c.width; copy.height = c.height;
            const context = copy.getContext('2d', {willReadFrequently: true});
            context.drawImage(c, 0, 0);
            window.partial = context.getImageData(0, 0, c.width, c.height).data;
        })()`);
        await page.eval(`${canvas}.style.width = '681px'`);
        await wait(300);
        await page.eval(`${canvas}.style.width = '680px'`);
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

    await choose('/^TextBox/');
    await snap('textbox');
    // Clicking a canvas that is partly out of view must not move the page.
    await page.eval(`window.scrollBy({top: ${canvas}.getBoundingClientRect().top + 60, behavior: 'instant'})`);
    await wait(200);
    const scrolled = await page.eval('window.scrollY');
    await page.click(...await at(400, 200));
    await wait(500);
    assert.equal(await page.eval('window.scrollY'), scrolled, 'clicking the canvas scrolled the page');
    await page.eval(`(() => { document.activeElement.blur(); ${canvas}.scrollIntoView({block: 'center', behavior: 'instant'}); })()`);
    await wait(300);
    await page.click(...await at(75, 85));
    await until(`document.getElementById("sagui-root").contains(document.activeElement)`, 'focus');
    const before = await pixels();
    await page.key('Control+a');
    await page.type('Ada');
    await wait(300);
    assert.ok(before !== await pixels(), 'typing should change the rendered field');
    await snap('typed');
    await sameAsFull('typed');

    await choose('/Checkable tree/');
    const tree = await pixels();
    await page.click(...await at(59, 84));
    await wait(300);
    assert.ok(tree !== await pixels(), 'checking a tree item should change the canvas');
    await snap('tree');
    await page.move(...await at(80, 110));
    await wait(300);
    await sameAsFull('tree hover');

    // The page starts the catalog in the dark.
    await snap('tree-dark');
    const dark = await pixels();
    await page.eval(`document.querySelector('#canvas-light-btn').click()`);
    await wait(300);
    assert.ok(dark !== await pixels(), 'the light theme should change the canvas');
    await snap('tree-light');

    const count = await paints();
    await wait(500);
    assert.equal(await paints(), count, 'static catalog should go idle');
    const size = await page.eval(`(() => { const c = ${canvas}; return [c.width, c.height]; })()`);
    assert.deepEqual(size, [680 * deviceScaleFactor, 320 * deviceScaleFactor]);
    assert.deepEqual(page.errors, []);
    const partial = await page.eval(`window.paintLog.some(([w, h]) => w < ${size[0]} - 1 || h < ${size[1]} - 1)`);
    assert.ok(partial, 'partial present should be exercised');
    console.log({browser: page.name, renderer, deviceScaleFactor, size, count, partial});
}
