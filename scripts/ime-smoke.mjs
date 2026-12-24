// Typing in the browser build: hardware keys, input methods and on-screen keyboards.
// Stage the `web_fields` example and its page in target/web-tools/fields, then:
//   node scripts/ime-smoke.mjs [directory] [--browser=chrome|firefox]
import assert from 'node:assert/strict';
import {open} from './browsers.mjs';
import {serve} from './serve.mjs';

const directory = process.argv.slice(2).find(a => !a.startsWith('--')) ?? 'target/web-tools/fields';
const browser = process.argv.find(a => a.startsWith('--browser='))?.split('=')[1] ?? 'chrome';
const chrome = browser === 'chrome';

// Canvas coordinates of the fields.
const NAME = [150, 32], OTHER = [150, 76], PASSWORD = [100, 120], SHOW = [301, 121],
    AMOUNT = [80, 164], NOTES = [150, 240], BUTTON = [59, 330], BLANK = [170, 390],
    CODE = [150, 468], TIME = [60, 606], READ_ONLY = [150, 738];

// Which pointer event, if any, the browser was handling when the focus moved. iOS
// only opens a keyboard for a focus made inside the event of the finger itself.
const preload = () => {
    window.handling = 'none';
    window.focusLog = [];
    for (const type of ['pointerdown', 'pointerup']) {
        addEventListener(type, () => { window.handling = type; }, true);
        addEventListener(type, () => { window.handling = 'none'; });
    }
    addEventListener('focusin', e => window.focusLog.push(`${e.target.tagName} ${window.handling}`), true);
};

