// A page with a strict Content Security Policy: the application starts, places its
// hidden fields and the frame of a web view, and the browser refuses nothing.
// Stage `web_fields` in target/web-tools/fields as wasm.md says, and `webview_smoke`
// as webview-smoke.mjs says (without it only the fields are checked), then:
//   node scripts/policy-smoke.mjs [--browser=chrome|firefox]
import {existsSync} from 'node:fs';
import {writeFile} from 'node:fs/promises';
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const browser = process.argv.find(a => a.startsWith('--browser='))?.split('=')[1] ?? 'chrome';
const wait = ms => new Promise(r => setTimeout(r, ms));
// The policy in wasm.md.
const POLICY = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; connect-src 'self'";

const preload = () => {
    window.refused = [];
    document.addEventListener('securitypolicyviolation', e =>
        window.refused.push(`${e.violatedDirective} at ${e.sourceFile}:${e.lineNumber} ${e.sample}`));
};

async function check(directory, script, policy, steps) {
    await writeFile(`${directory}/policy.html`, `<!doctype html><meta charset="utf-8"><title>policy</title>
<link rel="stylesheet" href="policy.css"><div id="sagui-root"></div><pre id="values"></pre>
<script type="module" src="policy.js"></script>`);
    await writeFile(`${directory}/policy.css`, 'body { margin: 7px; }');
    await writeFile(`${directory}/policy.js`, script);
    const server = await serve(directory, 0, {headers: {'Content-Security-Policy': policy}});
    const page = await open(browser, {preload, width: 700, height: 900});
    const until = async (test, what) => {
        for (let i = 0; i < 100; i++) {
            if (await page.eval(test)) return;
            await wait(100);
        }
        assert.fail(`${what}: ${await page.eval('JSON.stringify(window.refused)')} ${page.errors.join('; ')}`);
    };
    try {
        await page.goto(`${server.url}/policy.html`);
        await until(`!!document.querySelector('#sagui-root canvas')`, 'the application starts');
        // The policy is in force: a style attribute does nothing.
        const refused = await page.eval(`(() => {
            const probe = document.createElement('i');
            probe.setAttribute('style', 'position:absolute');
            document.body.append(probe);
            const position = getComputedStyle(probe).position;
            probe.remove();
            return position;
        })()`);
        assert.equal(refused, 'static');
        await wait(200);
        await page.eval('(window.refused = [], 0)');
        await page.goto(`${server.url}/policy.html`);
        await until(`!!document.querySelector('#sagui-root canvas')`, 'the application starts');
        await steps(page, until);
        assert.deepEqual(await page.eval('window.refused'), []);
        // Firefox also counts what is refused, the probe above and the scripts in the
        // markup of a web view, which gets the policy of the page.
        assert.deepEqual(page.errors.filter(e => !e.startsWith('Content-Security-Policy')), []);

        console.log(`${page.name} ok: ${directory}`);
    } finally {
        await page.close();
        server.close();
    }
}

await check('target/web-tools/fields', `
window.saguiFields = values => { document.getElementById('values').textContent = values; };
window.saguiZoomed = window.saguiAnswered = () => {};
const {default: init, start} = await import('./web_fields.js');
await init();
start(undefined, 500, false);`, POLICY, async (page, until) => {
    await until(`document.getElementById('values').textContent.includes('name=')`, 'the values');
    const hidden = `[...document.querySelectorAll('#sagui-root textarea, #sagui-root input')].slice(0, 2)
        .map(f => getComputedStyle(f)).map(s => s.position + ' ' + s.opacity + ' ' + s.pointerEvents)`;
    assert.deepEqual(await page.eval(hidden), ['absolute 0 none', 'absolute 0 none']);
    const [left, top] = await page.eval(`(() => {
        const r = document.querySelector('#sagui-root canvas').getBoundingClientRect(); return [r.x, r.y]; })()`);
    await page.click(left + 150, top + 32);
    await wait(200);
    await page.type('Ada');
    await until(`document.getElementById('values').textContent.includes('name="Ada"')`, 'typing');
});

if (existsSync('target/web-tools/webview/pkg')) {
    await check('target/web-tools/webview', `import init from './pkg/webview_smoke.js'; init();`,
        // The example asks its page with `eval`.
        `${POLICY.replace('wasm-unsafe-eval', 'unsafe-eval')}; frame-src 'self'`, async (page, until) => {

            await until(`document.querySelectorAll('#sagui-root iframe').length === 2`, 'the web views');
            await wait(500);
            const frames = await page.eval(`[...document.querySelectorAll('#sagui-root iframe')].map(f => {
                const outer = f.parentElement, own = getComputedStyle(f);
                return [getComputedStyle(outer).position, own.borderTopWidth,
                    f.offsetWidth === outer.clientWidth && f.offsetHeight === outer.clientHeight];
            })`);
            assert.deepEqual(frames, [['absolute', '0px', true], ['absolute', '0px', true]]);
        });
} else console.log('no web view staged, not checked');
