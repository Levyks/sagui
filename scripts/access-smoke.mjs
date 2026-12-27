// What a screen reader finds in the browser build: elements over the canvas for the
// nodes of the application, which take its actions.
// Build `web_fields` with `--features sagui/a11y`, stage it and its page in
// target/web-tools/access as wasm.md does for target/web-tools/fields, then:
//   node scripts/access-smoke.mjs [directory] [--browser=chrome|firefox]
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const directory = process.argv.slice(2).find(a => !a.startsWith('--')) ?? 'target/web-tools/access';
const browser = process.argv.find(a => a.startsWith('--browser='))?.split('=')[1] ?? 'chrome';
const chrome = browser === 'chrome';
const wait = ms => new Promise(r => setTimeout(r, ms));
const canvas = 'document.querySelector("#sagui-root canvas")';
// Canvas coordinates of the fields, see ime-smoke.mjs.
const NAME = [150, 32], BUTTON = [59, 330], CALENDAR = [468, 650];

const server = await serve(directory);
const failures = [];
const checker = scale => async (what, expected, actual) => {
    await wait(150);
    const got = await actual();
    try {
        assert.deepEqual(got, expected);
    } catch {
        failures.push(`at ${scale}: ${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(got)}`);
    }
};
try {
    for (const deviceScaleFactor of [1, 2]) {
        const page = await open(browser, {width: 500, height: 900, deviceScaleFactor});
        try {
            await run(page, deviceScaleFactor);
            await controls(page, deviceScaleFactor);
            assert.deepEqual(page.errors, []);
        } finally {
            await page.close();
        }
    }
} finally {
    server.close();
}
if (failures.length) {
    console.log(failures.length + ' FAILED\n' + failures.join('\n'));
    process.exitCode = 1;
} else console.log(browser, 'ok');

async function run(page, scale) {
    const check = checker(scale);
    const values = async () => Object.fromEntries((await page.eval('document.getElementById("values").textContent'))
        .split('\n').map(line => line.split('=')));
    const value = async name => (await values())[name];
    const press = async ([x, y]) => {
        const [left, top] = await page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
        await page.click(left + x, top + y);
        await wait(150);
    };
    await page.goto(server.url + '/index.html');
    for (let i = 0; i < 100 && !await page.eval(`!!${canvas} && !!document.getElementById('values').textContent`); i++) await wait(100);
    await wait(300);

    // Nothing but the button until somebody asks.
    await check('one button waits before the canvas', ['Enable accessibility', -1, 0], () => page.eval(`(b =>
        [b.textContent, b.tabIndex, document.querySelectorAll('#sagui-root [role]').length])(${canvas}.previousSibling)`));
    await press(NAME);
    await page.type('Ada');
    await page.eval(`(document.activeElement.blur(), ${canvas}.previousSibling.click())`);
    await wait(200);
    await page.eval(`(() => {
        const cover = window.cover = ${canvas}.nextSibling;
        window.fields = () => [...cover.querySelectorAll('input, textarea')];
        window.named = (role, name) => [...cover.querySelectorAll('[role=' + role + ']')]
            .find(e => (e.getAttribute('aria-label') ?? e.textContent) === name);
        window.place = e => { const a = e.getBoundingClientRect(), b = ${canvas}.getBoundingClientRect();
            return [a.x - b.x, a.y - b.y, a.width, a.height].map(Math.round); };
    })()`);
    await check('it goes when it was pressed', 0, () => page.eval('document.querySelectorAll("#sagui-root button").length'));
    await check('the application is a region with its title', 'Fields',
        () => page.eval('cover.querySelector("[role=region]").getAttribute("aria-label")'));
    await check('a field has its text and its placeholder', ['Ada', 'Name'],
        () => page.eval('[fields()[0].value, fields()[0].placeholder]'));
    await check('a field that is only read says so', ['Read only', true],
        () => page.eval('(f => [f.value, f.readOnly])(fields().at(-1))'));
    await check('elements are where the widgets are', [[16, 16, 300, 32], [16, 314, 87, 32]],
        () => page.eval('[fields()[0], named("button", "A button")].map(place)'));
    await check('the pointer goes on to the canvas', 'CANVAS',
        () => page.eval(`(r => document.elementFromPoint(r.x + ${BUTTON[0]}, r.y + ${BUTTON[1]}).tagName)(${canvas}.getBoundingClientRect())`));

    // What assistive technology does.
    await page.eval('named("button", "A button").click()');
    await check('a press', '1', () => value('presses'));
    await page.eval('named("button", "A button").focus()');
    await check('the focus moves in the page', true, () => page.eval('document.activeElement === named("button", "A button")'));
    await page.key('Space');
    await check('and in the application', '2', () => value('presses'));
    await page.key('Tab');
    await check('Tab goes on from there', ['TEXTAREA', null],
        () => page.eval('(e => [e.tagName, e.getAttribute("aria-hidden")])(document.activeElement)'));
    await page.eval(`(() => { const other = fields()[1]; other.value = 'set';
        other.dispatchEvent(new InputEvent('input', {bubbles: true})); })()`);
    await check('a value that is set', ['"set"', 'set'], async () => [await value('other'), await page.eval('fields()[1].value')]);

    // A field that is typed in is the hidden one, at the place of the node's.
    await page.eval('(window.first = fields()[0]).focus()');
    await check('the hidden field stands in for the one that is read', ['TEXTAREA', 'Name', 'Ada', true, 'true'],
        () => page.eval(`(e => [e.tagName, e.placeholder, e.value,
            first.parentElement.getAttribute('aria-owns').includes(e.id), first.getAttribute('aria-hidden')])(document.activeElement)`));
    await page.eval('(window.changes = 0, new MutationObserver(all => changes += all.length)'
        + '.observe(cover, {subtree: true, childList: true, attributes: true, characterData: true}), 0)');
    await page.key('End');
    await page.type(' L');
    await check('typing goes to the application', '"Ada L"', () => value('name'));
    await check('its element stays and has the text', ['Ada L', true],
        () => page.eval('[first.value, first === fields()[0]]'));
    await check('and nothing else is written', true, () => page.eval('changes < 12'));
    await page.eval('changes = 0');
    await wait(1500);
    await check('a page at rest is left alone', 0, () => page.eval('changes'));
    if (chrome) {
        const {nodes} = await page.cdp('Accessibility.getFullAXTree', {});
        const read = nodes.filter(node => !node.ignored && node.name?.value === 'Name' && node.role.value === 'textbox');
        await check('a reader finds the field once, with the focus', [1, true], () =>
            [read.length, read[0]?.properties.some(p => p.name === 'focused' && p.value.value)]);
    }

    // The pointer goes on working, and the focus of the page follows.
    await press(BUTTON);
    await check('a press of the mouse', ['3', true],
        async () => [await value('presses'), await page.eval('document.activeElement === named("button", "A button")')]);
    await check('the field is read from its own element again', [null, null],
        () => page.eval('[first.parentElement.getAttribute("aria-owns"), first.getAttribute("aria-hidden")]'));
    await press(CALENDAR);
    await check('a popup has the focus in it', ['gridcell', 'true', false],
        () => page.eval(`(e => [e.getAttribute('role'), e.getAttribute('aria-selected'),
            [...document.querySelectorAll('#sagui-root > textarea')].some(e => !e.hasAttribute('aria-hidden'))])(document.activeElement)`));
    await page.key('ArrowRight');
    await check('which goes along', 'Friday, 16 January 2026', () => page.eval('document.activeElement.textContent'));
    await page.key('Escape');
    await check('and is gone when it closes', null, () => page.eval('cover.querySelector("[role=grid]")'));
    await page.eval('document.querySelector("a").focus()');
    await check('the page can have the focus', 'A', () => page.eval('document.activeElement.tagName'));

    await page.resize(420, 900);
    await wait(200);
    await check('elements follow the canvas', true,
        () => page.eval(`place(cover).join() === [0, 0, ${canvas}.clientWidth, ${canvas}.clientHeight].join()`));
}