const server = await serve(directory);
const failures = [];
try {
    for (const phone of [false, true]) {
        const page = await open(browser, {width: 500, height: 900, preload, touch: phone, deviceScaleFactor: phone ? 2 : 1});
        try {
            await run(page, phone);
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

async function run(page, phone) {
    const wait = ms => new Promise(r => setTimeout(r, ms));
    const canvas = 'document.querySelector("#sagui-root canvas")';
    const active = () => page.eval(`(() => { const e = document.activeElement;
        return e.tagName === 'INPUT' ? 'INPUT:' + e.type : e.tagName; })()`);
    const value = async name => {
        const text = await page.eval('document.getElementById("values").textContent');
        const line = text.split('\n').find(l => l.startsWith(name + '='))?.slice(name.length + 1);
        return line?.startsWith('"') ? JSON.parse(line.replace(/\\u\{(\w+)\}/g, '\\u$1')) : Number(line);
    };
    const check = async (what, expected, actual) => {
        await wait(120);
        const got = await actual();
        try {
            assert.deepEqual(got, expected);
        } catch {
            failures.push(`${phone ? 'phone' : 'desktop'}: ${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(got)}`);
        }
    };
    const origin = () => page.eval(`(() => { const r = ${canvas}.getBoundingClientRect(); return [r.x, r.y]; })()`);
    const press = async ([x, y]) => {
        const [left, top] = await origin();
        await (phone ? page.tap : page.click)(left + x, top + y);
        await wait(150);
    };
    // The element with the keyboard: the canvas or the field standing in for it.
    const dispatch = script => page.eval(`(() => { const t = document.activeElement; ${script}; })()`);
    const beforeinput = (inputType, data = null) => dispatch(
        `t.dispatchEvent(new InputEvent('beforeinput', {inputType: '${inputType}', data: ${JSON.stringify(data)}, bubbles: true, cancelable: true}))`);
    // Text from an on-screen keyboard or an input method, without any key.
    const commit = async text => {
        if (chrome) await page.cdp('Input.insertText', {text});
        else await beforeinput('insertText', text);
        await wait(80);
    };
    const compose = async text => {
        if (chrome) await page.cdp('Input.imeSetComposition', {text, selectionStart: text.length, selectionEnd: text.length});
        else await dispatch(`if (!window.composing) { window.composing = true; t.dispatchEvent(new CompositionEvent('compositionstart')); }
            t.dispatchEvent(new CompositionEvent('compositionupdate', {data: ${JSON.stringify(text)}}))`);
        await wait(80);
    };
    const endComposition = async text => {
        if (chrome) {
            if (text) await page.cdp('Input.insertText', {text});
            else await page.cdp('Input.imeSetComposition', {text: '', selectionStart: 0, selectionEnd: 0});
        } else await dispatch(`window.composing = false; t.dispatchEvent(new CompositionEvent('compositionend', {data: ${JSON.stringify(text)}}))`);
        await wait(80);
    };
    const clear = async () => { await page.key('Control+a'); await page.key('Backspace'); };

    await page.goto(server.url + '/index.html');
    for (let i = 0; i < 100 && !await page.eval(`!!${canvas} && !!document.getElementById('values').textContent`); i++) await wait(100);
    await wait(300);
    await check('nothing has the keyboard at the start', 'BODY', active);

    // A press on a field brings up the hidden one, inside the browser's own event.
    await page.eval('window.focusLog = []');
    await press(NAME);
    await check('a pressed field takes the keyboard', 'TEXTAREA', active);
    // A finger's press counts when it is lifted, a mouse's at once.
    await check('it did so inside the browser event of the press', phone ? 'TEXTAREA pointerup' : 'TEXTAREA pointerdown',
        () => page.eval('window.focusLog.find(l => l.startsWith("TEXTAREA"))'));
    await check('its size keeps a phone from zooming in', true,
        () => page.eval('parseFloat(getComputedStyle(document.activeElement).fontSize) >= 16'));
    await check('it is out of the tab order and hidden from readers', ['-1', 'true'],
        () => page.eval('[document.activeElement.getAttribute("tabindex"), document.activeElement.getAttribute("aria-hidden")]'));

    await page.type('Ada 1');
    await check('hardware typing arrives once', 'Ada 1', () => value('name'));
    await clear();
    await page.type('é ç ñ');
    await check('accented keys', 'é ç ñ', () => value('name'));
    await clear();

    await commit('maré 🎉');
    await check('text without a key arrives once', 'maré 🎉', () => value('name'));
    await beforeinput('insertReplacementText', '!');
    await check('a suggestion is inserted', 'maré 🎉!', () => value('name'));
    await clear();

    await compose('n');
    await compose('に');
    // As on a desktop, the field shows the text while it is being composed.
    await check('a composition shows as it is typed', 'に', () => value('name'));
    await endComposition('日本');
    await check('the end of a composition commits once', '日本', () => value('name'));
    await compose('か');
    await endComposition('');
    await check('a cancelled composition leaves nothing', '日本', () => value('name'));
    await clear();

    await page.type('one two');
    await page.key('Backspace');
    await check('Backspace by key', 'one tw', () => value('name'));
    await page.key('Control+Backspace');
    await check('word delete by key', 'one ', () => value('name'));
    await page.type('two');
    await beforeinput('deleteContentBackward');
    await check('Backspace by beforeinput alone', 'one tw', () => value('name'));
    await beforeinput('deleteWordBackward');
    await check('word delete by beforeinput alone', 'one ', () => value('name'));
    if (chrome) {
        // As Android does it: a key that says nothing, then the edit.
        await page.cdp('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'Unidentified',
            windowsVirtualKeyCode: 229, commands: ['deleteBackward']});
        await page.cdp('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Unidentified', windowsVirtualKeyCode: 229});
        await check('Backspace as Android sends it', 'one', () => value('name'));
    }
    await clear();
    await check('Backspace on an empty field', '', () => value('name'));

    // Shortcuts and arrows.
    await page.type('abc');
    await page.key('ArrowLeft');
    await page.type('X');
    await check('arrows', 'abXc', () => value('name'));
    await page.key('Control+a');
    await page.key('Control+c');
    await press(OTHER);
    await check('another field keeps the keyboard', 'TEXTAREA', active);
    await page.key('Control+v');
    await check('select all, copy and paste', 'abXc', () => value('other'));
    await page.key('Control+a');
    await page.key('Control+x');
    await check('cut', '', () => value('other'));
    await beforeinput('insertFromPaste', 'pasted');
    await check('a paste without a key', 'pasted', () => value('other'));
    await page.key('Enter');
    await beforeinput('insertLineBreak');
    await check('Enter leaves a one line field alone', 'pasted', () => value('other'));

    await press(NOTES);
    await page.type('a');
    await page.key('Enter');
    await page.type('b');
    await beforeinput('insertLineBreak');
    await page.type('c');
    await check('Enter in a multiline field, by key and by beforeinput', 'a\nb\nc', () => value('notes'));

    // Passwords sit in a password field, also while shown.
    await press(PASSWORD);
    await check('a password field is one', 'INPUT:password', active);
    await check('and the browser is not asked to keep it', 'off',
        () => page.eval('document.activeElement.autocomplete'));
    await page.type('s3c');
    await commit('ret');
    await check('password typing', 's3cret', () => value('password'));
    await beforeinput('deleteContentBackward');
    await check('password Backspace', 's3cre', () => value('password'));
    await check('nothing of it stays in the page', true,
        () => page.eval('[...document.querySelectorAll("input, textarea")].every(e => !e.value.trim())'));
    await press(SHOW);
    await press(PASSWORD);
    await check('a shown password stays a password', 'INPUT:password', active);

    await press(AMOUNT);
    await check('a number that cannot be negative asks for the decimal keyboard', 'decimal',
        () => page.eval('document.activeElement.inputMode'));
    await clear();
    await page.type('42');
    await press(BUTTON);
    await check('a press on a button puts the keyboard away', 'CANVAS', active);
    await check('the number was entered', 42, () => value('amount'));
    await check('the button was pressed', 1, () => value('presses'));
    await page.key('Space');
    await check('keys still reach the canvas', 2, () => value('presses'));

    // Tab moves the focus inside the app, and the keyboard follows.
    await press(NAME);
    await page.key('Tab');
    await check('Tab keeps a keyboard on the next field', 'TEXTAREA', active);
    await page.type('t');
    // Tab selects the whole field, so this replaces it.
    await check('typing after Tab', 't', () => value('other'));

    await press(CODE);
    await check('code takes several lines', ['TEXTAREA', 'enter'],
        async () => [await active(), await page.eval('document.activeElement.enterKeyHint')]);
    await press(TIME);
    await check('a time is typed, so it has a keyboard', 'TEXTAREA', active);
    await press(READ_ONLY);
    await check('a read-only field has none', 'CANVAS', active);

    // Leaving the page is losing the focus; moving between the two elements is not.
    await page.eval(`(() => { window.blurs = 0; ${canvas}.addEventListener('blur', () => window.blurs++); })()`);
    await press(BUTTON);
    await press(NAME);
    await check('no blur reaches the app between canvas and field', 0, () => page.eval('window.blurs'));
    await page.eval('document.activeElement.blur()');
    await check('leaving does', 1, () => page.eval('window.blurs'));
    await page.type('z');
    await check('and takes the keys with it', 'abXc', () => value('name'));
    await press(NAME);
    await check('coming back works', 'TEXTAREA', active);
    await page.type('z');
    await check('typing after coming back', 'abXcz', () => value('name'));
    await check('the page can tell that the app has the keyboard', true,
        () => page.eval('document.getElementById("sagui-root").contains(document.activeElement)'));
    await page.eval('window.blurs = 0');
    await page.eval('document.querySelector("a").focus()');
    await check('moving on to the page is leaving', 1, () => page.eval('window.blurs'));
    await check('and the page can tell that too', false,
        () => page.eval('document.getElementById("sagui-root").contains(document.activeElement)'));

    // A composition belongs to the field it was typed in.
    await press(NAME);
    await clear();
    await press(OTHER);
    await clear();
    await press(NAME);
    await compose('か');
    await press(OTHER);
    await check('a composition does not follow the focus', ['', ''],
        async () => [await value('name'), await value('other')]);
    await commit('next');
    await check('and typing goes on in the new field', ['', 'next'],
        async () => [await value('name'), await value('other')]);

    if (phone) {
        // Android leaves the field focused when its keyboard is put away, and
        // opens it again only for a new focus.
        await page.eval('(window.focusLog = [], window.blurs = 0)');
        await press(OTHER);
        await check('a tap on the focused field focuses it anew', ['TEXTAREA pointerup'], () => page.eval('window.focusLog'));
        await check('without the application noticing', 0, () => page.eval('window.blurs'));
    }

    // A middle click closes tabs and the like. On Linux it also pastes the primary
    // selection, which must not end up in the hidden field.
    if (!phone) {
        const middle = async ([x, y]) => {
            const [left, top] = await origin();
            await page.middleClick(left + x, top + y);
            await wait(150);
        };
        await page.eval(`(() => {
            window.pasting = [];
            for (const type of ['mousedown', 'mouseup', 'auxclick']) {
                addEventListener(type, e => { if (e.button === 1) window.pasting.push(type + ' ' + e.defaultPrevented); });
            }
        })()`);
        await press(BUTTON);
        await middle(BLANK);
        await check('a middle click leaves the keyboard where it was', 'CANVAS', active);
        await check('and pastes nothing', true, () => page.eval('window.pasting.every(p => p.endsWith("true"))'));
        await press(NAME);
        await page.eval('document.querySelector("a").focus()');
        await middle(NAME);
        await page.move(1, 1);
        await wait(150);
        await check('a middle click does not bring the hidden field', 'CANVAS', active);
        await press(NAME);
        await middle(OTHER);
        await check('and leaves it where it is', 'TEXTAREA', active);
    }

    // A second application on the page has its own fields.
    await page.eval(`(async () => {
        const second = document.createElement('div');
        second.id = 'second';
        document.body.append(second);
        const app = await import('./web_fields.js?second');
        await app.default();
        window.saguiFields = values => { second.dataset.values = values; };
        app.start('second');
    })()`);
    for (let i = 0; i < 100 && !await page.eval('!!document.getElementById("second").dataset.values'); i++) await wait(100);
    await wait(300);
    await page.eval('document.querySelector("#second canvas").scrollIntoView({block: "start", behavior: "instant"})');
    await wait(300);
    const [left, top] = await page.eval('(() => { const r = document.querySelector("#second canvas").getBoundingClientRect(); return [r.x, r.y]; })()');
    await (phone ? page.tap : page.click)(left + NAME[0], top + NAME[1]);
    await wait(200);
    await commit('two');
    await check('the second application has the keyboard', [false, true],
        () => page.eval('["sagui-root", "second"].map(id => document.getElementById(id).contains(document.activeElement))'));
    await check('and takes the text', true,
        () => page.eval('document.getElementById("second").dataset.values.startsWith(\'name="two"\')'));
    await check('which the first does not', '', () => value('name'));
}
