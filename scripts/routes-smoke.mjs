// The address, Back, Forward, reload and the side buttons of a mouse, on the
// `web_routes` example staged in target/web-tools/routes: see crates/sagui/docs/wasm.md.
//   node scripts/routes-smoke.mjs [--browser=chrome|firefox]
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const option = (name, value) =>
    process.argv.find(a => a.startsWith(`--${name}=`))?.split('=')[1] ?? value;
const browser = option('browser', 'chrome');

// Notes whether a side button's events were kept from the browser.
const preload = () => {
    window.side = [];
    for (const kind of ['pointerup', 'mouseup']) {
        addEventListener(kind, event => {
            if (event.button >= 3) setTimeout(() => window.side.push(event.defaultPrevented), 0);
        }, true);
    }
};

let failed = 0;
for (const folder of ['/', '/app/']) {
    const server = await serve('target/web-tools/routes', 0, {pages: true, folder});
    const page = await open(browser, {preload, width: 900, height: 700});
    console.log(`${page.name}, under ${folder}`);
    try {
        await run(page, server.url, folder);
    } finally {
        await page.close();
        server.close();
    }
}
process.exitCode = failed ? 1 : 0;

async function run(page, url, folder) {
    const wait = ms => new Promise(r => setTimeout(r, ms));
    const root = url + folder.slice(0, -1);
    const seen = () => page.eval(
        `[document.getElementById('route')?.textContent ?? '', location.pathname.slice(${folder.length - 1}) + location.search]`);
    // Waits for the application and the address, then checks that they stay.
    const at = async (route, over = 0, address = route) => {
        const wanted = JSON.stringify([`${route} over=${over}`, address]);
        let now = '';
        for (let i = 0; i < 50 && now !== wanted; i++) {
            await wait(100);
            now = JSON.stringify(await seen());
        }
        await wait(400);
        assert.equal(JSON.stringify(await seen()), wanted);
    };
    const check = async (what, steps) => {
        try {
            await steps();
            console.log('  ok   ' + what);
        } catch (error) {
            failed++;
            console.log(`  FAIL ${what}: ${error.message} ${page.errors.join('; ')}`);
        }
    };
    // A place with nothing on it, so that the keys reach the application.
    const focus = () => page.click(860, 300);
    // A fresh page, with nothing before it in the history of the application.
    const start = async (path = '/') => {
        await page.goto(root + path);
        await at(path);
        await focus();
    };
    const key = async (char, route, over = 0) => {
        await page.key(char);
        await at(route, over);
    };
    const back = () => page.eval('history.back()');
    const forward = () => page.eval('history.forward()');
    const link = [40, 20];
    const reload = async () => {
        await page.eval('setTimeout(() => location.reload(), 0)');
        await wait(1000);
    };
    const side = async (route, over, prevented) => {
        await page.eval('window.side = []');
        await page.sideButton(600, 300, 'back');
        await at(route, over);
        const kept = await page.eval('window.side');
        assert.ok(kept.length > 0, 'the page saw no side button');
        assert.ok(kept.some(Boolean) === prevented, `default prevented: ${JSON.stringify(kept)}`);
    };

    await check('the address follows go and a link', async () => {
        await start();
        await key('2', '/servers');
        await key('3', '/editor');
        await page.click(...link);
        await at('/servers/nats-01');
    });
    await check('Back, Forward and several quick Backs', async () => {
        await back();
        await at('/editor');
        await back();
        await at('/servers');
        await forward();
        await at('/editor');
        await forward();
        await at('/servers/nats-01');
        await page.eval('(async () => { for (let i = 0; i < 3; i++) { history.back(); await new Promise(r => setTimeout(r, 30)); } })()');
        await at('/');
        await forward();
        await at('/servers');
    });
    await check('reload in the middle of the history, then Back and Forward', async () => {
        await reload();
        await at('/servers');
        await back();
        await at('/');
        await forward();
        await at('/servers');
        await forward();
        await at('/editor');
        await focus();
        await key('1', '/');
        await back();
        await at('/editor');
    });
    await check('a pasted path', async () => {
        await start('/servers/db-7');
        await key('1', '/');
        await back();
        await at('/servers/db-7');
    });
    await check('an unknown path', async () => {
        await start('/nope/here?x=1');
    });
    await check('a guard refuses Back and the address is put right', async () => {
        await start();
        await key('2', '/servers');
        await key('3', '/editor');
        await page.key('u');
        await wait(200);
        await back();
        await at('/editor');
        await back();
        await at('/editor');
        await page.key('u');
        await wait(200);
        await back();
        await at('/servers');
        await forward();
        await at('/editor');
    });
    await check('the side button closes an open page alone', async () => {
        await start();
        await key('2', '/servers');
        await key('o', '/servers', 1);
        await side('/servers', 0, true);
    });
    await check('the side button goes back one route', async () => {
        await start();
        await key('2', '/servers');
        await key('3', '/editor');
        await side('/servers', 0, true);
    });
    await check('the side button with nothing to go back to is the browser\'s', async () => {
        await start('/editor');
        // Another document, so the application's history begins here.
        await start();
        await page.eval('window.side = []');
        await page.sideButton(600, 300, 'back');
        await wait(1500);
        const kept = await page.eval('window.side');
        // A browser that moves by a synthetic button has left for the page before.
        if (kept.length === 0) {
            await at('/editor');
            console.log('       the browser went back to the page before');
        } else {
            assert.ok(!kept.some(Boolean), `default prevented: ${JSON.stringify(kept)}`);
            await at('/');
            console.log('       the events were left to the browser, which did not move');
        }
    });
    await check('Ctrl+click on a link opens a tab', async () => {
        await start('/editor');
        const before = (await page.tabs()).length;
        await page.hold('Control');
        await page.click(...link);
        await page.release('Control');
        await wait(1500);
        const tabs = await page.tabs();
        assert.equal(tabs.length, before + 1, tabs.join(' '));
        assert.ok(tabs.includes(root + '/servers/nats-01'), tabs.join(' '));
        await at('/editor');
    });
    await check('files dropped on a drop zone, and none beside it', async () => {
        await start();
        // Whether the browser may drop there, after the application has heard of it.
        const drag = (type, y, names = ['a.txt', 'b.png', 'c.txt']) => page.eval(`(() => {
            const data = new DataTransfer();
            for (const name of ${JSON.stringify(names)}) {
                data.items.add(new File(['in ' + name], name, {type: name.endsWith('txt') ? 'text/plain' : 'image/png'}));
            }
            const event = new DragEvent('${type}', {bubbles: true, cancelable: true, clientX: 60, clientY: ${y}, dataTransfer: data});
            document.querySelector('#sagui-root canvas').dispatchEvent(event);
            return [event.defaultPrevented, event.dataTransfer.dropEffect];
        })()`);
        const over = async (y, names) => {
            await drag('dragover', y - 1, names);
            await wait(200);
            return (await drag('dragover', y, names)).join();
        };
        assert.equal(await over(300), 'true,none');
        assert.equal(await over(570, ['b.png']), 'true,none');
        // Chrome keeps the effect of a drag that a script made at none.
        assert.equal(await over(570), browser === 'firefox' ? 'true,copy' : 'true,none');
        await drag('drop', 570);
        await wait(300);
        assert.equal((await seen())[0], 'a.txt=in a.txt c.txt=in c.txt');
        assert.equal(await over(300), 'true,none');
    });
    await check('a panic says why in the console, or calls the hook of the application', async () => {
        const panic = async () => {
            await page.eval('(window.said = [], console.error = text => { window.said.push(String(text)); }, 0)');
            await page.key('p');
            await wait(500);
            return page.eval('window.said');
        };
        await start();
        const said = await panic();
        assert.equal(said.length, 1, JSON.stringify(said));
        assert.match(said[0], /web_routes\.rs:\d+:\d+:\nasked to panic/);
        await page.eval('sessionStorage.ownHook = 1');
        await start();
        assert.deepEqual(await panic(), []);
        assert.equal((await seen())[0], 'the hook of the application');
        await page.eval('sessionStorage.clear()');
    });
}
