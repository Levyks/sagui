// The few operations the browser checks need, on Chrome (through playwright-core)
// and on Firefox (through its own WebDriver BiDi endpoint, with a throwaway profile).
import {createRequire} from 'node:module';
import {spawn} from 'node:child_process';
import {mkdir, rm, writeFile} from 'node:fs/promises';
import {resolve} from 'node:path';

const tools = resolve('target/web-tools');

export async function open(browser, {deviceScaleFactor = 1, width = 1400, height = 960, preload, touch = false, host} = {}) {
    return browser === 'firefox'
        ? firefox({deviceScaleFactor, width, height, preload, host})
        : chrome({deviceScaleFactor, width, height, preload, touch, host});
}

async function chrome({deviceScaleFactor, width, height, preload, touch, host}) {
    const {chromium} = createRequire(resolve(tools, 'package.json'))('playwright-core');
    const browser = await chromium.launch({
        channel: 'chrome', headless: true,
        // Headless Chrome rasterizes on the CPU unless asked for the GPU.
        args: [...process.env.SMOKE_GPU ? ['--enable-gpu', '--use-angle=d3d11', '--ignore-gpu-blocklist'] : [],
            // A name for this computer that is not `localhost`, which browsers trust.
            ...host ? [`--host-resolver-rules=MAP ${host} 127.0.0.1`] : []],
    });
    const page = await browser.newPage({deviceScaleFactor, viewport: {width, height}, reducedMotion: 'reduce',
        hasTouch: touch, isMobile: touch});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', m => { if (!m.text().includes('willReadFrequently') && m.type() === 'error' || m.type() === 'warning') console.log('console:', m.text()); });
    if (preload) await page.addInitScript(preload);
    const cdp = await page.context().newCDPSession(page);
    // One key per code point: playwright inserts text outside the keyboard layout
    // as an input method would, which only reaches form fields.
    const insert = async text => {
        for (const c of text) {
            await cdp.send('Input.dispatchKeyEvent', {type: 'keyDown', key: c, text: c});
            await cdp.send('Input.dispatchKeyEvent', {type: 'keyUp', key: c});
        }
    };
    return {
        name: 'chrome ' + browser.version(), errors, page,
        goto: url => page.goto(url),
        // Permissions the user would be asked for, such as `clipboard-read`.
        allow: permissions => page.context().grantPermissions(permissions),
        eval: expression => page.evaluate(expression),
        click: (x, y) => page.mouse.click(x, y),
        middleClick: (x, y) => page.mouse.click(x, y, {button: 'middle'}),
        move: (x, y) => page.mouse.move(x, y),
        // 'back' or 'forward', which playwright's own mouse does not have.
        sideButton: async (x, y, button) => {
            await page.mouse.move(x, y);
            const buttons = button === 'back' ? 8 : 16;
            await cdp.send('Input.dispatchMouseEvent', {type: 'mousePressed', x, y, button, buttons, clickCount: 1});
            await cdp.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x, y, button, buttons: 0, clickCount: 1});
        },
        // The addresses of the tabs that are open.
        tabs: async () => page.context().pages().map(tab => tab.url()),
        wheel: async (x, y, dy) => { await page.mouse.move(x, y); await page.mouse.wheel(0, dy); },
        // A wheel step alone, with no movement to it: as when the page has moved
        // under a pointer that rests.
        wheelAt: (x, y, dy) => cdp.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX: 0, deltaY: dy}),
        type: text => page.keyboard.type(text),
        insert,
        tap: (x, y) => page.touchscreen.tap(x, y),
        // What an input method or an on-screen keyboard does, as the browser sees it.
        cdp: (method, params) => cdp.send(method, params),
        key: chord => page.keyboard.press(chord),
        hold: key => page.keyboard.down(key),
        release: key => page.keyboard.up(key),
        resize: (width, height) => page.setViewportSize({width, height}),
        close: () => browser.close(),
    };
}

const KEYS = {Control: '\uE009', Shift: '\uE008', Home: '\uE011', End: '\uE010', ArrowLeft: '\uE012',
    ArrowRight: '\uE014', Backspace: '\uE003', Enter: '\uE007', Tab: '\uE004', Escape: '\uE00C', Space: ' '};

