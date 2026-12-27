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
const NAME = [150, 32], OTHER = [150, 76], PASSWORD = [100, 120], SHOW = [461, 121],
    AMOUNT = [80, 164], NOTES = [150, 240], BUTTON = [59, 330], BLANK = [170, 390],
    CODE = [150, 468], TIME = [60, 606], CALENDAR = [468, 650], READ_ONLY = [150, 738];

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
        else await android('insertText', text);
        await wait(80);
    };
    // Without Chrome's input method, the composition is acted out: the events, and
    // the composed text in the field.
    const acted = (text, end) => dispatch(`if (!window.composing) {
                window.composing = [t.selectionStart, t.selectionEnd];
                t.dispatchEvent(new CompositionEvent('compositionstart'));
            }
            const text = ${JSON.stringify(text)}, [from, to] = window.composing;
            t.dispatchEvent(new CompositionEvent('compositionupdate', {data: text}));
            t.setRangeText(text, from, to, 'end');
            window.composing = [from, from + text.length];
            t.dispatchEvent(new InputEvent('input', {inputType: 'insertCompositionText', data: text, isComposing: true}));
            if (${end}) {
                window.composing = null;
                t.dispatchEvent(new CompositionEvent('compositionend', {data: text}));
            }`);
    const compose = async text => {
        if (chrome) await page.cdp('Input.imeSetComposition', {text, selectionStart: text.length, selectionEnd: text.length});
        else await acted(text, false);
        await wait(80);
    };
    const endComposition = async text => {
        if (chrome) {
            if (text) await page.cdp('Input.insertText', {text});
            else await page.cdp('Input.imeSetComposition', {text: '', selectionStart: 0, selectionEnd: 0});
        } else await acted(text, true);
        await wait(80);
    };
    // An on-screen keyboard's edit of the field it was given, as Gboard and Chrome
    // on Android send it (recorded on an Android 17 emulator): a key that says
    // nothing, `beforeinput`, the change, `input`.
    const android = async (inputType, data, range) => {
        await dispatch(`const [from, to] = ${JSON.stringify(range ?? null)} ?? [t.selectionStart, t.selectionEnd];
            t.dispatchEvent(new KeyboardEvent('keydown', {key: 'Unidentified', keyCode: 229, bubbles: true}));
            t.setSelectionRange(from, to);
            if (!t.dispatchEvent(new InputEvent('beforeinput', {inputType: '${inputType}', data: ${JSON.stringify(data)}, bubbles: true, cancelable: true}))) return;
            t.setRangeText(${JSON.stringify(data ?? '')}, from, to, 'end');
            t.dispatchEvent(new InputEvent('input', {inputType: '${inputType}', data: ${JSON.stringify(data)}, bubbles: true}))`);
        await wait(80);
    };
    const held = () => page.eval('(t => [t.value, t.selectionStart, t.selectionEnd])(document.activeElement)');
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
    await check('it is out of the tab order, and there for readers while it has the focus', ['-1', null],
        () => page.eval('[document.activeElement.getAttribute("tabindex"), document.activeElement.getAttribute("aria-hidden")]'));

    await page.type('Ada 1');
    await check('hardware typing arrives once', 'Ada 1', () => value('name'));
    await clear();
    await page.type('é ç ñ');
    await check('accented keys', 'é ç ñ', () => value('name'));
    await clear();

    await commit('maré 🎉');
    await check('text without a key arrives once', 'maré 🎉', () => value('name'));
    await check('the keyboard is given the text', ['maré 🎉', 7, 7], held);
    await clear();

    // A suggestion takes the word's place: delete it, then insert.
    await page.type('tan');
    await android('deleteContentBackward', null, [0, 3]);
    await android('insertText', 'Tanya ');
    await check('a suggestion replaces the word', 'Tanya ', () => value('name'));
    await clear();
    // And for a word the caret was tapped into.
    await page.type('Teh end');
    await android('deleteContentBackward', null, [1, 3]);
    await android('insertText', 'he');
    await check('a correction in the middle', 'The end', () => value('name'));
    await check('with the caret where the keyboard left it', ['The end', 3, 3], held);
    // The space bar swiped: the caret moves without an edit.
    await dispatch('t.setSelectionRange(0, 0)');
    await wait(100);
    await page.type('>');
    await check('a caret the keyboard moved', '>The end', () => value('name'));
    await android('insertReplacementText', 'So', [1, 4]);
    await check('a replacement', '>So end', () => value('name'));
    await page.key('End');
    await check('the field follows the application', ['>So end', 7, 7], held);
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
    await android('deleteContentBackward', null, [6, 7]);
    await check('Backspace as an edit', 'one tw', () => value('name'));
    await android('deleteWordBackward', null, [4, 6]);
    await check('word delete as an edit', 'one ', () => value('name'));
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
    await android('insertFromPaste', 'pasted');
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
        () => page.eval('[...document.querySelectorAll("input, textarea")].every(e => !e.value.includes("s3c"))'));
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
    // The application closes its calendar when it is left, which shows.
    const picture = `(c => c.getContext('2d').getImageData(0, 0, c.width, c.height).data)(${canvas})`;
    const calendar = () => page.eval(`(() => {
        const now = ${picture};
        let count = 0;
        for (let i = 0; i < now.length; i += 4) count += now[i] !== window.shut[i];
        return count > now.length / 140;
    })()`);
    await press(BUTTON);
    await page.eval(`(window.shut = ${picture}, 0)`);
    await press(NAME);
    await press(CALENDAR);
    await check('the app is not left between field and canvas', ['CANVAS', true],
        async () => [await active(), await calendar()]);
    await page.eval('document.activeElement.blur()');
    await check('leaving the page is', false, calendar);
    await page.type('z');
    await check('and takes the keys with it', 'abXc', () => value('name'));
    await press(NAME);
    await check('coming back works', 'TEXTAREA', active);
    await page.type('z');
    await check('typing after coming back', 'abXcz', () => value('name'));
    await check('the page can tell that the app has the keyboard', true,
        () => page.eval('document.getElementById("sagui-root").contains(document.activeElement)'));
    await press(CALENDAR);
    await check('the calendar opens again', true, calendar);
    await page.eval('document.querySelector("a").focus()');
    await check('moving on to the page is leaving', false, calendar);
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
    await check('a composition stays in the field it was typed in', ['か', ''],
        async () => [await value('name'), await value('other')]);
    await commit('next');
    await check('and typing goes on in the new field', ['か', 'next'],
        async () => [await value('name'), await value('other')]);

    if (phone) {
        // Android leaves the field focused when its keyboard is put away, and
        // opens it again only for a new focus.
        await page.eval('window.focusLog = []');
        await press(OTHER);
        await check('a tap on the focused field focuses it anew', ['TEXTAREA pointerup'], () => page.eval('window.focusLog'));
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

    await share(page, phone, {press, check, wait, origin, active, value});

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
    await check('which the first does not', 'か', () => value('name'));

    // Firefox's driver here has no touches to make.
    if (phone && chrome) await zoom(page, {check, wait, origin, active, value});
}

