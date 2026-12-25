// Frame times of the two browser renderers, on the page in
// crates/sagui-wasm-demo/examples/web_frames.rs. crates/sagui/docs/wasm.md says
// how to stage target/web-tools/frames/{canvas,sw}.
//   node scripts/frame-times.mjs
import os from 'node:os';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const LOADS = 7, FRAMES = 60;

// Times each animation frame that drew. Drawing on a canvas is deferred, so a
// pixel is read back, through a copy, to have the frame rasterized within it.
const preload = () => {
    window.frames_drawn = [];
    let drew = false;
    const proto = CanvasRenderingContext2D.prototype;
    for (const name of ['fillRect', 'fill', 'stroke', 'fillText', 'drawImage', 'putImageData']) {
        const original = proto[name];
        proto[name] = function (...args) {
            if (this.canvas.isConnected) drew = this.canvas;
            return original.apply(this, args);
        };
    }
    const scratch = document.createElement('canvas');
    scratch.width = scratch.height = 1;
    const read = scratch.getContext('2d', {willReadFrequently: true});
    const frame = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = f => frame(t => {
        drew = false;
        const start = performance.now();
        f(t);
        if (!drew) return;
        read.drawImage(drew, 0, 0, 1, 1, 0, 0, 1, 1);
        read.getImageData(0, 0, 1, 1);
        const end = performance.now();
        window.frames_drawn.push({ms: end - start, end});
    });
};

const wait = ms => new Promise(r => setTimeout(r, ms));
const median = list => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const high = list => [...list].sort((a, b) => a - b)[Math.floor(list.length * 0.95)];

async function frameAfter(page, count) {
    for (let i = 0; i < 500; i++) {
        const next = await page.eval(`window.frames_drawn[${count}] ?? null`);
        if (next) return next;
        await wait(10);
    }
    throw Error('no frame was drawn: ' + page.errors.join('; '));
}

/// The time of the frame which follows each of `FRAMES` inputs.
async function measure(page, input) {
    const times = [];
    for (let i = 0; i < FRAMES; i++) {
        await wait(30);
        const count = await page.eval('window.frames_drawn.length');
        await input(i);
        times.push((await frameAfter(page, count)).ms);
    }
    return times;
}

async function run(browser, renderer) {
    const server = await serve(`target/web-tools/frames/${renderer}`);
    const first = [], alone = [];
    let scroll, typing, name;
    try {
        for (let load = 0; load < LOADS; load++) {
            const page = await open(browser, {width: 800, height: 600, preload});
            try {
                name = page.name;
                await page.goto(server.url + '/index.html');
                const frame = await frameAfter(page, 0);
                first.push(frame.end);
                alone.push(frame.ms);
                if (load < LOADS - 1) continue;
                await wait(500);
                // The pointer comes to the list before it scrolls, as a reader does.
                await page.move(300, 250);
                await wait(300);
                scroll = await measure(page, () => page.wheel(300, 250, 120));
                await page.click(150, 24);
                await wait(300);
                typing = await measure(page, i => page.type('abcdefghij'[i % 10]));
                if (page.errors.length) throw Error(page.errors.join('; '));
            } finally {
                await page.close();
            }
        }
    } finally {
        server.close();
    }
    const show = list => `${median(list).toFixed(1)} / ${high(list).toFixed(1)}`;
    console.log(`| ${name} | ${renderer} | ${median(first).toFixed(0)} | ${median(alone).toFixed(1)} | ${show(scroll)} | ${show(typing)} |`);
}

console.log(`${os.type()} ${os.release()}, ${os.cpus()[0].model.trim()}, ${Math.round(os.totalmem() / 2 ** 30)} GB, Node ${process.versions.node}`);
console.log('| Browser | Renderer | First frame, from navigation | Drawing that frame | Scroll, median / p95 | Typing, median / p95 |');
console.log('| --- | --- | --- | --- | --- | --- |');
for (const browser of ['chrome', 'firefox']) {
    for (const renderer of ['canvas', 'sw']) await run(browser, renderer);
}