// A slider, a check box and a message, on the page of touch-smoke.mjs.
async function controls(page, scale) {
    const check = checker(scale);
    await page.goto(server.url + '/index.html?touch');
    for (let i = 0; i < 100 && !await page.eval(`!!${canvas} && !!window.zoomedWidth`); i++) await wait(100);
    await wait(300);
    await page.eval(`${canvas}.previousSibling.click()`);
    await wait(200);
    await page.eval(`(() => { const cover = window.cover = ${canvas}.nextSibling;
        window.range = cover.querySelector('[type=range]'); window.box = cover.querySelector('[role=checkbox]');
        window.say = [...cover.querySelectorAll('[role=button]')].find(e => e.textContent === 'Say');
        window.said = () => cover.querySelector('[aria-live=polite]').textContent.trim(); })()`);
    await check('a slider has its ends', ['3', '0', '10'], () => page.eval('[range.value, range.min, range.max]'));
    await page.eval(`(range.value = '5', range.dispatchEvent(new InputEvent('input', {bubbles: true})))`);
    await check('and takes a value', '5', () => page.eval('range.value'));
    await page.eval('range.focus()');
    await page.key('ArrowRight');
    await check('and keys', '6', () => page.eval('range.value'));
    await check('a check box is not checked', 'false', () => page.eval('box.getAttribute("aria-checked")'));
    await page.eval('box.click()');
    await check('and then it is', 'true', () => page.eval('box.getAttribute("aria-checked")'));
    await page.eval('say.click()');
    await check('a message is said', '6 true', () => page.eval('said()'));
    await page.eval('(window.again = 0, new MutationObserver(() => again++).observe(cover.querySelector("[aria-live=polite]"), {childList: true}), say.click())');
    await check('and again', ['6 true', true], () => page.eval('[said(), again > 0]'));
}