// The page around the application keeps its wheel, its finger and its shortcuts.
async function share(page, phone, {press, check, wait, origin, active, value}) {
    const scrolled = () => page.eval('Math.round(scrollY)');
    const top = () => page.eval('(scrollTo(0, 0), 0)');
    // Notes with more lines than fit.
    await top();
    await press(NOTES);
    await page.key('Control+a');
    await page.key('Backspace');
    for (let i = 0; i < 12; i++) await page.key('Enter');
    await page.key('Control+Home');
    await wait(200);
    await top();
    const [left, above] = await origin();
    const gesture = async ([x, y], dy) => {
        if (phone) {
            // A finger moving up by dy.
            const at = d => [{x: left + x, y: above + y - d}];
            await page.cdp('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: at(0)});
            for (let i = 1; i <= 12; i++) {
                await page.cdp('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: at(dy * i / 12)});
                await wait(30);
            }
            await page.cdp('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
        }
        else await page.wheel(left + x, above + y, dy);
    };
    if (phone && !chrome) return;
    if (!phone) {
        // The pointer was last seen over nothing that scrolls, and the wheel turns
        // over the notes without the application hearing of a movement to them.
        await page.move(left + BLANK[0], above + BLANK[1]);
        await wait(100);
        await page.wheelAt(left + NOTES[0], above + NOTES[1], 60);
        await wait(700);
        await check('the wheel scrolls what it is over, not where the pointer was last', 0, scrolled);
        await top();
    }
    await gesture(NOTES, 60);
    await wait(700);
    await check('the application scrolls what it can', 0, scrolled);
    // To the end of the notes, and on, without a pause.
    if (!phone) {
        for (let i = 0; i < 8; i++) {
            await gesture(NOTES, 120);
            await wait(30);
        }
        await wait(500);
        await check('a gesture that began in the application stays there', 0, scrolled);
    } else {
        await gesture(NOTES, 600);
        await wait(700);
        await top();
    }
    await gesture(NOTES, 120);
    await wait(900);
    await check('at its end the page goes on', true, async () => await scrolled() > 0);
    await top();
    await wait(500);
    await gesture(BLANK, 200);
    await wait(900);
    await check('where the application has nothing to scroll, the page does', true,
        async () => await scrolled() > 0);
    await top();
    await wait(500);

    if (!phone) {
        await press(BUTTON);
        await page.eval(`(() => { window.keys = [];
            addEventListener('keydown', e => window.keys.push(e), true); })()`);
        await page.key('Control+l');
        await page.key('Control+a');
        await check('an unused shortcut is left to the browser', [false, true],
            () => page.eval('window.keys.filter(e => e.isTrusted && e.key !== "Control").map(e => e.defaultPrevented)'));
        // One the application does use stays with it, from the canvas and from a field.
        for (const [where, at, count] of [['the canvas', BUTTON, 1], ['a field', NAME, 2]]) {
            await press(at);
            await page.eval('window.keys.length = 0');
            await page.key('Control+k');
            await check(`a shortcut the application uses, pressed on ${where}`, [count, [true]], async () => [
                await value('found'),
                await page.eval('window.keys.filter(e => e.isTrusted && e.key === "k").map(e => e.defaultPrevented)')]);
        }

        // Ctrl and the wheel, which is also a pinch on a touchpad, zooms the page.
        await top();
        await page.eval(`(() => { window.wheels = [];
            addEventListener('wheel', e => window.wheels.push(e), true); })()`);
        await page.hold('Control');
        for (const at of [BLANK, NOTES]) await gesture(at, 120);
        await wait(200);
        await page.release('Control');
        await check('a zoom the application has no use for is left to the browser', [false, false],
            () => page.eval('window.wheels.filter(e => e.isTrusted).map(e => e.defaultPrevented)'));

        // Firefox does zoom: take the steps back.
        await page.hold('Control');
        for (const at of [BLANK, NOTES]) await gesture(at, -120);
        await wait(300);
        await page.release('Control');
        await check('and the reader can take it back', 500, () => page.eval('innerWidth'));
        await top();
    }

    // A field below what shows of the page is brought up as it takes the keyboard,
    // and again as its caret leaves.
    await top();
    await press(CODE);
    for (let i = 0; i < 8; i++) await page.key('Enter');
    await page.eval('scrollTo(0, 0)');
    await page.resize(500, 420);
    await wait(300);
    await page.type('x');
    await wait(300);
    await check('the caret is kept in view', true, () => page.eval(
        `(r => r.top >= -1 && r.bottom <= innerHeight + 1)(document.activeElement.getBoundingClientRect())`));
    await page.resize(500, 900);
    await top();
    await wait(300);
}

// Two fingers zoom the page, over the application too.
async function zoom(page, {check, wait, origin, active, value}) {
    const view = () => page.eval('(v => [v.scale, v.offsetLeft, v.offsetTop])(visualViewport)');
    const scale = async () => (await view())[0];
    // Touches are given where they are seen: from the corner of what shows.
    const seen = async ([x, y]) => {
        const [left, top] = await origin();
        const [, dx, dy] = await view();
        return [left + x - dx, top + y - dy];
    };
    const touch = async (type, points) => {
        await page.cdp('Input.dispatchTouchEvent', {type, touchPoints: points.map(([x, y], id) => ({x, y, id}))});
        await wait(30);
    };
    // Two fingers around `at`, going from `from` apart to `to` apart.
    const pinch = async (at, from, to) => {
        const [x, y] = await seen(at);
        const apart = d => [[x - d / 2, y], [x + d / 2, y]];
        await touch('touchStart', apart(from));
        for (let i = 1; i <= 12; i++) await touch('touchMove', apart(from + (to - from) * i / 12));
        await touch('touchEnd', []);
        await wait(600);
    };
    const drag = async (at, dx, dy) => {
        const [x, y] = await seen(at);
        await touch('touchStart', [[x, y]]);
        for (let i = 1; i <= 12; i++) await touch('touchMove', [[x + dx * i / 12, y + dy * i / 12]]);
        await touch('touchEnd', []);
        await wait(900);
    };
    // A page which the application fills: nothing around it scrolls.
    // The first application again, with an empty name.
    await page.eval(`(document.getElementById('second').remove(), scrollTo(0, 0),
        window.saguiFields = values => { document.getElementById('values').textContent = values; })`);
    await wait(300);
    const [left, top] = await origin();
    await page.tap(left + NAME[0], top + NAME[1]);
    await page.key('Control+a');
    await page.key('Backspace');
    await page.eval(`(() => {
        for (const e of document.body.children) if (e.id !== 'sagui-root' && e.tagName !== 'SCRIPT') e.style.display = 'none';
        scrollTo(0, 0);
    })()`);
    await wait(500);
    const reset = () => pinch(BLANK, 300, 20);

    await pinch(BLANK, 100, 160);
    await check('two fingers zoom the page', true, async () => await scale() > 1.2);
    const before = await view();
    await drag(BLANK, -40, -40);
    await check('one finger then pans where the application has no use for it', true,
        async () => { const now = await view(); return now[1] > before[1] || now[2] > before[2]; });

    await reset();
    await page.eval('document.activeElement.blur()');
    await pinch(NAME, 100, 160);
    const zoomed = await view();
    const [x, y] = await seen(NAME);
    await page.tap(x, y);
    await wait(500);
    await check('a tap on a zoomed field gives it the keyboard', 'TEXTAREA', active);
    await check('and the hidden field is at its caret', true, async () => {
        const [, above] = await origin();
        const box = await page.eval('document.activeElement.getBoundingClientRect().y');
        return Math.abs(box - above - NAME[1]) < 20;
    });
    await page.type('zoom');
    await check('typing on a zoomed page', 'zoom', () => value('name'));
    await check('leaves the reader where they were', zoomed, view);

    await page.eval(`(window.blurs = 0, document.querySelector('canvas').addEventListener('blur', () => window.blurs++))`);
    await pinch(BLANK, 100, 130);
    await check('zooming keeps the keyboard', ['TEXTAREA', 0],
        async () => [await active(), await page.eval('window.blurs')]);

    await reset();
    await check('and two fingers zoom out again', true, async () => await scale() < 1.05);

    // A gesture the application has begun stays with it: scrolling the notes
    // back up, where they were left at their end.
    await reset();
    const [nx, ny] = await seen(NOTES);
    await touch('touchStart', [[nx, ny]]);
    for (let i = 1; i <= 6; i++) await touch('touchMove', [[nx, ny + 8 * i]]);
    await touch('touchStart', [[nx, ny + 48], [nx + 100, ny + 48]]);
    for (let i = 1; i <= 8; i++) await touch('touchMove', [[nx - 10 * i, ny + 48], [nx + 100 + 10 * i, ny + 48]]);
    await touch('touchEnd', []);
    await wait(600);
    await check('a second finger does not zoom while the first scrolls', true, async () => await scale() < 1.05);

    // How an application that needs two fingers keeps them.
    await reset();
    await page.eval(`document.head.insertAdjacentHTML('beforeend',
        '<style>#sagui-root canvas { touch-action: pan-x pan-y !important; }</style>')`);
    await pinch(BLANK, 100, 160);
    await check('a page can turn zoom off over the canvas', true, async () => await scale() < 1.05);
}