async function firefox({deviceScaleFactor, width, height, preload, host}) {
    const profile = resolve('target/ff-profile');
    await rm(profile, {recursive: true, force: true});
    await mkdir(profile, {recursive: true});
    await writeFile(resolve(profile, 'user.js'), 'user_pref("ui.prefersReducedMotion", 1);\nuser_pref("ui.systemUsesDarkTheme", 0);\nuser_pref("privacy.reduceTimerPrecision", false);\n'
        + (host ? `user_pref("network.dns.localDomains", "${host}");\n` : ''));
    const child = spawn(process.env.FIREFOX || 'C:/Program Files/Mozilla Firefox/firefox.exe',
        ['-headless', '-no-remote', '-profile', profile, '--remote-debugging-port', '0']);
    const endpoint = await new Promise((done, fail) => {
        let log = '';
        const listen = data => {
            log += data;
            const found = log.match(/WebDriver BiDi listening on (ws:\/\/\S+)/);
            if (found) done(found[1]);
        };
        child.stderr.on('data', listen);
        child.stdout.on('data', listen);
        child.on('exit', () => fail(Error('firefox exited: ' + log)));
        setTimeout(() => fail(Error('firefox did not start: ' + log)), 30000);
    });
    const socket = new WebSocket(endpoint + '/session');
    await new Promise((done, fail) => { socket.onopen = done; socket.onerror = fail; });
    const pending = new Map(), errors = [];
    let next = 0;
    socket.onmessage = ({data}) => {
        const message = JSON.parse(data);
        if (message.method === 'log.entryAdded') {
            const {level, text} = message.params;
            if (level === 'error') errors.push(text);
            if (level === 'error' || level === 'warn') console.log('console:', text);
            return;
        }
        const waiting = pending.get(message.id);
        if (!waiting) return;
        pending.delete(message.id);
        if (message.type === 'error') waiting[1](Error(message.error + ': ' + message.message));
        else waiting[0](message.result);
    };
    const send = (method, params = {}) => new Promise((done, fail) => {
        pending.set(++next, [done, fail]);
        socket.send(JSON.stringify({id: next, method, params}));
    });
    const {capabilities} = await send('session.new', {capabilities: {}});
    // A new tab: the one Firefox opens with may show one of its own privileged pages.
    const {context} = await send('browsingContext.create', {type: 'tab'});
    await send('session.subscribe', {events: ['log.entryAdded']});
    await send('browsingContext.setViewport', {context, viewport: {width, height}, devicePixelRatio: deviceScaleFactor});
    if (preload) await send('script.addPreloadScript', {functionDeclaration: preload.toString()});
    const evaluate = async expression => {
        const source = typeof expression === 'function' ? `(${expression})()` : expression;
        const result = await send('script.evaluate', {
            expression: `(async () => JSON.stringify(await (${source})) ?? 'null')()`,
            target: {context}, awaitPromise: true,
        });
        if (result.type === 'exception') throw Error(result.exceptionDetails.text);
        return JSON.parse(result.result.value);
    };
    const act = actions => send('input.performActions', {context, actions: [actions]});
    const pointer = actions => act({type: 'pointer', id: 'mouse', actions});
    const move = (x, y) => ({type: 'pointerMove', x: Math.round(x), y: Math.round(y)});
    const press = keys => act({type: 'key', id: 'keyboard', actions: [
        ...keys.map(value => ({type: 'keyDown', value})),
        ...[...keys].reverse().map(value => ({type: 'keyUp', value})),
    ]});
    const type = async text => { for (const c of text) await press([c]); };
    return {
        name: 'firefox ' + capabilities.browserVersion, errors,
        goto: url => send('browsingContext.navigate', {context, url, wait: 'complete'}),
        eval: evaluate,
        click: (x, y) => pointer([move(x, y), {type: 'pointerDown', button: 0}, {type: 'pointerUp', button: 0}]),
        middleClick: (x, y) => pointer([move(x, y), {type: 'pointerDown', button: 1}, {type: 'pointerUp', button: 1}]),
        move: (x, y) => pointer([move(x, y)]),
        sideButton: (x, y, button) => {
            const number = button === 'back' ? 3 : 4;
            return pointer([move(x, y), {type: 'pointerDown', button: number}, {type: 'pointerUp', button: number}]);
        },
        tabs: async () => (await send('browsingContext.getTree')).contexts.map(tab => tab.url),
        wheel: (x, y, dy) => act({type: 'wheel', id: 'wheel', actions: [
            {type: 'scroll', x: Math.round(x), y: Math.round(y), deltaX: 0, deltaY: dy}]}),
        wheelAt: (x, y, dy) => act({type: 'wheel', id: 'wheel', actions: [
            {type: 'scroll', x: Math.round(x), y: Math.round(y), deltaX: 0, deltaY: dy}]}),
        type,
        insert: type,
        tap: (x, y) => act({type: 'pointer', id: 'finger', parameters: {pointerType: 'touch'},
            actions: [move(x, y), {type: 'pointerDown', button: 0}, {type: 'pointerUp', button: 0}]}),
        key: chord => press(chord.split('+').map(k => KEYS[k] || k)),
        hold: key => act({type: 'key', id: 'keyboard', actions: [{type: 'keyDown', value: KEYS[key] || key}]}),
        release: key => act({type: 'key', id: 'keyboard', actions: [{type: 'keyUp', value: KEYS[key] || key}]}),
        resize: (width, height) => send('browsingContext.setViewport', {context, viewport: {width, height}}),
        // Chrome tells a page nothing of a scale that is changed from outside.
        rescale: devicePixelRatio => send('browsingContext.setViewport', {context, devicePixelRatio}),
        close: async () => {
            await send('browser.close').catch(() => {});
            socket.close();
            // Only the process started above.
            const done = new Promise(r => child.exitCode === null ? child.once('exit', r) : r());
            const timer = setTimeout(() => child.kill(), 5000);
            await done;
            clearTimeout(timer);
        },
    };
}
